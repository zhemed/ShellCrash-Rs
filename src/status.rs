//! 运行状态与端口检查：对应 menus/running_status.sh、menus/check_port.sh、menu.sh 的 ckstatus。

use crate::ctx::Ctx;
use crate::procx;
use crate::util::{self, Cmd};

/// 运行状态信息。
#[derive(Debug, Clone, Default)]
pub struct RunStatus {
    /// 内存占用（如 "12.34 MB"）
    pub mem_rss: String,
    /// 已运行天数前缀（如 "2天" 或空）
    pub days: String,
    /// 已运行时长（HH小时MM分SS秒）
    pub time: String,
}

/// 采集内核运行状态（对应 running_status）。
pub fn running_status(ctx: &Ctx) -> RunStatus {
    let mut status = RunStatus::default();
    let Some(pid) = procx::core_last_pid() else {
        return status;
    };
    if let Some(text) = util::read(&std::path::PathBuf::from(format!("/proc/{pid}/status"))) {
        for line in text.lines() {
            if let Some(rest) = line.strip_prefix("VmRSS:") {
                let kb: u64 = rest
                    .split_whitespace()
                    .next()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0);
                status.mem_rss = format!("{:.2} MB", kb as f64 / 1000.0);
                break;
            }
        }
    }
    // 用于延迟启动的校验
    util::touch(&ctx.start_time_file());
    if let Some(text) = util::read(&ctx.start_time_file()) {
        if let Ok(start) = text.trim_matches('\n').trim().parse::<u64>() {
            let now = util::now_epoch();
            let elapsed = now.saturating_sub(start);
            let days = elapsed / 86400;
            status.days = if days == 0 {
                String::new()
            } else {
                format!("{days}天")
            };
            status.time = util::format_duration(elapsed);
        }
    }
    status
}

/// 本机 host 地址（对应 ckstatus 里的自动识别）。
pub fn detect_host(ctx: &Ctx) -> String {
    let configured = ctx.get_str("host").trim().to_string();
    if !configured.is_empty() {
        return configured;
    }
    if let Some(out) = util::stdout(&Cmd::new("ip", &["a"])) {
        if let Some(ip) = pick_lan_ip(&out, true) {
            return ip;
        }
        if let Some(ip) = pick_lan_ip(&out, false) {
            return ip;
        }
    }
    "设备IP地址".to_string()
}

fn pick_lan_ip(ip_output: &str, require_lan_word: bool) -> Option<String> {
    for line in ip_output.lines() {
        if !line.contains("inet ") || !line.contains("global") {
            continue;
        }
        if require_lan_word && !line.contains("lan") {
            continue;
        }
        let Some(idx) = line.find("inet ") else {
            continue;
        };
        let rest = line[idx + 5..].trim();
        let addr = rest.split_whitespace().next().unwrap_or("");
        // 去掉前缀长度：192.168.1.1/24 -> 192.168.1.1
        if let Some(ip) = addr.split('/').next() {
            if ip.starts_with("192.") || ip.starts_with("10.") || ip.starts_with("172.") {
                return Some(ip.to_string());
            }
        }
    }
    None
}

/// 端口是否已被其他进程占用（对应 netstat -ntul 检查）。
pub fn port_in_use(port: u16) -> bool {
    let Some(text) = util::stdout(&Cmd::new("netstat", &["-ntul"])) else {
        return false;
    };
    let needle = format!(":{port} ");
    text.lines().any(|line| line.contains(&needle))
}

/// 检查新端口是否可用（对应 menus/check_port.sh）。
pub fn check_port(ctx: &Ctx, port: &str) -> bool {
    let Ok(value) = port.trim().parse::<u16>() else {
        println!("\u{1b}[31m输入错误！请输入正确的数值(1-65535)！\u{1b}[0m");
        return false;
    };
    if value <= 1 {
        println!("\u{1b}[31m输入错误！请输入正确的数值(1-65535)！\u{1b}[0m");
        return false;
    }
    if value == ctx.mix_port() || value == ctx.redir_port() || value == ctx.dns_port() {
        println!("\u{1b}[31m输入错误！请不要输入重复的端口！\u{1b}[0m");
        return false;
    }
    if port_in_use(value) {
        println!("\u{1b}[31m当前端口已被其他进程占用，请重新输入！\u{1b}[0m");
        return false;
    }
    true
}

/// 检查端口冲突并打印占用详情（对应 menu.sh 的 checkport）。
/// 返回发生冲突的端口列表。
pub fn detect_port_conflicts(ctx: &Ctx) -> Vec<u16> {
    let mut conflicts = Vec::new();
    let ports = [
        ctx.dns_port(),
        ctx.mix_port(),
        ctx.redir_port(),
        ctx.redir_port().saturating_add(1),
    ];
    for port in ports {
        if port_in_use(port) {
            conflicts.push(port);
        }
    }
    conflicts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pick_lan_ip_prefers_lan() {
        let text = "    inet 192.168.1.1/24 brd 192.168.1.255 scope global br-lan\n\
                    inet 10.0.0.2/24 scope global eth0\n";
        assert_eq!(pick_lan_ip(text, true).as_deref(), Some("192.168.1.1"));
    }

    #[test]
    fn pick_lan_ip_fallback() {
        let text = "    inet 10.0.0.2/24 scope global eth0\n";
        assert_eq!(pick_lan_ip(text, false).as_deref(), Some("10.0.0.2"));
        assert_eq!(
            pick_lan_ip("    inet 8.8.8.8/32 scope global x\n", false),
            None
        );
    }

    #[test]
    fn check_port_range() {
        let ctx = crate::ctx::Ctx::bootstrap();
        assert!(!check_port(&ctx, "0"));
        assert!(!check_port(&ctx, "70000"));
        assert!(!check_port(&ctx, "abc"));
    }
}
