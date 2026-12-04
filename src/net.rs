//! 网络下载：封装 curl / wget，保留原脚本的重试、代理、证书校验与 UA 语义。
//!
//! 语义对应 scripts/libs/web_get.sh 与 web_get_bin.sh：
//! - 内核运行时自动走本机混合端口代理，失败后自动直连重试；
//! - 优先使用支持 `--show-progress` 的 wget，其次 curl，最后退化到普通 wget；
//! - 本项目托管的 bin/ 资产固定到打包提交号，避免分支缓存问题。

use std::path::Path;

use crate::ctx::Ctx;
use crate::procx;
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

fn proxy_envs(ctx: &Ctx) -> Vec<(String, String)> {
    if !procx::core_running() {
        return Vec::new();
    }
    // CrashCore-Rs 的 mixed 入站只支持 SOCKS5 CONNECT，没有 HTTP 代理；
    // 给 wget/curl 设 http_proxy 会让它们卡在代理握手，这里直接走直连。
    if ctx.rust_kernel() {
        return Vec::new();
    }
    let auth = ctx.authentication();
    let auth = if auth.is_empty() {
        String::new()
    } else {
        format!("{auth}@")
    };
    let proxy = format!("http://{auth}127.0.0.1:{}", ctx.mix_port());
    vec![
        ("https_proxy".to_string(), proxy.clone()),
        ("http_proxy".to_string(), proxy),
    ]
}

fn no_proxy_envs() -> Vec<(String, String)> {
    vec![
        ("https_proxy".to_string(), String::new()),
        ("http_proxy".to_string(), String::new()),
    ]
}

/// 下载文件到指定路径；成功返回 true。
pub fn webget(ctx: &Ctx, dest: &Path, url: &str, opts: &FetchOpts) -> bool {
    if let Some(parent) = dest.parent() {
        let _ = util::mkdir_p(parent);
    }
    let envs = proxy_envs(ctx);

    let wget_has_progress = util::has_cmd("wget")
        && util::combined(&Cmd::new("wget", &["--help"])).contains("show-progress");
    if wget_has_progress {
        let cert = !(opts.skip_cert_off || !ctx.skip_cert());
        if wget_attempt(dest, url, opts, 3, true, cert, &envs) {
            return true;
        }
        // 失败后关闭代理再试一次
        return wget_attempt(dest, url, opts, 5, false, cert, &no_proxy_envs());
    }

    if util::has_cmd("curl") {
        let cert = !(opts.skip_cert_off || !ctx.skip_cert());
        if curl_attempt(ctx, dest, url, opts, 3, true, cert, &envs) {
            return true;
        }
        return curl_attempt(ctx, dest, url, opts, 5, false, cert, &no_proxy_envs());
    }

    if util::has_cmd("wget") {
        // 老版本 wget：没有进度条选项
        let mut args: Vec<String> = Vec::new();
        if !opts.echo_on {
            args.push("-q".to_string());
        }
        args.push("-Y".to_string());
        args.push("on".to_string());
        let proxy_flag = args.len() - 1;
        if let Some(ua) = &opts.user_agent {
            args.push(format!("--user-agent={ua}"));
        }
        args.push("-O".to_string());
        args.push(dest.display().to_string());
        args.push(url.to_string());
        if util::status_env(&Cmd::from_parts("wget", args.clone()), &proxy_envs(ctx)) {
            return true;
        }
        args[proxy_flag] = "off".to_string();
        return util::status_env(&Cmd::from_parts("wget", args), &no_proxy_envs());
    }

    println!("No Curl or Wget！！！");
    false
}

fn wget_attempt(
    dest: &Path,
    url: &str,
    opts: &FetchOpts,
    timeout: u32,
    use_proxy: bool,
    cert: bool,
    envs: &[(String, String)],
) -> bool {
    let mut args: Vec<String> = vec![
        "-Y".to_string(),
        if use_proxy { "on" } else { "off" }.to_string(),
    ];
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
    util::status_env(&Cmd::from_parts("wget", args), envs)
}

#[allow(clippy::too_many_arguments)]
fn curl_attempt(
    ctx: &Ctx,
    dest: &Path,
    url: &str,
    opts: &FetchOpts,
    timeout: u32,
    use_proxy: bool,
    cert: bool,
    envs: &[(String, String)],
) -> bool {
    let curl8 = util::stdout(&Cmd::new("curl", &["--version"]))
        .map(|v| v.starts_with("curl 8."))
        .unwrap_or(false);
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
    // curl 8+ 走代理时把混合端口账号密码以 Proxy-Authorization 传给代理
    if use_proxy && curl8 && !ctx.authentication().is_empty() {
        let b64 = util::base64_encode(&ctx.authentication());
        args.push("--proxy-header".to_string());
        args.push(format!("Proxy-Authorization: Basic {b64}"));
    }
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

/// 下载项目内部文件（bin/ 资产固定到提交号）。
pub fn get_bin(ctx: &Ctx, dest: &Path, remote_path: &str, opts: &FetchOpts) -> bool {
    let remote = remote_path.trim_start_matches('/');
    if remote.starts_with("bin/kernel/")
        || remote.starts_with("bin/geodata/")
        || remote == "bin/version"
    {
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
    let url = format!("{}/{}", ctx.update_url(), remote);
    webget(ctx, dest, &url, opts)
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
