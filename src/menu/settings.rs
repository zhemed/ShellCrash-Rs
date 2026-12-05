//! 功能设置菜单（对应 menus/2_settings.sh）：DNS 设置、流量过滤、端口/秘钥、IPv6、配置备份还原。

use std::path::Path;

use crate::ctx::Ctx;
use crate::firewall;
use crate::menu::{errornum, line};
use crate::service;
use crate::status;
use crate::util;

/// 功能设置主菜单。
pub fn settings(ctx: &mut Ctx) {
    loop {
        let skip_cert = if ctx.get_str("skip_cert").is_empty() {
            "ON"
        } else {
            ctx.get_str("skip_cert")
        };
        let sniffer_on = if ctx.sniffer() { "ON" } else { "OFF" };
        line();
        println!("\u{1b}[30;47m欢迎使用功能设置菜单：\u{1b}[0m");
        line();
        println!(" 1 路由模式设置：\t\u{1b}[36mTproxy模式\u{1b}[0m（固定）");
        println!(" 2 DNS设置：\t\t\u{1b}[36mmix\u{1b}[0m");
        println!(" 3 透明路由\u{1b}[32m流量过滤\u{1b}[0m");
        if !ctx.disoverride() {
            println!(" 4 跳过证书验证：\t\u{1b}[36m{skip_cert}\u{1b}[0m");
            println!(" 5 启用域名嗅探:\t\u{1b}[36m{sniffer_on}\u{1b}[0m");
            println!(" 6 自定义\u{1b}[32m端口及秘钥\u{1b}[0m");
        }
        println!(
            " 8 ipv6设置：\t\t\u{1b}[36m{}\u{1b}[0m",
            ctx.get_str("ipv6_redir")
        );
        line();
        println!(" 9 \u{1b}[31m重置/备份/还原\u{1b}[0m脚本设置");
        println!(" 0 返回上级菜单 \u{1b}[0m");
        line();
        let num = util::input("请输入对应数字 > ");
        match num.as_str() {
            "0" => return,
            "1" => {
                line();
                println!("当前路由模式：\u{1b}[36mTproxy模式\u{1b}[0m（固定）");
                println!(
                    "\u{1b}[33m本版本只保留 Tproxy 模式，Redir / 混合 / Tun / 旁路由转发已移除\u{1b}[0m"
                );
                util::sleep_secs(1);
            }
            "2" => dns_settings(ctx),
            "3" => {
                set_fw_filter(ctx);
                util::sleep_secs(1);
            }
            "4" => {
                line();
                let value = if ctx.get_str("skip_cert") == "OFF" {
                    println!("\u{1b}[33m已设为开启跳过本地证书验证！！\u{1b}[0m");
                    "ON"
                } else {
                    println!("\u{1b}[33m已设为禁止跳过本地证书验证！！\u{1b}[0m");
                    "OFF"
                };
                ctx.set("skip_cert", value);
            }
            "5" => {
                line();
                let next = if ctx.sniffer() { "OFF" } else { "ON" };
                ctx.set("sniffer", next);
            }
            "6" => {
                if crate::procx::core_running() {
                    line();
                    println!("\u{1b}[33m检测到服务正在运行，需要先停止服务！\u{1b}[0m");
                    let res = util::input("是否停止服务？(1/0) > ");
                    if res == "1" {
                        service::stop(ctx);
                        set_adv_config(ctx);
                    }
                } else {
                    set_adv_config(ctx);
                }
            }
            "8" => set_ipv6(ctx),
            "9" => config_backup_menu(ctx),
            _ => errornum(),
        }
    }
}

/// DNS 设置（对应上游「2 DNS设置」，只保留 CrashCore-Rs 支持的能力）。
///
/// 内核仅支持 MIX（fake-ip）模式：CN 域名走真实 IP，其他走 fake-ip。
/// Route/Redir 模式需要“DNS 经代理查询”，内核 detour 未实现，因此不提供；
/// ECS 优化内核尚未实现，也已移除。
fn dns_settings(ctx: &mut Ctx) {
    loop {
        let protect = if ctx.get_str("dns_protect").is_empty() {
            "ON"
        } else {
            ctx.get_str("dns_protect")
        };
        let hosts = if ctx.get_str("hosts_opt").is_empty() {
            "ON"
        } else {
            ctx.get_str("hosts_opt")
        };
        line();
        println!(
            "当前DNS运行模式为：\u{1b}[30;47m mix \u{1b}[0m   ——CN域名 realip、其他 fake-ip 分流"
        );
        println!(
            "\u{1b}[33mRoute / Redir 模式需要内核支持“DNS 经代理查询”（detour），当前内核不支持，未提供切换；ECS 优化内核尚未实现\u{1b}[0m"
        );
        line();
        println!(" 1 DNS防泄漏：  \u{1b}[36m{protect}\u{1b}[0m      ———启用时少量网站可能连接卡顿");
        println!(" 2 Hosts优化：  \u{1b}[36m{hosts}\u{1b}[0m      ———调用本机hosts并劫持NTP服务");
        println!(
            " 3 DNS劫持端口：\u{1b}[36m{}\u{1b}[0m",
            ctx.dns_redir_port()
        );
        println!(" 4 管理 MIX 模式 Fake-ip 过滤列表");
        println!(" 5 修改 DNS 服务器");
        line();
        println!(" 0 返回上级菜单");
        line();
        let num = util::input("请输入对应数字 > ");
        match num.as_str() {
            "0" => return,
            "1" => {
                line();
                let next = if ctx.get_str("dns_protect") == "OFF" {
                    println!("\u{1b}[32m已开启 DNS 防泄漏！\u{1b}[0m");
                    "ON"
                } else {
                    println!("\u{1b}[33m已关闭 DNS 防泄漏（非 CN 域名会走最终 DNS）\u{1b}[0m");
                    "OFF"
                };
                ctx.set("dns_protect", next);
                println!("\u{1b}[33m需要重启服务后生效！\u{1b}[0m");
                util::sleep_secs(1);
            }
            "2" => {
                line();
                let next = if ctx.get_str("hosts_opt") == "OFF" {
                    println!("\u{1b}[32m已开启 Hosts 优化（本机 hosts + NTP 劫持）\u{1b}[0m");
                    "ON"
                } else {
                    println!("\u{1b}[33m已关闭 Hosts 优化\u{1b}[0m");
                    "OFF"
                };
                ctx.set("hosts_opt", next);
                println!("\u{1b}[33m需要重启服务后生效！\u{1b}[0m");
                util::sleep_secs(1);
            }
            "3" => set_dns_port(ctx),
            "4" => fakeip_filter_menu(ctx),
            "5" => dns_server_menu(ctx),
            _ => errornum(),
        }
    }
}

/// 修改 DNS 监听/劫持端口（同时保证 REDIRECT 目标一致）。
fn set_dns_port(ctx: &mut Ctx) {
    line();
    println!("当前 DNS 端口：\u{1b}[36m{}\u{1b}[0m", ctx.dns_redir_port());
    println!("\u{1b}[33m改端口后需要重启服务；防火墙会把 53 重定向到该端口\u{1b}[0m");
    let port = util::input("请输入新的DNS端口(1-65535，0返回) > ");
    if port.is_empty() || port.trim() == "0" {
        return;
    }
    if status::check_port(ctx, &port) {
        let value = port.trim().to_string();
        ctx.set("dns_port", &value);
        // 让 dns_redir_port 跟随 dns_port，避免监听口与 REDIRECT 目标不一致
        ctx.unset("dns_redir_port");
        println!("\u{1b}[32m设置成功！！！请重启服务生效\u{1b}[0m");
        util::sleep_secs(1);
    } else {
        util::sleep_secs(1);
    }
}

/// MIX 模式 Fake-ip 过滤列表管理。
fn fakeip_filter_menu(ctx: &mut Ctx) {
    let custom = ctx.configs_dir().join("fake_ip_filter");
    let public = ctx.configs_dir().join("fake_ip_filter.list");
    loop {
        let custom_text = util::read(&custom).unwrap_or_default();
        let public_text = util::read(&public).unwrap_or_default();
        let merged = format!("{custom_text}\n{public_text}");
        let filters = crate::singbox::dns::classify_fake_ip_filters(&merged);
        line();
        println!("\u{1b}[30;47mMIX 模式 Fake-ip 过滤列表\u{1b}[0m");
        println!(
            "生效条目：精确域名 \u{1b}[36m{}\u{1b}[0m / 后缀 \u{1b}[36m{}\u{1b}[0m / 正则 \u{1b}[36m{}\u{1b}[0m",
            filters.domains.len(),
            filters.suffixes.len(),
            filters.regexes.len()
        );
        println!(
            "自定义 {} 行（{}），公共列表 {} 行",
            custom_text.lines().filter(|l| !l.trim().is_empty()).count(),
            custom.display(),
            public_text.lines().filter(|l| !l.trim().is_empty()).count()
        );
        println!("\u{1b}[33m格式：域名 / *.后缀 / +.后缀 / 含 * 的正则；# 开头为注释；命中列表的域名走直连解析\u{1b}[0m");
        line();
        println!(" 1 追加自定义条目");
        println!(" 2 查看自定义条目");
        println!(" 3 清空自定义条目");
        println!(" 0 返回上级菜单");
        let num = util::input("请输入对应数字 > ");
        match num.as_str() {
            "0" => return,
            "1" => {
                line();
                println!("逐行输入，空行结束（写入 {})", custom.display());
                let mut added = 0usize;
                loop {
                    let text = util::input("> ");
                    let text = text.trim().to_string();
                    if text.is_empty() {
                        break;
                    }
                    if text.starts_with('#') {
                        continue;
                    }
                    let mut content = util::read(&custom).unwrap_or_default();
                    if !content.is_empty() && !content.ends_with('\n') {
                        content.push('\n');
                    }
                    content.push_str(&text);
                    content.push('\n');
                    let _ = util::write(&custom, &content);
                    added += 1;
                }
                println!("\u{1b}[32m已追加 {added} 条；需要重启服务后生效！\u{1b}[0m");
                util::sleep_secs(1);
            }
            "2" => {
                line();
                if custom_text.trim().is_empty() {
                    println!("（自定义列表为空）");
                } else {
                    print!("{custom_text}");
                }
                line();
                let _ = util::input("按回车返回 > ");
            }
            "3" => {
                line();
                let res = util::input("确认清空自定义条目？（公共列表不受影响）[1/0] > ");
                if res == "1" {
                    let _ = util::write(&custom, "");
                    println!("\u{1b}[32m已清空，需要重启服务后生效！\u{1b}[0m");
                }
                util::sleep_secs(1);
            }
            _ => errornum(),
        }
    }
}

/// 修改 DNS 服务器（直连/最终/引导）。
fn dns_server_menu(ctx: &mut Ctx) {
    loop {
        line();
        println!("\u{1b}[30;47m修改 DNS 服务器\u{1b}[0m");
        println!("\u{1b}[33m支持 udp / tcp / tls(DoT) / https(DoH)，多个用逗号分隔时只取第一个；改完需重启服务\u{1b}[0m");
        line();
        println!(
            " 1 直连DNS（CN域名/直连解析）：\u{1b}[36m{}\u{1b}[0m",
            ctx.dns_nameserver()
        );
        println!(
            " 2 最终DNS（其他域名）：      \u{1b}[36m{}\u{1b}[0m",
            ctx.dns_fallback()
        );
        println!(
            " 3 引导DNS（解析DNS域名）：   \u{1b}[36m{}\u{1b}[0m",
            ctx.dns_resolver()
        );
        println!(" 4 恢复默认");
        println!(" 0 返回上级菜单");
        line();
        let num = util::input("请输入对应数字 > ");
        match num.as_str() {
            "0" => return,
            "1" | "2" | "3" => {
                let (key, label) = match num.as_str() {
                    "1" => ("dns_nameserver", "直连DNS"),
                    "2" => ("dns_fallback", "最终DNS"),
                    _ => ("dns_resolver", "引导DNS"),
                };
                line();
                println!("当前{label}：{}", ctx.get_str(key));
                println!("示例：https://dns.alidns.com/dns-query 或 223.5.5.5 或 tls://1.1.1.1");
                let text = util::input("请输入新的地址（回车取消）> ");
                let text = text.trim();
                if !text.is_empty() {
                    ctx.set(key, text);
                    println!("\u{1b}[32m设置成功！！！需要重启服务后生效\u{1b}[0m");
                    util::sleep_secs(1);
                }
            }
            "4" => {
                for key in ["dns_nameserver", "dns_fallback", "dns_resolver"] {
                    ctx.unset(key);
                }
                println!("\u{1b}[32m已恢复默认 DNS 设置，需要重启服务后生效\u{1b}[0m");
                util::sleep_secs(1);
            }
            _ => errornum(),
        }
    }
}

fn config_backup_menu(ctx: &mut Ctx) {
    line();
    println!(" 1 备份脚本设置");
    println!(" 2 还原脚本设置");
    println!(" 3 重置脚本设置");
    println!(" 0 返回上级菜单");
    line();
    let num = util::input("请输入对应数字 > ");
    let cfg_path = ctx.cfg_path();
    match num.as_str() {
        "" => {
            errornum();
            return;
        }
        "0" => return,
        "1" => {
            let _ = util::copy_file(&cfg_path, &cfg_path.with_extension("cfg.bak"));
            println!("\u{1b}[32m脚本设置已备份！\u{1b}[0m");
        }
        "2" => {
            let bak = cfg_path.with_extension("cfg.bak");
            if bak.exists() {
                let bak2 = cfg_path.with_extension("cfg.bak2");
                let _ = util::rename(&cfg_path, &bak2);
                let _ = util::rename(&bak, &cfg_path);
                let _ = util::rename(&bak2, &bak);
                ctx.reload();
                println!("\u{1b}[32m脚本设置已还原！(被覆盖的配置已备份！)\u{1b}[0m");
            } else {
                println!("\u{1b}[31m找不到备份文件，请先备份脚本设置！\u{1b}[0m");
            }
        }
        "3" => {
            let _ = util::rename(&cfg_path, &cfg_path.with_extension("cfg.bak"));
            crate::install::init(ctx);
            println!("\u{1b}[32m脚本设置已重置！(旧文件已备份！)\u{1b}[0m");
        }
        _ => {
            errornum();
            return;
        }
    }
    println!("\u{1b}[33m请重新启动脚本！\u{1b}[0m");
    std::process::exit(0);
}

// ---------------- 流量过滤 ----------------

/// 流量过滤菜单。
pub fn set_fw_filter(ctx: &mut Ctx) {
    if ctx.get_str("common_ports").is_empty() {
        ctx.set("common_ports", "ON");
    }
    if ctx.get_str("quic_rj").is_empty() {
        ctx.set("quic_rj", "OFF");
    }
    if ctx.get_str("cn_ip_route").is_empty() {
        ctx.set("cn_ip_route", "OFF");
    }
    util::touch(&ctx.configs_dir().join("mac"));
    util::touch(&ctx.configs_dir().join("ip_filter"));
    loop {
        let mac_return = if util::file_size(&ctx.configs_dir().join("mac")) > 0
            || util::file_size(&ctx.configs_dir().join("ip_filter")) > 0
        {
            "ON"
        } else {
            "OFF"
        };
        line();
        println!(
            " 1 过滤非常用端口： \t\u{1b}[36m{}\u{1b}[0m\t————用于过滤P2P流量",
            ctx.get_or("common_ports", "ON")
        );
        println!(" 2 过滤局域网设备：\t\u{1b}[36m{mac_return}\u{1b}[0m\t————使用黑/白名单进行过滤");
        println!(
            " 3 过滤QUIC协议:\t\u{1b}[36m{}\u{1b}[0m\t————优化视频性能",
            ctx.get_or("quic_rj", "OFF")
        );
        println!(
            " 4 过滤CN_IP列表:\t\u{1b}[36m{}\u{1b}[0m\t————优化性能，不兼容Fake-ip",
            ctx.get_or("cn_ip_route", "OFF")
        );
        println!(" 5 自定义透明路由ipv4网段:\t适合vlan等复杂网络环境");
        println!(" 6 自定义保留地址ipv4网段:\t需要以保留地址为访问目标的环境");
        line();
        println!(" 0 返回上级菜单 \u{1b}[0m");
        line();
        let num = util::input("请输入对应数字 > ");
        match num.as_str() {
            "0" => return,
            "1" => {
                line();
                if crate::procx::core_running() {
                    let res = util::input("切换时将停止服务，是否继续？(1/0) > ");
                    if res == "1" {
                        service::stop(ctx);
                        set_common_ports(ctx);
                    }
                } else {
                    set_common_ports(ctx);
                }
            }
            "2" => {
                let before = util::read(&ctx.configs_dir().join("mac"));
                fw_filter_lan(ctx);
                if crate::procx::core_running()
                    && util::read(&ctx.configs_dir().join("mac")) != before
                {
                    service::restart_notice(ctx);
                }
            }
            "3" => {
                line();
                let next = if ctx.get_str("quic_rj") == "OFF" {
                    println!("\u{1b}[33m已禁止QUIC流量通过ShellCrash内核！！\u{1b}[0m");
                    "ON"
                } else {
                    println!("\u{1b}[33m已取消禁止QUIC协议流量！！\u{1b}[0m");
                    "OFF"
                };
                ctx.set("quic_rj", next);
                util::sleep_secs(1);
            }
            "4" => {
                if util::has_cmd("ipset") {
                    let next = if ctx.get_str("cn_ip_route") == "OFF" {
                        println!("\u{1b}[32m已开启CN_IP绕过内核功能！！\u{1b}[0m");
                        println!(
                            "\u{1b}[31m注意！！！此功能会导致全局模式及一切CN相关规则失效！！！\u{1b}[0m"
                        );
                        util::sleep_secs(2);
                        "ON"
                    } else {
                        println!("\u{1b}[33m已禁用CN_IP绕过内核功能！！\u{1b}[0m");
                        "OFF"
                    };
                    ctx.set("cn_ip_route", next);
                } else {
                    println!("\u{1b}[31m当前设备缺少ipset模块，无法启用绕过功能！！\u{1b}[0m");
                    util::sleep_secs(1);
                }
            }
            "5" => set_cust_host_ipv4(ctx),
            "6" => set_reserve_ipv4(ctx),
            _ => errornum(),
        }
    }
}

/// 常用端口过滤（set_common_ports）。
pub fn set_common_ports(ctx: &mut Ctx) {
    if ctx.get_str("multiport").is_empty() {
        ctx.set("multiport", "22,80,443,8080,8443");
    }
    loop {
        line();
        println!("\u{1b}[31m注意：\u{1b}[0mMIX模式下，所有fake-ip来源的非常用端口流量不会被过滤");
        println!("当前放行端口：\u{1b}[36m{}\u{1b}[0m", ctx.multiport());
        line();
        println!(
            " 1 启用/关闭端口过滤:\t\u{1b}[36m{}\u{1b}[0m",
            ctx.get_or("common_ports", "ON")
        );
        println!(" 2 添加放行端口");
        println!(" 3 移除指定放行端口");
        println!(" 4 重置默认放行端口");
        println!(" 5 重置为旧版放行端口");
        println!(" 0 返回上级菜单");
        line();
        let num = util::input("请输入对应数字 > ");
        match num.as_str() {
            "1" => {
                let next = if ctx.get_str("common_ports") == "ON" {
                    "OFF"
                } else {
                    "ON"
                };
                ctx.set("common_ports", next);
            }
            "2" => {
                let multiport = ctx.multiport();
                let count = multiport.split(',').filter(|s| !s.is_empty()).count();
                if count >= 15 {
                    println!("\u{1b}[31m最多支持设置放行15个端口，请先减少一些！\u{1b}[0m");
                } else {
                    let port = util::input("请输入要放行的端口号 > ");
                    if multiport.split(',').any(|p| p.trim() == port.trim()) {
                        println!("\u{1b}[31m输入错误！请勿重复添加！\u{1b}[0m");
                    } else if !valid_port_text(&port) {
                        println!("\u{1b}[31m输入错误！请输入正确的数值(1-65535)！\u{1b}[0m");
                    } else {
                        let new_list = format!("{multiport},{}", port.trim());
                        ctx.set("multiport", new_list.trim_start_matches(','));
                    }
                }
                util::sleep_secs(1);
            }
            "3" => {
                let multiport = ctx.multiport();
                let port = util::input("请输入要移除的端口号 > ");
                let exists = multiport.split(',').any(|p| p.trim() == port.trim());
                if !exists {
                    println!("\u{1b}[31m输入错误！请输入已添加过的端口！\u{1b}[0m");
                } else if !valid_port_text(&port) {
                    println!("\u{1b}[31m输入错误！请输入正确的数值(1-65535)！\u{1b}[0m");
                } else {
                    let kept: Vec<&str> = multiport
                        .split(',')
                        .filter(|p| p.trim() != port.trim())
                        .collect();
                    ctx.set("multiport", &kept.join(","));
                }
                util::sleep_secs(1);
            }
            "4" => {
                ctx.set("multiport", "");
                util::sleep_secs(1);
            }
            "5" => {
                ctx.set(
                    "multiport",
                    "22,80,143,194,443,465,587,853,993,995,5222,8080,8443",
                );
                util::sleep_secs(1);
            }
            "0" => return,
            _ => {
                errornum();
                return;
            }
        }
    }
}

fn valid_port_text(text: &str) -> bool {
    match text.trim().parse::<u32>() {
        Ok(p) => (1..=65535).contains(&p),
        Err(_) => false,
    }
}

/// 自定义透明路由网段（set_cust_host_ipv4）。
fn set_cust_host_ipv4(ctx: &mut Ctx) {
    if ctx.get_str("replace_default_host_ipv4").is_empty() {
        ctx.set("replace_default_host_ipv4", "OFF");
    }
    let host = firewall::getlanip(ctx);
    let host_ipv4 = host.ipv4.join(" ");
    loop {
        line();
        println!("当前默认透明路由的网段为: \u{1b}[32m{host_ipv4}\u{1b}[0m");
        println!(
            "当前已添加的自定义网段为:\u{1b}[36m{}\u{1b}[0m",
            ctx.get_str("cust_host_ipv4")
        );
        line();
        println!(" 1 移除所有自定义网段");
        println!(
            " 2 使用自定义网段覆盖默认网段\t\u{1b}[36m{}\u{1b}[0m",
            ctx.get_or("replace_default_host_ipv4", "OFF")
        );
        println!(" 0 返回上级菜单");
        let text = util::input("请输入对应的序号或需要额外添加的网段 > ");
        match text.as_str() {
            "0" => return,
            "1" => {
                ctx.unset("cust_host_ipv4");
            }
            "2" => {
                let next = if ctx.get_str("replace_default_host_ipv4") == "OFF" {
                    "ON"
                } else {
                    "OFF"
                };
                ctx.set("replace_default_host_ipv4", next);
            }
            other => {
                let current = ctx.get_str("cust_host_ipv4").to_string();
                if is_valid_cidr(other) && !current.split_whitespace().any(|s| s == other) {
                    let new_value = if current.is_empty() {
                        other.to_string()
                    } else {
                        format!("{current} {other}")
                    };
                    ctx.set("cust_host_ipv4", &new_value);
                } else {
                    line();
                    println!("\u{1b}[31m请输入正确的网段地址！\u{1b}[0m");
                }
                util::sleep_secs(1);
            }
        }
    }
}

/// 自定义保留地址网段（set_fw_filter 选项 6）。
fn set_reserve_ipv4(ctx: &mut Ctx) {
    let current = if ctx.get_str("reserve_ipv4").trim().is_empty() {
        "0.0.0.0/8 10.0.0.0/8 127.0.0.0/8 100.64.0.0/10 169.254.0.0/16 172.16.0.0/12 192.168.0.0/16 224.0.0.0/4 240.0.0.0/4".to_string()
    } else {
        ctx.get_str("reserve_ipv4").trim().to_string()
    };
    println!("当前网段：\u{1b}[36m{current}\u{1b}[0m");
    println!(
        "\u{1b}[33m地址必须是空格分隔，错误的设置可能导致网络回环或启动报错，请务必谨慎！\u{1b}[0m"
    );
    let text = util::input("请输入 > ");
    if text.trim().is_empty() {
        return;
    }
    let all_valid = text.split_whitespace().all(is_valid_cidr);
    if all_valid {
        let value = text.split_whitespace().collect::<Vec<_>>().join(" ");
        ctx.set("reserve_ipv4", &value);
        println!("已将保留地址网段设为：\u{1b}[32m{value}\u{1b}[0m");
    } else {
        println!("\u{1b}[31m输入有误，操作已取消！\u{1b}[0m");
    }
    util::sleep_secs(1);
}

fn is_valid_cidr(text: &str) -> bool {
    let (ip, prefix) = match text.split_once('/') {
        Some((ip, p)) => (ip, Some(p)),
        None => (text, None),
    };
    if !is_valid_ipv4(ip) {
        return false;
    }
    match prefix {
        None => true,
        Some(p) => p.parse::<u8>().map(|n| n <= 32).unwrap_or(false),
    }
}

fn is_valid_ipv4(text: &str) -> bool {
    let parts: Vec<&str> = text.split('.').collect();
    if parts.len() != 4 {
        return false;
    }
    parts.iter().all(|p| {
        !p.is_empty()
            && p.len() <= 3
            && p.chars().all(|c| c.is_ascii_digit())
            && p.parse::<u16>().map(|n| n <= 255).unwrap_or(false)
    }) && !text.starts_with("0.")
}

// ---------------- 局域网设备过滤 ----------------

struct LeaseDb {
    lines: Vec<Vec<String>>,
}

impl LeaseDb {
    /// 查找 DHCP 租约文件。
    fn load() -> Self {
        let candidates = [
            "/var/lib/dhcp/dhcpd.leases",
            "/var/lib/dhcpd/dhcpd.leases",
            "/tmp/dhcp.leases",
            "/tmp/dnsmasq.leases",
        ];
        for path in candidates {
            if util::is_file(Path::new(path)) {
                let text = util::read(Path::new(path)).unwrap_or_default();
                let lines = text
                    .lines()
                    .filter(|l| !l.trim().is_empty())
                    .map(|l| {
                        l.split_whitespace()
                            .map(|s| s.to_string())
                            .collect::<Vec<_>>()
                    })
                    .filter(|fields| fields.len() >= 3)
                    .collect();
                return LeaseDb { lines };
            }
        }
        LeaseDb { lines: Vec::new() }
    }

    fn dev_info(&self, dev: &str) -> (String, String, String) {
        for fields in &self.lines {
            if fields.iter().any(|f| f == dev) {
                let mac = fields.get(1).cloned().unwrap_or_default();
                let ip = fields.get(2).cloned().unwrap_or_default();
                let name = fields.get(3).cloned().unwrap_or_else(|| "未知设备".into());
                let ip = if ip.is_empty() { dev.to_string() } else { ip };
                let mac = if mac.is_empty() { dev.to_string() } else { mac };
                let name = if name.is_empty() {
                    "未知设备".into()
                } else {
                    name
                };
                return (ip, mac, name);
            }
        }
        (dev.to_string(), dev.to_string(), "未知设备".to_string())
    }
}

fn read_lines(path: &Path) -> Vec<String> {
    util::read(path)
        .map(|t| {
            t.lines()
                .filter(|l| !l.trim().is_empty())
                .map(|s| s.to_string())
                .collect()
        })
        .unwrap_or_default()
}

fn write_lines(path: &Path, lines: &[String]) {
    let mut text = lines.join("\n");
    if !text.is_empty() {
        text.push('\n');
    }
    let _ = util::write(path, &text);
}

/// 局域网设备过滤主菜单（fw_filter_lan）。
fn fw_filter_lan(ctx: &mut Ctx) {
    let mac_path = ctx.configs_dir().join("mac");
    let ip_path = ctx.configs_dir().join("ip_filter");
    let macfilter_type = ctx.macfilter_type();
    let (over, scrip) = if macfilter_type == "黑名单" {
        ("白名单", "不")
    } else {
        ("黑名单", "")
    };
    let db = LeaseDb::load();

    line();
    println!("\u{1b}[30;47m请在此添加或移除设备\u{1b}[0m");
    println!("当前过滤方式为：\u{1b}[33m{macfilter_type}模式\u{1b}[0m");
    println!("仅列表内设备流量\u{1b}[36m{scrip}经过\u{1b}[0m内核");
    let macs = read_lines(&mac_path);
    let ips = read_lines(&ip_path);
    if !macs.is_empty() {
        line();
        println!("当前已过滤设备为：\u{1b}[36m");
        println!("\u{1b}[33m 设备mac/ip地址       设备名称\u{1b}[0m");
        for dev in &macs {
            let (_, mac, name) = db.dev_info(dev);
            println!("\u{1b}[36m{mac} \u{1b}[0m{name}");
        }
        for dev in &ips {
            let (ip, _, name) = db.dev_info(dev);
            println!("\u{1b}[32m{ip}  \u{1b}[0m{name}");
        }
        line();
    }
    println!(" 1 切换为\u{1b}[33m{over}模式\u{1b}[0m");
    println!(" 2 \u{1b}[32m添加指定设备(mac地址)\u{1b}[0m");
    println!(" 3 \u{1b}[32m添加指定设备(IP地址/网段)\u{1b}[0m");
    println!(" 4 \u{1b}[36m移除指定设备\u{1b}[0m");
    println!(" 9 \u{1b}[31m清空整个列表\u{1b}[0m");
    println!(" 0 返回上级菜单");
    let num = util::input("请输入对应数字 > ");
    match num.as_str() {
        "0" => {}
        "1" => {
            let next = if macfilter_type == "黑名单" {
                "白名单"
            } else {
                "黑名单"
            };
            ctx.set("macfilter_type", next);
            line();
            println!("\u{1b}[32m已切换为{next}模式！\u{1b}[0m");
            fw_filter_lan(ctx);
        }
        "2" => {
            add_mac(ctx, &db);
            fw_filter_lan(ctx);
        }
        "3" => {
            add_ip(ctx, &db);
            fw_filter_lan(ctx);
        }
        "4" => {
            del_all(ctx, &db);
            fw_filter_lan(ctx);
        }
        "9" => {
            let _ = util::write(&mac_path, "");
            let _ = util::write(&ip_path, "");
            line();
            println!("\u{1b}[31m设备列表已清空！\u{1b}[0m");
            fw_filter_lan(ctx);
        }
        _ => errornum(),
    }
}

fn add_mac(ctx: &mut Ctx, db: &LeaseDb) {
    let mac_path = ctx.configs_dir().join("mac");
    loop {
        line();
        println!("已添加的mac地址：");
        print!("{}", util::read(&mac_path).unwrap_or_default());
        line();
        println!("\u{1b}[33m序号   设备IP       设备mac地址       设备名称\u{1b}[32m");
        for (idx, fields) in db.lines.iter().enumerate() {
            let ip = fields.get(2).cloned().unwrap_or_default();
            let mac = fields.get(1).cloned().unwrap_or_default();
            let name = fields.get(3).cloned().unwrap_or_default();
            println!(" {} {ip} {mac} {name}", idx + 1);
        }
        println!("\u{1b}[0m-----------------------------------------------");
        println!("手动输入mac地址时仅支持\u{1b}[32mxx:xx:xx:xx:xx:xx\u{1b}[0m的形式");
        println!(" 0 或回车 结束添加");
        line();
        let num = util::input("请输入对应序号或直接输入mac地址 > ");
        if num.is_empty() || num == "0" {
            return;
        }
        let mut lines = read_lines(&mac_path);
        if is_valid_mac(&num) {
            if !lines.iter().any(|l| l == &num) {
                lines.push(num.to_lowercase());
                write_lines(&mac_path, &lines);
            } else {
                line();
                println!("\u{1b}[31m已添加的设备，请勿重复添加！\u{1b}[0m");
            }
        } else if let Ok(idx) = num.parse::<usize>() {
            if idx >= 1 && idx <= db.lines.len() {
                let mac = db.lines[idx - 1]
                    .get(1)
                    .cloned()
                    .unwrap_or_default()
                    .to_lowercase();
                if !lines.iter().any(|l| l == &mac) {
                    lines.push(mac);
                    write_lines(&mac_path, &lines);
                } else {
                    line();
                    println!("\u{1b}[31m已添加的设备，请勿重复添加！\u{1b}[0m");
                }
            } else {
                line();
                println!("\u{1b}[31m输入有误，请重新输入！\u{1b}[0m");
            }
        } else {
            line();
            println!("\u{1b}[31m输入有误，请重新输入！\u{1b}[0m");
        }
    }
}

fn add_ip(ctx: &mut Ctx, db: &LeaseDb) {
    let ip_path = ctx.configs_dir().join("ip_filter");
    loop {
        line();
        println!("已添加的IP地址(段)：");
        print!("{}", util::read(&ip_path).unwrap_or_default());
        line();
        println!("\u{1b}[33m序号   设备IP     设备名称\u{1b}[32m");
        for (idx, fields) in db.lines.iter().enumerate() {
            let ip = fields.get(2).cloned().unwrap_or_default();
            let name = fields.get(3).cloned().unwrap_or_default();
            println!(" {} {ip} {name}", idx + 1);
        }
        println!("\u{1b}[0m-----------------------------------------------");
        println!("手动输入时仅支持\u{1b}[32m 192.168.1.0/24\u{1b}[0m 或 \u{1b}[32m192.168.1.0\u{1b}[0m 的形式");
        println!("不支持ipv6地址过滤，如有需求请使用mac地址过滤");
        println!(" 0 或回车 结束添加");
        line();
        let num = util::input("请输入对应序号或直接输入IP地址段 > ");
        if num.is_empty() || num == "0" {
            return;
        }
        let mut lines = read_lines(&ip_path);
        if is_valid_cidr(&num) {
            if !lines.iter().any(|l| l == &num) {
                lines.push(num.clone());
                write_lines(&ip_path, &lines);
            } else {
                line();
                println!("\u{1b}[31m已添加的地址，请勿重复添加！\u{1b}[0m");
            }
        } else if let Ok(idx) = num.parse::<usize>() {
            if idx >= 1 && idx <= db.lines.len() {
                let ip = db.lines[idx - 1].get(2).cloned().unwrap_or_default();
                if !lines.iter().any(|l| l == &ip) && !ip.is_empty() {
                    lines.push(ip);
                    write_lines(&ip_path, &lines);
                } else {
                    line();
                    println!("\u{1b}[31m已添加的地址，请勿重复添加！\u{1b}[0m");
                }
            } else {
                line();
                println!("\u{1b}[31m输入有误，请重新输入！\u{1b}[0m");
            }
        } else {
            line();
            println!("\u{1b}[31m输入有误，请重新输入！\u{1b}[0m");
        }
    }
}

fn del_all(ctx: &mut Ctx, db: &LeaseDb) {
    let mac_path = ctx.configs_dir().join("mac");
    let ip_path = ctx.configs_dir().join("ip_filter");
    loop {
        line();
        let macs = read_lines(&mac_path);
        let ips = read_lines(&ip_path);
        if macs.is_empty() && ips.is_empty() {
            println!("\u{1b}[31m列表中没有需要移除的设备！\u{1b}[0m");
            util::sleep_secs(1);
            return;
        }
        println!("请选择需要移除的设备：\u{1b}[36m");
        println!("\u{1b}[33m      设备IP       设备mac地址       设备名称\u{1b}[0m");
        for (index, dev) in macs.iter().chain(ips.iter()).enumerate() {
            let (ip, mac, name) = db.dev_info(dev);
            let index = index + 1;
            println!(" {index} \u{1b}[32m{ip} \u{1b}[36m{mac} \u{1b}[32m{name}\u{1b}[0m");
        }
        line();
        println!("\u{1b}[0m 0 或回车 结束删除");
        let num = util::input("请输入需要移除的设备的对应序号 > ");
        let mac_rows = macs.len();
        if num.is_empty() || num == "0" {
            return;
        }
        let Ok(idx) = num.parse::<usize>() else {
            line();
            println!("\u{1b}[31m输入有误，请重新输入！\u{1b}[0m");
            continue;
        };
        if idx <= mac_rows {
            let mut lines = macs;
            lines.remove(idx - 1);
            write_lines(&mac_path, &lines);
            line();
            println!("\u{1b}[32m对应设备已移除！\u{1b}[0m");
        } else if idx <= mac_rows + ips.len() {
            let mut lines = ips;
            lines.remove(idx - mac_rows - 1);
            write_lines(&ip_path, &lines);
            line();
            println!("\u{1b}[32m对应设备已移除！\u{1b}[0m");
        } else {
            line();
            println!("\u{1b}[31m输入有误，请重新输入！\u{1b}[0m");
        }
    }
}

fn is_valid_mac(text: &str) -> bool {
    let parts: Vec<&str> = text.split(':').collect();
    parts.len() == 6
        && parts
            .iter()
            .all(|p| p.len() == 2 && p.chars().all(|c| c.is_ascii_hexdigit()))
}

// ---------------- 端口/秘钥/IPv6 ----------------

/// 自定义端口及秘钥（set_adv_config）。
pub fn set_adv_config(ctx: &mut Ctx) {
    ctx.reload();
    let table = ctx.table();
    let auth_display = if ctx.authentication().is_empty() {
        "未设置"
    } else {
        "******"
    };
    loop {
        line();
        println!(
            " 1 修改Http/Sock5端口：\t\u{1b}[36m{}\u{1b}[0m",
            ctx.mix_port()
        );
        println!(" 2 设置Http/Sock5密码：\t\u{1b}[36m{auth_display}\u{1b}[0m");
        println!(
            " 3 修改Redir/Tproxy端口：\u{1b}[36m{},{}\u{1b}[0m",
            ctx.redir_port(),
            ctx.redir_port() + 1
        );
        println!(
            " 4 修改DNS监听端口：\t\u{1b}[36m{}\u{1b}[0m",
            ctx.dns_port()
        );
        println!(
            " 5 自定义本机host地址：\t\u{1b}[36m{}\u{1b}[0m",
            status::detect_host(ctx)
        );
        println!(
            " 6 自定义路由表：\t\u{1b}[36m{},{}\u{1b}[0m",
            table,
            table + 1
        );
        println!(" 0 返回上级菜单");
        let num = util::input("请输入对应数字 > ");
        match num.as_str() {
            "0" => return,
            "1" => input_port(ctx, "mix_port"),
            "2" => {
                line();
                println!("格式必须是\u{1b}[32m 用户名:密码 \u{1b}[0m的形式，注意用小写冒号分隔！");
                println!("请尽量不要使用特殊符号！避免产生未知错误！");
                println!("输入 0 删除密码");
                line();
                let input = util::input("请输入Http/Sock5用户名及密码 > ");
                if input == "0" {
                    ctx.set("authentication", "");
                    println!("密码已移除！");
                } else if input.contains(':') {
                    ctx.set("authentication", input.trim());
                    println!("\u{1b}[32m设置成功！！！\u{1b}[0m");
                } else {
                    println!("\u{1b}[31m输入有误，请重新输入！\u{1b}[0m");
                }
            }
            "3" => input_port(ctx, "redir_port"),
            "4" => input_port(ctx, "dns_port"),
            "5" => {
                line();
                println!(
                    "\u{1b}[33m如果你的局域网网段不是192.168.x或172.16.x或10.x开头，请务必修改！\u{1b}[0m"
                );
                println!("\u{1b}[31m设置后如本机host地址有变动，请务必重新修改！\u{1b}[0m");
                line();
                let host = util::input("请输入自定义host地址(输入0移除自定义host) > ");
                if host == "0" {
                    ctx.set("host", "");
                    println!(
                        "\u{1b}[32m已经移除自定义host地址，请重新运行脚本以自动获取host！！！\u{1b}[0m"
                    );
                    std::process::exit(0);
                } else if is_valid_ipv4(&host) {
                    ctx.set("host", &host);
                    println!("\u{1b}[32m设置成功！！！\u{1b}[0m");
                } else {
                    println!("\u{1b}[31m输入错误，请仔细核对！！！\u{1b}[0m");
                }
                util::sleep_secs(1);
            }
            "6" => {
                line();
                println!("\u{1b}[33m仅限 Tproxy 模式路由表出现冲突时才需要设置！\u{1b}[0m");
                let input = util::input("请输入路由表地址(不明勿动！建议102-125之间) > ");
                if !input.trim().is_empty() {
                    let value = if input.trim() == "0" {
                        "100"
                    } else {
                        input.trim()
                    };
                    ctx.set("table", value);
                    println!("\u{1b}[32m设置成功！！！\u{1b}[0m");
                }
            }
            _ => errornum(),
        }
    }
}

fn input_port(ctx: &mut Ctx, key: &str) {
    let port = util::input("请输入端口号(1-65535) > ");
    if status::check_port(ctx, &port) {
        let value = port.trim().to_string();
        ctx.set(key, &value);
        // DNS 监听口变化时让 dns_redir_port 跟随，避免 REDIRECT 目标错位
        if key == "dns_port" {
            ctx.unset("dns_redir_port");
        }
        println!("\u{1b}[32m设置成功！！！\u{1b}[0m");
    } else {
        util::sleep_secs(1);
    }
}

/// IPv6 设置（set_ipv6）。
pub fn set_ipv6(ctx: &mut Ctx) {
    if ctx.get_str("ipv6_redir").is_empty() {
        ctx.set("ipv6_redir", "OFF");
    }
    if ctx.get_str("ipv6_dns").is_empty() {
        ctx.set("ipv6_dns", "ON");
    }
    loop {
        line();
        println!(
            " 1 ipv6透明路由:  \u{1b}[36m{}\u{1b}[0m  ——劫持ipv6流量",
            ctx.get_or("ipv6_redir", "OFF")
        );
        if !ctx.disoverride() {
            println!(
                " 2 ipv6-DNS解析:  \u{1b}[36m{}\u{1b}[0m  ——决定内置DNS是否返回ipv6地址",
                ctx.get_or("ipv6_dns", "ON")
            );
        }
        println!(" 0 返回上级菜单");
        line();
        let num = util::input("请输入对应数字 > ");
        match num.as_str() {
            "0" => return,
            "1" => {
                if ctx.get_str("ipv6_redir") == "OFF" {
                    ctx.set("ipv6_support", "ON");
                    ctx.set("ipv6_redir", "ON");
                    util::sleep_secs(2);
                } else {
                    ctx.set("ipv6_redir", "OFF");
                }
            }
            "2" => {
                let next = if ctx.get_str("ipv6_dns") == "OFF" {
                    "ON"
                } else {
                    "OFF"
                };
                ctx.set("ipv6_dns", next);
            }
            _ => errornum(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipv4_validation() {
        assert!(is_valid_ipv4("192.168.1.1"));
        assert!(!is_valid_ipv4("192.168.1.256"));
        assert!(!is_valid_ipv4("192.168.1"));
        assert!(is_valid_cidr("192.168.1.0/24"));
        assert!(!is_valid_cidr("192.168.1.0/33"));
        assert!(!is_valid_cidr("192.168.1.0/"));
    }

    #[test]
    fn mac_validation() {
        assert!(is_valid_mac("aa:bb:cc:dd:ee:ff"));
        assert!(!is_valid_mac("aa:bb:cc:dd:ee"));
        assert!(!is_valid_mac("zz:bb:cc:dd:ee:ff"));
    }

    #[test]
    fn port_text_validation() {
        assert!(valid_port_text("80"));
        assert!(!valid_port_text("0"));
        assert!(!valid_port_text("65536"));
        assert!(!valid_port_text("x"));
    }
}
