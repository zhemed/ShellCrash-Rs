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

/// 解析 `CrashCore version` 输出中的内核版本。
///
/// CrashCore-Rs 0.8.0+：`Environment: rust kernel <ver> <target>`；
/// 旧版 Rust 内核 / 官方 sing-box：`sing-box version <ver>`（取第三个字段，用于过渡/回滚）。
pub fn parse_version_output(text: &str) -> Option<String> {
    let mut legacy: Option<String> = None;
    for line in text.lines() {
        let lower = line.to_ascii_lowercase();
        if lower.contains("rust kernel") {
            let fields: Vec<&str> = line.split_whitespace().collect();
            if let Some(pos) = fields.iter().position(|f| f.eq_ignore_ascii_case("kernel")) {
                if let Some(version) = fields.get(pos + 1) {
                    return Some((*version).to_string());
                }
            }
        }
        if legacy.is_none() && lower.starts_with("sing-box version") {
            let fields: Vec<&str> = line.split_whitespace().collect();
            if fields.len() >= 3 {
                legacy = Some(fields[2].to_string());
            }
        }
    }
    legacy
}

/// 内核版本（优先读 `rust kernel <ver>` 行，兼容旧版 `sing-box version <ver>`）。
pub fn probe_version(bin: &Path) -> Option<String> {
    let text = util::stdout(&Cmd::new(bin.display().to_string(), &["version"]))?;
    parse_version_output(&text)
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
    if !probe.contains("sing-box") && !probe.to_ascii_lowercase().contains("rust kernel") {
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
    // 按内核二进制自动记录类型（crashcore / singbox），供配置装配分支使用
    ctx.set("crashcore", detect_kernel_flavor(&ctx.core_bin()));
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
    // 内核走分支而不是固定提交号：否则老装"更新内核"只会从打包快照里
    // 重新装回同一个旧内核。
    for remote in kernel_asset_names(&cpucore) {
        if net::get_branch(ctx, &dest, &remote, &FetchOpts::quiet()) {
            return core_check(ctx, &dest, Some("tar.gz"));
        }
    }
    util::remove_file(&dest);
    CoreCheck::Download
}

/// 内核资产候选名。
///
/// 管理器约定 `arm64`，而内核仓库 `tools/pack.sh` 产出的文件名用目标三连里的
/// `aarch64`；两种都试一次，避免每次发版手工改名、忘了就 404。
fn kernel_asset_names(cpucore: &str) -> Vec<String> {
    let mut archs = vec![cpucore.to_string()];
    let alias = match cpucore {
        "arm64" => "aarch64",
        "aarch64" => "arm64",
        _ => "",
    };
    if !alias.is_empty() {
        archs.push(alias.to_string());
    }
    archs
        .into_iter()
        .map(|arch| format!("bin/kernel/CrashCore-linux-{arch}-musl.tar.gz"))
        .collect()
}

/// 启动前检查内核文件（缺失则下载）。
pub fn check_core(ctx: &mut Ctx) -> bool {
    if util::file_size(&ctx.core_bin()) <= 2000 && !core_find(ctx) {
        logx::log(
            ctx,
            &format!("未找到【{}】核心，正在下载！", ctx.core_name()),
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
    use super::{kernel_asset_names, parse_version_output};

    #[test]
    fn kernel_asset_names_cover_arch_aliases() {
        assert_eq!(
            kernel_asset_names("arm64"),
            vec![
                "bin/kernel/CrashCore-linux-arm64-musl.tar.gz".to_string(),
                "bin/kernel/CrashCore-linux-aarch64-musl.tar.gz".to_string(),
            ]
        );
        assert_eq!(
            kernel_asset_names("aarch64"),
            vec![
                "bin/kernel/CrashCore-linux-aarch64-musl.tar.gz".to_string(),
                "bin/kernel/CrashCore-linux-arm64-musl.tar.gz".to_string(),
            ]
        );
        // 未知架构不做别名猜测，避免请求无关文件
        assert_eq!(
            kernel_asset_names("mips"),
            vec!["bin/kernel/CrashCore-linux-mips-musl.tar.gz".to_string()]
        );
    }

    #[test]
    fn parses_rust_kernel_version() {
        let text = "CrashCore-Rs version 0.8.0\n\nEnvironment: rust kernel 0.8.0 aarch64-linux\nTags: x\nCGO: disabled\n";
        assert_eq!(parse_version_output(text).as_deref(), Some("0.8.0"));
    }

    #[test]
    fn parses_legacy_formats() {
        let legacy_rust =
            "sing-box version 1.13.18\n\nEnvironment: rust kernel 0.7.2 aarch64-linux\n";
        assert_eq!(parse_version_output(legacy_rust).as_deref(), Some("0.7.2"));
        let official = "sing-box version 1.13.18\n\nEnvironment: go1.25 linux/arm64\n";
        assert_eq!(parse_version_output(official).as_deref(), Some("1.13.18"));
        assert_eq!(parse_version_output("garbage"), None);
    }
}
