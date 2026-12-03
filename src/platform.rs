//! 平台集成：root 判定、平台 init 启动钩子（iKuai `/init` 与固定钩子文件）、开机自启状态。
//!
//! 与 scripts/libs/check_platform.sh 行为一一对应：
//! - 受管标记块 `# >>> ShellCrash autostart >>>` / `# <<< ShellCrash autostart <<<`；
//! - 只认受管块或精确的 `start.sh start` 调用，不按裸字符串判断；
//! - 目标文件含顶层 `exec` 时，受管块插入到第一条 exec 之前。

use std::path::{Path, PathBuf};

use crate::ctx::Ctx;
use crate::procx;
use crate::util;

pub const BOOT_HOOK_BEGIN: &str = "# >>> ShellCrash autostart >>>";
pub const BOOT_HOOK_END: &str = "# <<< ShellCrash autostart <<<";

pub fn is_root() -> bool {
    procx::is_root()
}

/// 平台 init 路径（可用同名环境变量覆盖，便于测试）。
pub fn platform_init() -> PathBuf {
    std::env::var("__platform_init")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/init"))
}

/// 镜像固定 source 的启动钩子文件（可用同名环境变量覆盖，便于测试）。
pub fn platform_hook() -> PathBuf {
    std::env::var("__platform_hook")
        .ok()
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("/etc/ikvm/shellcrash-boot.sh"))
}

fn boot_hook_cfg(ctx: &Ctx) -> String {
    ctx.get_str("boot_hook").trim().to_string()
}

/// 配置的钩子文件里是否已有受管块。
pub fn boot_hook_managed(ctx: &Ctx) -> bool {
    let hook = boot_hook_cfg(ctx);
    !hook.is_empty() && has_marker(Path::new(&hook))
}

fn has_marker(path: &Path) -> bool {
    util::read(path)
        .map(|s| s.contains(BOOT_HOOK_BEGIN))
        .unwrap_or(false)
}

/// 文件里是否存在真正的 ShellCrash 启动调用（受管块或 `start.sh start`）。
pub fn boot_hook_has_call(path: &Path) -> bool {
    let Some(text) = util::read(path) else {
        return false;
    };
    if text.contains(BOOT_HOOK_BEGIN) {
        return true;
    }
    has_start_sh_start(&text)
}

/// 等价正则 `start\.sh"?[[:space:]]+start([^A-Za-z0-9_]|$)`（按行、忽略注释行）。
pub fn has_start_sh_start(text: &str) -> bool {
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with('#') {
            continue;
        }
        if line_has_start_sh_start(line) {
            return true;
        }
    }
    false
}

fn line_has_start_sh_start(line: &str) -> bool {
    let bytes: Vec<char> = line.chars().collect();
    let needle: Vec<char> = "start.sh".chars().collect();
    let mut i = 0;
    while i + needle.len() <= bytes.len() {
        if bytes[i..i + needle.len()] == needle[..] {
            let mut j = i + needle.len();
            // 可选的引号
            if j < bytes.len() && bytes[j] == '"' {
                j += 1;
            }
            // 至少一个空白
            let ws_start = j;
            while j < bytes.len() && bytes[j].is_whitespace() {
                j += 1;
            }
            if j == ws_start {
                i += 1;
                continue;
            }
            // start
            let word: Vec<char> = "start".chars().collect();
            if j + word.len() > bytes.len() || bytes[j..j + word.len()] != word[..] {
                i += 1;
                continue;
            }
            let end = j + word.len();
            let boundary =
                end >= bytes.len() || !(bytes[end].is_ascii_alphanumeric() || bytes[end] == '_');
            if boundary {
                return true;
            }
        }
        i += 1;
    }
    false
}

/// 镜像是否声明了固定钩子（`/init` 里 source 了 shellcrash-boot）。
pub fn boot_hook_platform_ready() -> bool {
    let init = platform_init();
    util::read(&init)
        .map(|s| s.contains("shellcrash-boot"))
        .unwrap_or(false)
}

/// 返回实际使用的启动钩子路径。
pub fn boot_hook_get(ctx: &Ctx) -> Option<PathBuf> {
    let hook = boot_hook_cfg(ctx);
    if !hook.is_empty() {
        let p = PathBuf::from(&hook);
        if p.exists() || p.parent().map(|d| d.exists()).unwrap_or(false) {
            return Some(p);
        }
        return None;
    }
    if boot_hook_platform_ready() {
        return Some(platform_hook());
    }
    for f in [
        platform_init(),
        PathBuf::from("/etc/rc.local"),
        PathBuf::from("/etc/init.d/rcS"),
    ] {
        if boot_hook_has_call(&f) {
            return Some(f);
        }
    }
    let init = platform_init();
    if init.is_file() && is_writable(&init) {
        return Some(init);
    }
    None
}

fn is_writable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match std::fs::metadata(path) {
        Ok(m) => {
            let mode = m.permissions().mode();
            // 以 root 视角：任意写位存在即可写
            mode & 0o222 != 0 || procx::is_root()
        }
        Err(_) => false,
    }
}

/// 开机自启是否已被设置。
pub fn boot_hook_detected(ctx: &Ctx) -> bool {
    if boot_hook_managed(ctx) {
        return true;
    }
    match boot_hook_get(ctx) {
        Some(f) => boot_hook_has_call(&f),
        None => false,
    }
}

/// 自启状态：未显式禁止且存在启动钩子。
pub fn autostart_enabled(ctx: &Ctx) -> bool {
    if ctx.dis_startup_file().exists() {
        return false;
    }
    boot_hook_detected(ctx)
}

fn managed_block(ctx: &Ctx) -> Vec<String> {
    let crashdir = ctx.crashdir.display();
    vec![
        BOOT_HOOK_BEGIN.to_string(),
        format!("if [ -x \"{crashdir}/start.sh\" ] && [ ! -f \"{crashdir}/.dis_startup\" ]; then"),
        format!("    \"{crashdir}/start.sh\" start >/dev/null 2>&1 &"),
        "fi".to_string(),
        BOOT_HOOK_END.to_string(),
    ]
}

/// 写入受管启动块；成功返回 true。
pub fn boot_hook_add(ctx: &mut Ctx) -> bool {
    let Some(file) = boot_hook_get(ctx) else {
        return false;
    };
    ctx.set("boot_hook", &file.display().to_string());
    if file.exists() {
        if !is_writable(&file) {
            return false;
        }
        if boot_hook_has_call(&file) {
            return true;
        }
    } else {
        if let Some(parent) = file.parent() {
            let _ = util::mkdir_p(parent);
        }
        if util::write(&file, "").is_err() {
            return false;
        }
    }
    let _ = boot_hook_del(ctx);
    let text = util::read(&file).unwrap_or_default();
    let block = managed_block(ctx);
    let mut lines: Vec<String> = text.lines().map(|s| s.to_string()).collect();

    // 插到第一条顶层 exec 之前，避免被 exec 吞掉
    let mut insert_at = lines.len();
    for (idx, line) in lines.iter().enumerate() {
        let t = line.trim_start();
        if t.starts_with("exec")
            && (t.len() == 4 || t.as_bytes()[4].is_ascii_whitespace() || t.as_bytes()[4] == b'/')
        {
            insert_at = idx;
            break;
        }
    }
    for (offset, line) in block.into_iter().enumerate() {
        lines.insert(insert_at + offset, line);
    }
    let mut out = lines.join("\n");
    out.push('\n');
    util::write(&file, &out).is_ok()
}

/// 移除受管启动块（平台自己的调用不动）；成功返回 true。
pub fn boot_hook_del(ctx: &Ctx) -> bool {
    let Some(file) = boot_hook_get(ctx) else {
        return false;
    };
    if !file.exists() || !is_writable(&file) {
        return false;
    }
    let Some(text) = util::read(&file) else {
        return false;
    };
    if !text.contains(BOOT_HOOK_BEGIN) {
        return true;
    }
    let mut out: Vec<String> = Vec::new();
    let mut skipping = false;
    for line in text.lines() {
        if line.contains(BOOT_HOOK_BEGIN) {
            skipping = true;
            continue;
        }
        if line.contains(BOOT_HOOK_END) {
            skipping = false;
            continue;
        }
        if !skipping {
            out.push(line.to_string());
        }
    }
    let mut joined = out.join("\n");
    if !joined.is_empty() {
        joined.push('\n');
    }
    // 固定钩子文件删空后直接移除；平台自己的 /init 等文件绝不动
    if file == platform_hook() && out.iter().all(|l| l.trim().is_empty()) {
        util::remove_file(&file);
    } else {
        let _ = util::write(&file, &joined);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static ENV_LOCK: Mutex<()> = Mutex::new(());

    fn test_ctx(crashdir: &Path) -> Ctx {
        Ctx {
            crashdir: crashdir.to_path_buf(),
            cfg: crate::conf::Conf::parse(""),
            env: crate::conf::Conf::parse("TMPDIR=/tmp/sc-platform-test\n"),
            assets: crate::conf::Conf::new(),
            tmpdir: std::path::PathBuf::from("/tmp/sc-platform-test"),
            bindir: crashdir.to_path_buf(),
        }
    }

    fn with_temp_env<F: FnOnce(&Path)>(tag: &str, f: F) {
        let _guard = ENV_LOCK.lock().unwrap();
        let dir = std::env::temp_dir().join(format!("sc-platform-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let init = dir.join("init");
        let hook = dir.join("hook.sh");
        std::fs::write(&init, "#!/bin/bash\necho hello\nexec /bin/bash\n").unwrap();
        std::env::set_var("__platform_init", &init);
        std::env::set_var("__platform_hook", &hook);
        f(&dir);
        std::env::remove_var("__platform_init");
        std::env::remove_var("__platform_hook");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn boot_hook_add_del_on_platform_init() {
        with_temp_env("init", |dir| {
            let init = dir.join("init");
            let mut ctx = test_ctx(dir);
            assert_eq!(boot_hook_get(&ctx), Some(init.clone()));
            assert!(!boot_hook_detected(&ctx));
            assert!(!autostart_enabled(&ctx));

            assert!(boot_hook_add(&mut ctx));
            let text = util::read(&init).unwrap();
            assert!(text.contains(BOOT_HOOK_BEGIN), "{text}");
            // 受管块必须插在顶层 exec 之前
            let block_pos = text.find(BOOT_HOOK_BEGIN).unwrap();
            let exec_pos = text.find("exec /bin/bash").unwrap();
            assert!(block_pos < exec_pos, "{text}");
            assert!(boot_hook_detected(&ctx));
            assert!(autostart_enabled(&ctx));

            // 禁止自启：删块 + 写 .dis_startup
            util::touch(&ctx.dis_startup_file());
            assert!(boot_hook_del(&ctx));
            let text = util::read(&init).unwrap();
            assert!(!text.contains(BOOT_HOOK_BEGIN), "{text}");
            assert!(!autostart_enabled(&ctx));
        });
    }

    #[test]
    fn boot_hook_uses_fixed_hook_when_platform_ready() {
        with_temp_env("hook", |dir| {
            let init = dir.join("init");
            let hook = dir.join("hook.sh");
            std::fs::write(
                &init,
                "#!/bin/bash\n[ -f /etc/ikvm/shellcrash-boot.sh ] && . /etc/ikvm/shellcrash-boot.sh\n",
            )
            .unwrap();
            let mut ctx = test_ctx(dir);
            assert_eq!(boot_hook_get(&ctx), Some(hook.clone()));
            assert!(boot_hook_add(&mut ctx));
            assert!(hook.exists(), "固定钩子文件应被创建");
            // 平台 init 不应被改写
            let init_text = util::read(&init).unwrap();
            assert!(!init_text.contains(BOOT_HOOK_BEGIN), "{init_text}");
            // 删空后固定钩子文件被移除
            assert!(boot_hook_del(&ctx));
            assert!(!hook.exists(), "空固定钩子文件应被移除");
        });
    }

    #[test]
    fn detects_start_sh_start() {
        assert!(has_start_sh_start("\"$CRASHDIR/start.sh\" start\n"));
        assert!(has_start_sh_start(
            "/usr/share/ShellCrash/start.sh start >/dev/null\n"
        ));
        assert!(has_start_sh_start(
            "[ -x /a/start.sh ] && /a/start.sh start\n"
        ));
        assert!(!has_start_sh_start(
            "# /usr/share/ShellCrash/start.sh start\n"
        ));
        assert!(!has_start_sh_start("/a/start.sh starting\n"));
        assert!(!has_start_sh_start("echo start.sh\n"));
    }
}
