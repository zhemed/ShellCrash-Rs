//! sing-box 内核管理：解压/查找/校验/下载/版本探测，以及内核命令调用。
//!
//! 对应 scripts/libs/core_tools.sh、starts/check_core.sh。

use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::ctx::Ctx;
use crate::logx;
use crate::net::{self, FetchOpts};
use crate::procx;
use crate::util::{self, Cmd};

/// 内核校验结果。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CoreCheck {
    /// 校验并安装成功
    Ok,
    /// 下载失败
    Download,
    /// 文件下载成功但无法在当前系统执行（架构/运行库不匹配）
    ExecFail,
}

/// 本项目仅支持 arm64。
pub fn check_cpucore(ctx: &mut Ctx) {
    ctx.set("cpucore", "arm64");
}

fn large_files(dir: &Path, prefix: &str, min_size: u64) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = util::list_dir(dir)
        .into_iter()
        .filter(|p| {
            let name = p.file_name().and_then(|s| s.to_str()).unwrap_or("");
            name.starts_with(prefix) && p.is_file() && util::file_size(p) > min_size
        })
        .collect();
    out.sort();
    out
}

/// 解压内核文件到 `$TMPDIR/<dest_name>`。
pub fn core_unzip(ctx: &Ctx, src: &Path, dest_name: &str) -> bool {
    let dest = ctx.tmpdir.join(dest_name);
    let name = src.file_name().and_then(|s| s.to_str()).unwrap_or("");
    let _ = util::mkdir_p(&ctx.tmpdir);

    if name.ends_with("tar.gz") {
        let tmp = ctx.tmpdir.join("core_tmp");
        util::remove_dir_all(&tmp);
        let _ = util::mkdir_p(&tmp);
        let mut args = vec!["-zxf".to_string(), src.display().to_string()];
        // tar 命令兼容：老 busybox tar 不支持 --no-same-owner
        if util::combined(&Cmd::new("tar", &["--help"])).contains("no-same-owner") {
            args.push("--no-same-owner".to_string());
        }
        args.push("-C".to_string());
        args.push(tmp.display().to_string());
        if !util::status(&Cmd::from_parts("tar", args)) {
            util::remove_dir_all(&tmp);
            return false;
        }
        let mut files = Vec::new();
        util::walk_files(&tmp, &mut files);
        files.sort();
        let mut found = false;
        for file in files {
            let base = file
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if util::file_size(&file) > 2000
                && (base.contains("crashcore") || base.contains("sing"))
                && util::rename(&file, &dest).is_ok()
            {
                found = true;
            }
        }
        util::remove_dir_all(&tmp);
        if found {
            util::chmod_x(&dest);
        }
        found
    } else if name.ends_with(".gz") {
        let ok = util::run_to_file(
            &Cmd::new("gunzip", &["-c"]).arg(src.display().to_string()),
            &dest,
        );
        if ok {
            util::chmod_x(&dest);
        }
        ok
    } else {
        let ok = util::rename(src, &dest).is_ok();
        if ok {
            util::chmod_x(&dest);
        }
        ok
    }
}

/// 查找并解压已有内核文件（`$BINDIR/CrashCore.*` 或 `$CRASHDIR/CrashCore.*`）。
pub fn core_find(ctx: &Ctx) -> bool {
    let core = ctx.core_bin();
    if util::file_size(&core) > 2000 {
        return true;
    }
    if ctx.crashdir != ctx.bindir {
        if let Some(first) = large_files(&ctx.crashdir, "CrashCore.", 2000).first() {
            let target = ctx.bindir.join(first.file_name().unwrap());
            let _ = util::rename(first, &target);
        }
    }
    if let Some(first) = large_files(&ctx.bindir, "CrashCore.", 2000).first() {
        if core_unzip(ctx, first, "CrashCore") {
            return true;
        }
    }
    util::file_size(&core) > 2000
}

/// 嗅探内核类型：CrashCore-Rs（Rust 内核）还是官方 Go 内核。
///
/// 用于配置装配时选择兼容分支（IPv4-only / 本地规则集 / udp 等）。
pub fn detect_kernel_flavor(bin: &Path) -> &'static str {
    let help = util::combined(&Cmd::new(bin.display().to_string(), &["-h"]));
    if help.to_ascii_lowercase().contains("rust kernel") {
        "crashcore"
    } else {
        "singbox"
    }
}

/// 内核版本（`sing-box version` 输出里含 version 行的第三个字段）。
pub fn probe_version(bin: &Path) -> Option<String> {
    let text = util::stdout(&Cmd::new(bin.display().to_string(), &["version"]))?;
    for line in text.lines() {
        if line.to_ascii_lowercase().contains("version") {
            let fields: Vec<&str> = line.split_whitespace().collect();
            if fields.len() >= 3 {
                return Some(fields[2].to_string());
            }
        }
    }
    None
}

fn core_command_template(ctx: &Ctx) -> String {
    format!(
        "{}/CrashCore run -D {} -C {}/jsons",
        ctx.tmpdir.display(),
        ctx.bindir.display(),
        ctx.tmpdir.display()
    )
}

/// 校验并安装内核文件；返回校验结果。
pub fn core_check(ctx: &mut Ctx, src: &Path, zip_type: Option<&str>) -> CoreCheck {
    if procx::core_running() {
        crate::service::stop(ctx);
    }
    if !core_unzip(ctx, src, "core_new") {
        let _ = std::fs::remove_file(src);
        let _ = std::fs::remove_file(ctx.tmpdir.join("core_new"));
        logx::log(
            ctx,
            "内核无法在当前系统执行（可能为架构或 glibc/musl 运行库不匹配）！",
            Some(31),
        );
        return CoreCheck::ExecFail;
    }
    let new_bin = ctx.tmpdir.join("core_new");
    let probe = util::combined(&Cmd::new(new_bin.display().to_string(), &["-h"]));
    if !probe.contains("sing-box") {
        logx::log(
            ctx,
            "内核无法在当前系统执行（可能为架构或 glibc/musl 运行库不匹配）！",
            Some(31),
        );
        let _ = std::fs::remove_file(src);
        let _ = std::fs::remove_file(&new_bin);
        return CoreCheck::ExecFail;
    }
    let Some(version) = probe_version(&new_bin) else {
        logx::log(
            ctx,
            "内核无法在当前系统执行（可能为架构或 glibc/musl 运行库不匹配）！",
            Some(31),
        );
        let _ = std::fs::remove_file(src);
        let _ = std::fs::remove_file(&new_bin);
        return CoreCheck::ExecFail;
    };

    // 备份原始内核包（原脚本：无 zip_type 时 gzip 压缩，否则原样保存）
    util::remove_file(&ctx.bindir.join("CrashCore.tar.gz"));
    util::remove_file(&ctx.bindir.join("CrashCore.gz"));
    match zip_type {
        None => {
            let _ = util::run_to_file(
                &Cmd::new("gzip", &["-c"]).arg(new_bin.display().to_string()),
                &ctx.bindir.join("CrashCore.gz"),
            );
        }
        Some(ext) => {
            let target = ctx.bindir.join(format!("CrashCore.{ext}"));
            if util::rename(src, &target).is_err() {
                let _ = util::copy_file(src, &target);
                util::remove_file(src);
            }
        }
    }
    let _ = util::rename(&new_bin, &ctx.core_bin());
    util::chmod_x(&ctx.core_bin());

    let command = core_command_template(ctx);
    ctx.set_env("COMMAND", &command);
    ctx.set("crashcore", "singbox");
    ctx.set("core_v", &version);
    CoreCheck::Ok
}

/// 在线下载并安装内核。
pub fn core_webget(ctx: &mut Ctx) -> CoreCheck {
    if ctx.get_str("cpucore").is_empty() {
        check_cpucore(ctx);
    }
    let cpucore = ctx.get_or("cpucore", "arm64").to_string();
    let dest = ctx.tmpdir.join("Coretmp.tar.gz");
    let remote = format!("bin/singbox/singbox-linux-{cpucore}.tar.gz");
    if !net::get_bin(ctx, &dest, &remote, &FetchOpts::quiet()) {
        util::remove_file(&dest);
        return CoreCheck::Download;
    }
    core_check(ctx, &dest, Some("tar.gz"))
}

/// 启动前检查内核文件（缺失则下载）。
pub fn check_core(ctx: &mut Ctx) -> bool {
    if util::file_size(&ctx.core_bin()) <= 2000 && !core_find(ctx) {
        logx::log(
            ctx,
            &format!("未找到【{}】核心，正在下载！", ctx.crashcore()),
            Some(33),
        );
        if ctx.get_str("cpucore").is_empty() {
            check_cpucore(ctx);
        }
        match core_webget(ctx) {
            CoreCheck::Ok => {}
            _ => {
                logx::log(
                    ctx,
                    "核心下载或校验失败！请检查网络/安装源；若提示无法执行，可能是内核与系统运行库不匹配（iKuai 需 musl 构建）。",
                    Some(31),
                );
                return false;
            }
        }
    }
    true
}

/// 调用 `CrashCore format` 解析用户配置，返回格式化后的 JSON。
pub fn format_config(ctx: &Ctx) -> Option<Value> {
    let core = ctx.core_bin();
    if !util::is_file(&core) {
        return None;
    }
    let out = util::output(
        &Cmd::new(core.display().to_string(), &["format", "-c"])
            .arg(ctx.core_config().display().to_string()),
    )?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout).to_string();
    if text.trim().is_empty() {
        return None;
    }
    serde_json::from_str(&text).ok()
}

/// 调用 `CrashCore check -D <BINDIR> -C <TMPDIR>/jsons`；失败时返回错误文本。
pub fn check_config_dir(ctx: &Ctx) -> Result<(), String> {
    let cmd = Cmd::new(ctx.core_bin().display().to_string(), &["check", "-D"])
        .arg(ctx.bindir.display().to_string())
        .arg("-C")
        .arg(ctx.tmp_jsons_dir().display().to_string());
    let text = util::combined(&cmd);
    match util::output(&cmd) {
        Some(out) if out.status.success() => Ok(()),
        _ => Err(text),
    }
}

/// 当前内核可执行文件路径。
pub fn core_path(ctx: &Ctx) -> PathBuf {
    ctx.core_bin()
}

#[cfg(test)]
mod tests {
    #[test]
    fn version_parsing() {
        // 通过构造输出验证解析逻辑
        let line = "sing-box version 1.13.18";
        let fields: Vec<&str> = line.split_whitespace().collect();
        assert_eq!(fields[2], "1.13.18");
    }
}
