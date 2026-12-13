//! 网络下载：封装 curl / wget，保留原脚本的重试、证书校验与 UA 语义。
//!
//! 语义对应 scripts/libs/web_get.sh 与 web_get_bin.sh：
//! - **一律直连**：不使用内核/本机代理（下载逻辑完全由管理器负责）；
//! - 优先使用支持 `--show-progress` 的 wget，其次 curl，最后退化到普通 wget；
//! - 数据库/规则集资产固定到打包提交号（`assets.conf`），避免分支缓存与内容漂移；
//! - 版本清单与内核走分支地址：固定提交号是打包时的快照，用它取清单会让老装
//!   永远只看到"当前版本"，发现不了新发布。

use std::path::Path;

use crate::ctx::Ctx;
use crate::util::{self, Cmd};

/// 下载选项。
#[derive(Debug, Clone, Default)]
pub struct FetchOpts {
    /// 显示下载进度（对应参数 "echoon"）。
    pub echo_on: bool,
    /// 禁止重定向（对应参数 "rediroff"）。
    pub redirect_off: bool,
    /// 强制关闭“跳过证书验证”（对应参数 "skipceroff"）。
    pub skip_cert_off: bool,
    /// 自定义 UA。
    pub user_agent: Option<String>,
}

impl FetchOpts {
    pub fn quiet() -> Self {
        FetchOpts::default()
    }

    pub fn echo() -> Self {
        FetchOpts {
            echo_on: true,
            ..Default::default()
        }
    }

    /// 对应 shell 的位置参数（$3 echo/off，$4 redir，$5 证书，$6 UA）。
    pub fn from_shell_args(arg3: &str, arg4: &str, arg5: &str, ua: Option<&str>) -> Self {
        FetchOpts {
            echo_on: arg3 != "echooff",
            redirect_off: arg4 == "rediroff",
            skip_cert_off: arg5 == "skipceroff",
            user_agent: ua.filter(|s| !s.is_empty()).map(|s| s.to_string()),
        }
    }
}

/// 显式清空代理环境变量，确保 curl 不走任何继承来的代理。
fn direct_envs() -> Vec<(String, String)> {
    [
        "http_proxy",
        "https_proxy",
        "all_proxy",
        "HTTP_PROXY",
        "HTTPS_PROXY",
        "ALL_PROXY",
    ]
    .iter()
    .map(|name| ((*name).to_string(), String::new()))
    .collect()
}

/// 下载文件到指定路径；成功返回 true。
///
/// 下载逻辑归管理器所有：一律直连，不再因为内核在运行就把内核 mixed 端口当代理。
pub fn webget(ctx: &Ctx, dest: &Path, url: &str, opts: &FetchOpts) -> bool {
    if let Some(parent) = dest.parent() {
        let _ = util::mkdir_p(parent);
    }
    let envs = direct_envs();
    let cert = !(opts.skip_cert_off || !ctx.skip_cert());

    let wget_has_progress = util::has_cmd("wget")
        && util::combined(&Cmd::new("wget", &["--help"])).contains("show-progress");
    if wget_has_progress {
        if wget_attempt(dest, url, opts, 3, cert) {
            return true;
        }
        // 失败后用更长的超时再直连重试一次
        return wget_attempt(dest, url, opts, 5, cert);
    }

    if util::has_cmd("curl") {
        if curl_attempt(dest, url, opts, 3, cert, &envs) {
            return true;
        }
        return curl_attempt(dest, url, opts, 5, cert, &envs);
    }

    if util::has_cmd("wget") {
        // 老版本 wget：没有进度条选项
        let mut args: Vec<String> = Vec::new();
        if !opts.echo_on {
            args.push("-q".to_string());
        }
        args.push("-Y".to_string());
        args.push("off".to_string());
        if let Some(ua) = &opts.user_agent {
            args.push(format!("--user-agent={ua}"));
        }
        args.push("-O".to_string());
        args.push(dest.display().to_string());
        args.push(url.to_string());
        return util::status_env(&Cmd::from_parts("wget", args), &envs);
    }

    println!("No Curl or Wget！！！");
    false
}

fn wget_attempt(dest: &Path, url: &str, opts: &FetchOpts, timeout: u32, cert: bool) -> bool {
    // -Y off：忽略任何继承来的代理环境变量
    let mut args: Vec<String> = vec!["-Y".to_string(), "off".to_string()];
    if let Some(ua) = &opts.user_agent {
        args.push("--user-agent".to_string());
        args.push(ua.clone());
    }
    if opts.echo_on {
        args.push("-q".to_string());
        args.push("--show-progress".to_string());
    } else {
        args.push("-q".to_string());
    }
    if opts.redirect_off {
        args.push("--max-redirect=0".to_string());
    }
    // GNU wget 默认 --tries=20，网络异常时会长时间重试导致菜单看起来卡死
    args.push("--tries=1".to_string());
    if cert {
        args.push("--no-check-certificate".to_string());
    }
    args.push("--timeout".to_string());
    args.push(timeout.to_string());
    args.push("-O".to_string());
    args.push(dest.display().to_string());
    args.push(url.to_string());
    util::status(&Cmd::from_parts("wget", args))
}

fn curl_attempt(
    dest: &Path,
    url: &str,
    opts: &FetchOpts,
    timeout: u32,
    cert: bool,
    envs: &[(String, String)],
) -> bool {
    let mut args: Vec<String> = Vec::new();
    if let Some(ua) = &opts.user_agent {
        args.push("--user-agent".to_string());
        args.push(ua.clone());
    }
    args.push("-w".to_string());
    args.push("%{http_code}".to_string());
    args.push("--connect-timeout".to_string());
    args.push(timeout.to_string());
    // 绝对超时兜底：服务端接受连接但不返回响应时不会永久卡住
    args.push("--max-time".to_string());
    args.push("300".to_string());
    if opts.echo_on {
        args.push("-#".to_string());
    } else {
        args.push("-s".to_string());
    }
    if !opts.redirect_off {
        args.push("-L".to_string());
    }
    if cert {
        args.push("-k".to_string());
    }
    args.push("-o".to_string());
    args.push(dest.display().to_string());
    args.push(url.to_string());
    match util::output_env(&Cmd::from_parts("curl", args), envs) {
        Some(out) => String::from_utf8_lossy(&out.stdout).trim() == "200",
        None => false,
    }
}

/// 按分支地址下载（跳过 `assets.conf` 的固定提交号）。
///
/// 版本清单与内核必须用这个：否则已安装的旧版本会一直从打包时的提交号取到
/// 旧清单，更新菜单永远显示"已是最新"。
pub fn get_branch(ctx: &Ctx, dest: &Path, remote_path: &str, opts: &FetchOpts) -> bool {
    let remote = remote_path.trim_start_matches('/');
    let url = format!("{}/{}", ctx.update_url(), remote);
    webget(ctx, dest, &url, opts)
}

/// 下载项目内部文件（数据库/规则集资产固定到提交号，其余走分支）。
pub fn get_bin(ctx: &Ctx, dest: &Path, remote_path: &str, opts: &FetchOpts) -> bool {
    let remote = remote_path.trim_start_matches('/');
    if remote.starts_with("bin/geodata/") {
        let commit = ctx.core_assets_commit();
        let url = if commit.is_empty() {
            format!("{}/{}", ctx.update_url(), remote)
        } else {
            format!("{}/{}/{}", ctx.repo_base_url(), commit, remote)
        };
        if webget(ctx, dest, &url, opts) {
            return true;
        }
    }
    get_branch(ctx, dest, remote, opts)
}

/// 下载内核配置文件等外部链接。
pub fn fetch_external(ctx: &Ctx, dest: &Path, url: &str, opts: &FetchOpts) -> bool {
    webget(ctx, dest, url, opts)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_args_mapping() {
        let o = FetchOpts::from_shell_args("echooff", "rediroff", "skipceroff", Some("UA"));
        assert!(!o.echo_on);
        assert!(o.redirect_off);
        assert!(o.skip_cert_off);
        assert_eq!(o.user_agent.as_deref(), Some("UA"));
        let o = FetchOpts::from_shell_args("echoon", "rediron", "skipceron", None);
        assert!(o.echo_on);
        assert!(!o.redirect_off);
        assert!(!o.skip_cert_off);
        assert!(o.user_agent.is_none());
    }
}
