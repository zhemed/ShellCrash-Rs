//! 安装初始化与卸载：对应 scripts/init.sh、scripts/menus/uninstall.sh。
//!
//! 注意：这里不是“下载安装包”的引导器（那是 install.sh 的职责），
//! 而是安装完成后的运行目录初始化：配置默认值、运行参数、快捷命令、开机自启检测等。

use std::path::Path;

use crate::conf::Conf;
use crate::ctx::{Ctx, DEFAULT_UPDATE_URL};
use crate::logx;
use crate::service;
use crate::util;

/// 配置不存在时自动初始化（对应 get_config.sh 的隐式 init）。
pub fn ensure_init(ctx: &mut Ctx) {
    if !ctx.cfg_path().exists() {
        init(ctx);
    }
    migrate_update_url(ctx);
}

/// 旧配置兼容：更新源仍指向 GitHub 直连时自动切换为 zrco 镜像。
///
/// 约定：脚本/内核/数据库/版本清单的下载全部走 `update_url`，
/// 默认（安装时）写入 zrco 镜像；直连 GitHub raw 在部分网络不可用。
pub fn migrate_update_url(ctx: &mut Ctx) {
    let url = ctx.get_str("update_url").trim().to_string();
    if url.contains("raw.githubusercontent.com/zhemed/ShellCrash-Rs") {
        ctx.set("update_url", DEFAULT_UPDATE_URL);
        logx::log(
            ctx,
            "检测到 GitHub 直连更新源，已自动切换为 zrco 镜像",
            Some(33),
        );
    }
}

/// 构造上下文并确保已初始化（菜单/服务入口使用）。
pub fn init_ctx() -> Ctx {
    let mut ctx = Ctx::bootstrap();
    ensure_init(&mut ctx);
    ctx
}

/// 初始化安装目录。
pub fn init(ctx: &mut Ctx) {
    let crashdir = ctx.crashdir.clone();
    let _ = util::mkdir_p(&crashdir);
    let _ = util::mkdir_p(&ctx.configs_dir());

    // 配置文件
    let cfg_path = ctx.cfg_path();
    if !cfg_path.exists() {
        let _ = util::write(&cfg_path, "#ShellCrash配置文件，不明勿动！\n");
        ctx.reload();
    }

    // 版本号
    let version = ctx.local_version();
    ctx.set("versionsh_l", &version);

    // 运行目录与执行参数
    if !ctx.cmd_env_path().exists() {
        let mut env = Conf::new();
        env.set_path(ctx.cmd_env_path());
        env.set("TMPDIR", crate::ctx::DEFAULT_TMPDIR);
        let bindir = crashdir.to_string_lossy().to_string();
        env.set("BINDIR", &bindir);
        let _ = env.save();
        ctx.reload();
    }
    let command = format!(
        "{}/CrashCore run -D {} -C {}/jsons",
        ctx.tmpdir.display(),
        ctx.bindir.display(),
        ctx.tmpdir.display()
    );
    ctx.set_env("COMMAND", &command);
    ctx.reload();

    // 本项目固定配置：iptables + Tproxy + 仅劫持局域网 + CrashCore-Rs（Rust 内核）
    ctx.set("firewall_mod", "iptables");
    ctx.set("redir_mod", "Tproxy模式");
    ctx.set("firewall_area", "1");
    ctx.set("crashcore", "crashcore");
    ctx.set("dns_mod", "mix");
    // 默认启用 CN-IP 直连
    ctx.set("cn_ip_route", "ON");

    // 自动识别并启用 IPv6
    if has_global_ipv6() {
        ctx.set("ipv6_redir", "ON");
        ctx.set("ipv6_support", "ON");
        ctx.set("ipv6_dns", "ON");
        ctx.set("cn_ipv6_route", "ON");
    }

    // 确保 IPv4 转发已开启
    ensure_ip_forward();

    // 更新源（安装来源）
    if let Ok(url) = std::env::var("url") {
        if !url.trim().is_empty() {
            ctx.set("update_url", url.trim());
        }
    }

    // 环境变量与快捷命令
    let my_alias = init_alias(ctx);
    setup_profile(ctx, &my_alias);
    ctx.set("my_alias", &my_alias);
    setup_alias_bin(&crashdir, &my_alias);

    // 准备运行目录
    let _ = util::mkdir_p(&ctx.jsons_dir());
    let _ = util::mkdir_p(&ctx.ruleset_dir());

    // 安装包根目录的公共列表归位
    for name in [
        "fake_ip_filter",
        "mac",
        "fake_ip_filter.list",
        "fallback_filter.list",
    ] {
        let src = crashdir.join(name);
        if src.exists() {
            let _ = util::rename(&src, &ctx.configs_dir().join(name));
        }
    }

    // 清理安装包缓存
    clean_package_cache();

    // 运行文件权限
    for name in ["crash", "start.sh", "menu.sh"] {
        let p = crashdir.join(name);
        if p.exists() {
            util::chmod_x(&p);
        }
    }

    println!(
        "\u{1b}[32m初始化完成，请输入\u{1b}[30;47m {my_alias} \u{1b}[0;33m命令开始使用！\u{1b}[0m"
    );
}

/// 取快捷命令别名：环境变量 my_alias > 已有配置 > 默认 crash。
fn init_alias(ctx: &Ctx) -> String {
    let from_env = std::env::var("my_alias").unwrap_or_default();
    if !from_env.trim().is_empty() {
        return from_env.trim().to_string();
    }
    let from_cfg = ctx.get_str("my_alias").trim().to_string();
    if !from_cfg.is_empty() {
        return from_cfg;
    }
    "crash".to_string()
}

/// 环境变量覆盖（测试用）：profile 路径与快捷命令目录。
fn profile_path() -> std::path::PathBuf {
    std::env::var("__profile_path")
        .ok()
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/etc/profile"))
}

fn alias_bin_dir() -> std::path::PathBuf {
    std::env::var("__alias_bin_dir")
        .ok()
        .filter(|s| !s.is_empty())
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from("/usr/local/bin"))
}

/// 写 /etc/profile：快捷命令与 CRASHDIR 环境变量（对应 set_profile.sh）。
fn setup_profile(ctx: &Ctx, my_alias: &str) {
    let profile_buf = profile_path();
    let profile = profile_buf.as_path();
    let Some(original) = util::read(profile) else {
        // 文件不存在时尝试创建
        if util::write(profile, "").is_err() {
            println!("\u{1b}[33m无法写入环境变量！请检查安装权限！\u{1b}[0m");
            return;
        }
        return setup_profile(ctx, my_alias);
    };
    let mut lines: Vec<String> = Vec::new();
    for line in original.lines() {
        let trimmed = line.trim_start();
        if line.contains("ShellCrash/menu.sh") {
            continue;
        }
        if !my_alias.is_empty() && trimmed.starts_with(&format!("alias {my_alias}=")) {
            continue;
        }
        if trimmed.starts_with("export CRASHDIR=") {
            continue;
        }
        lines.push(line.to_string());
    }
    lines.push(format!(
        "alias {my_alias}=\"{}/crash\"",
        ctx.crashdir.display()
    ));
    lines.push(format!("export CRASHDIR=\"{}\"", ctx.crashdir.display()));
    let mut text = lines.join("\n");
    text.push('\n');
    if let Err(e) = util::write(profile, &text) {
        println!("\u{1b}[33m无法写入环境变量！请检查安装权限！（{e}）\u{1b}[0m");
    }
}

/// 创建 /usr/local/bin/<alias> 快捷入口（软链到 crash）。
///
/// 历史上该入口与 `/etc/profile` 的 alias 是“双保险”：alias 只对登录 shell 生效，
/// 本入口让任意 shell 都能直接执行快捷命令。目录不存在/被占用/不在 PATH 时必须明确提示，
/// 避免像旧版那样静默跳过、装完才发现 `sc: command not found`。
fn setup_alias_bin(crashdir: &Path, my_alias: &str) {
    if my_alias.is_empty() {
        return;
    }
    let bin_dir_buf = alias_bin_dir();
    let bin_dir = bin_dir_buf.as_path();
    if !bin_dir.is_dir() {
        println!(
            "\u{1b}[33m未找到快捷命令目录 {}，已跳过 `{}` 入口创建。\u{1b}[0m",
            bin_dir.display(),
            my_alias
        );
        println!(
            "\u{1b}[33m  历史上该目录由系统提供：旧版安装器会写入 {}/{}（入口），同时 /etc/profile 里写 alias；\u{1b}[0m",
            bin_dir.display(),
            my_alias
        );
        println!(
            "\u{1b}[33m  两者配合下任意 shell 都能使用 `{}`。当前系统缺少该目录，只剩登录 shell 的 alias。\u{1b}[0m",
            my_alias
        );
        println!(
            "\u{1b}[33m  处理：请系统管理员恢复 {}（与之前系统一致），然后重新执行 `crash -i`，安装器会写入入口。\u{1b}[0m",
            bin_dir.display()
        );
        return;
    }
    let link = bin_dir.join(my_alias);
    // 不覆盖系统已有同名命令；同名旧文件（旧版 shell 包装脚本）则替换
    if link.exists() && !is_our_alias(&link) {
        println!(
            "\u{1b}[33m{} 已存在且不是本程序的入口，未覆盖；如需快捷命令请手工处理。\u{1b}[0m",
            link.display()
        );
        return;
    }
    let target = crashdir.join("crash");
    util::symlink(&target, &link);
    if !path_contains_dir(bin_dir) {
        println!(
            "\u{1b}[33m已创建 {}；当前 PATH 未包含 {}，非登录 shell 可能无法直接执行 `{}`（旧系统 PATH 包含该目录）。\u{1b}[0m",
            link.display(),
            bin_dir.display(),
            my_alias
        );
    }
}

/// 判断目录是否在当前 PATH 中。
fn path_contains_dir(dir: &Path) -> bool {
    std::env::var("PATH")
        .map(|path| {
            path.split(':')
                .any(|entry| !entry.is_empty() && Path::new(entry) == dir)
        })
        .unwrap_or(false)
}

fn is_our_alias(link: &Path) -> bool {
    util::read(link)
        .map(|s| s.contains("ShellCrash") || s.contains("menu.sh"))
        .unwrap_or(false)
}

fn has_global_ipv6() -> bool {
    let out = util::stdout(&util::Cmd::new("ip", &["a"])).unwrap_or_default();
    out.lines()
        .any(|line| line.contains("inet6") && line.contains("global"))
}

fn ensure_ip_forward() {
    let path = Path::new("/proc/sys/net/ipv4/ip_forward");
    if util::read_trim(path) == "0" && std::fs::write(path, "1\n").is_err() {
        let _ = util::status_quiet(&util::Cmd::new("sysctl", &["-w", "net.ipv4.ip_forward=1"]));
    }
}

fn clean_package_cache() {
    let Ok(entries) = std::fs::read_dir("/tmp") else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().to_string();
        if name.to_ascii_lowercase().contains("rash") && name.ends_with(".gz") {
            util::remove_file(&entry.path());
        }
    }
}

/// 卸载（对应 menus/uninstall.sh）。
pub fn uninstall(ctx: &Ctx) {
    let res = util::input("确认卸载ShellCrash？(警告：该操作不可逆！)[1/0] > ");
    if res != "1" {
        println!("\u{1b}[31m操作已取消！\u{1b}[0m");
        return;
    }
    let mut ctx2 = ctx.clone();
    service::stop(&mut ctx2);

    let crashdir = &ctx.crashdir;
    if crashdir.as_os_str().is_empty() || crashdir == Path::new("/") {
        println!("\u{1b}[31m环境变量配置有误，请尝试手动移除安装目录！\u{1b}[0m");
        util::sleep_secs(1);
    } else {
        let keep = util::input("是否保留脚本配置及订阅文件？[1/0] > ");
        if keep == "1" {
            let backup = ctx.tmpdir.join("configs_bak");
            let jsons_bak = ctx.tmpdir.join("jsons_bak");
            let _ = util::mkdir_p(&ctx.tmpdir);
            let _ = util::rename(&ctx.configs_dir(), &backup);
            let _ = util::rename(&ctx.jsons_dir(), &jsons_bak);
            for entry in util::list_dir(crashdir) {
                if entry.is_dir() && !entry.is_symlink() {
                    util::remove_dir_all(&entry);
                } else {
                    util::remove_file(&entry);
                }
            }
            let _ = util::rename(&backup, &ctx.configs_dir());
            let _ = util::rename(&jsons_bak, &ctx.jsons_dir());
        } else {
            util::remove_dir_all(crashdir);
        }
    }

    // 移除环境变量与快捷命令
    let my_alias = ctx.get_str("my_alias").trim().to_string();
    if let Some(profile) = util::read(Path::new("/etc/profile")) {
        let mut lines = Vec::new();
        for line in profile.lines() {
            let trimmed = line.trim_start();
            if !my_alias.is_empty() && trimmed.contains(&format!("alias {my_alias}=")) {
                continue;
            }
            if trimmed.contains("alias crash=") || trimmed.starts_with("export CRASHDIR=") {
                continue;
            }
            if line.contains("all_proxy") || line.contains("ALL_PROXY") {
                continue;
            }
            lines.push(line.to_string());
        }
        let mut text = lines.join("\n");
        text.push('\n');
        let _ = util::write(Path::new("/etc/profile"), &text);
    }

    util::remove_dir_all(&ctx.tmpdir);
    let bin_dir = alias_bin_dir();
    for name in ["crash", "sc", "mm", "ShellCrash"] {
        util::remove_file(&bin_dir.join(name));
    }
    println!("-----------------------------------------------");
    println!("\u{1b}[36m已卸载ShellCrash相关文件！有缘再会！\u{1b}[0m");
    println!("\u{1b}[33m请手动关闭当前窗口以重置环境变量！\u{1b}[0m");
    println!("-----------------------------------------------");
    std::process::exit(0);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conf::Conf;
    use std::path::PathBuf;

    fn test_ctx(update_url: &str) -> Ctx {
        let mut cfg = Conf::new();
        cfg.set("update_url", update_url);
        Ctx {
            crashdir: PathBuf::from("/tmp/sc-install-test"),
            cfg,
            env: Conf::parse("TMPDIR=/tmp/sc-install-test/tmp\n"),
            assets: Conf::new(),
            tmpdir: PathBuf::from("/tmp/sc-install-test/tmp"),
            bindir: PathBuf::from("/tmp/sc-install-test"),
        }
    }

    #[test]
    fn migrates_github_update_url_to_mirror() {
        let mut ctx = test_ctx("https://raw.githubusercontent.com/zhemed/ShellCrash-Rs/main");
        migrate_update_url(&mut ctx);
        assert_eq!(ctx.update_url(), DEFAULT_UPDATE_URL);
    }

    #[test]
    fn keeps_custom_update_url() {
        let mut ctx = test_ctx("https://zrco.cc/gh/zhemed/ShellCrash-Rs/main");
        migrate_update_url(&mut ctx);
        assert_eq!(
            ctx.update_url(),
            "https://zrco.cc/gh/zhemed/ShellCrash-Rs/main"
        );
    }

    #[test]
    fn ipv6_detection_does_not_panic() {
        let _ = has_global_ipv6();
    }
}
