//! 防火墙：Tproxy + iptables（仅劫持局域网流量）。
//!
//! 对应 scripts/starts/fw_getlanip.sh、fw_iptables.sh、fw_start.sh、fw_stop.sh。
//!
//! 为了可测试，先由 `plan_start` / `plan_stop` 生成完整的命令计划，再由 `apply` 执行；
//! 运行时用 `RealProbe` 探测 iptables/ip6tables 能力，测试里用 `FakeProbe`。

use std::path::Path;

use crate::ctx::Ctx;
use crate::logx;
use crate::util::{self, Cmd};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Family {
    V4,
    V6,
}

/// 系统能力探测（测试可替换）。
pub trait Probe {
    fn has_cmd(&mut self, name: &str) -> bool;
    fn iptables_has_w(&mut self) -> bool;
    fn ip6tables_has_w(&mut self) -> bool;
    fn supports_tproxy(&mut self, family: Family) -> bool;
    fn supports_redirect(&mut self, family: Family) -> bool;
    fn uci_dns_redirect(&mut self) -> bool;
}

/// 真实系统探测。
pub struct RealProbe;

impl Probe for RealProbe {
    fn has_cmd(&mut self, name: &str) -> bool {
        util::has_cmd(name)
    }

    fn iptables_has_w(&mut self) -> bool {
        if !util::has_cmd("iptables") {
            return false;
        }
        util::combined(&Cmd::new("iptables", &["-h"])).contains("-w")
    }

    fn ip6tables_has_w(&mut self) -> bool {
        if !util::has_cmd("ip6tables") {
            return false;
        }
        util::combined(&Cmd::new("ip6tables", &["-h"])).contains("-w")
    }

    fn supports_tproxy(&mut self, family: Family) -> bool {
        let (prog, w) = match family {
            Family::V4 => ("iptables", self.iptables_has_w()),
            Family::V6 => ("ip6tables", self.ip6tables_has_w()),
        };
        if !util::has_cmd(prog) {
            return false;
        }
        let mut args: Vec<String> = Vec::new();
        if w {
            args.push("-w".to_string());
        }
        args.extend(["-j".to_string(), "TPROXY".to_string(), "-h".to_string()]);
        util::combined(&Cmd::from_parts(prog, args)).contains("--on-port")
    }

    fn supports_redirect(&mut self, family: Family) -> bool {
        let (prog, w) = match family {
            Family::V4 => ("iptables", self.iptables_has_w()),
            Family::V6 => ("ip6tables", self.ip6tables_has_w()),
        };
        if !util::has_cmd(prog) {
            return false;
        }
        let mut args: Vec<String> = Vec::new();
        if w {
            args.push("-w".to_string());
        }
        args.extend(["-j".to_string(), "REDIRECT".to_string(), "-h".to_string()]);
        util::combined(&Cmd::from_parts(prog, args)).contains("--to-ports")
    }

    fn uci_dns_redirect(&mut self) -> bool {
        if !util::has_cmd("uci") {
            return false;
        }
        util::stdout(&Cmd::new("uci", &["get", "dhcp.@dnsmasq[0].dns_redirect"]))
            .map(|s| s.trim() == "1")
            .unwrap_or(false)
    }
}

/// 防火墙命令计划。
#[derive(Debug, Default, Clone)]
pub struct Plan {
    pub commands: Vec<Cmd>,
    pub warnings: Vec<(String, Option<u8>)>,
}

impl Plan {
    fn push(&mut self, cmd: Cmd) {
        self.commands.push(cmd);
    }

    fn ipt(&mut self, family: Family, w: bool, args: Vec<String>) {
        let prog = match family {
            Family::V4 => "iptables",
            Family::V6 => "ip6tables",
        };
        let mut full = Vec::new();
        if w {
            full.push("-w".to_string());
        }
        full.extend(args);
        self.push(Cmd::from_parts(prog, full));
    }
}

/// 局域网/本机地址信息。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct HostIps {
    pub ipv4: Vec<String>,
    pub ipv6: Vec<String>,
    pub reserve_ipv4: Vec<String>,
    pub reserve_ipv6: Vec<String>,
}

fn split_ws(s: &str) -> Vec<String> {
    s.split_whitespace().map(|s| s.to_string()).collect()
}

fn join_ws(v: &[String]) -> String {
    v.join(" ")
}

/// 解析 `ip route show scope link` 输出（排除虚拟/隧道接口）。
pub fn parse_lan_ipv4(text: &str) -> Vec<String> {
    const EXCLUDE: &[&str] = &[
        "wan",
        "utun",
        "iot",
        "peer",
        "docker",
        "podman",
        "virbr",
        "vnet",
        "ovs",
        "vmbr",
        "veth",
        "vmnic",
        "vboxnet",
        "lxcbr",
        "xenbr",
        "vEthernet",
    ];
    let mut out = Vec::new();
    for line in text.lines() {
        if EXCLUDE.iter().any(|pat| line.contains(pat)) {
            continue;
        }
        if let Some(first) = line.split_whitespace().next() {
            if !first.is_empty() {
                out.push(first.to_string());
            }
        }
    }
    out
}

/// 解析 `ip -6 route show default` 输出（取第三个字段，即网关地址）。
pub fn parse_default_ipv6(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split_whitespace().collect();
        if fields.len() >= 3 {
            out.push(fields[2].to_string());
        }
    }
    out
}

/// 获取局域网 host 地址（对应 fw_getlanip.sh:getlanip）。
pub fn getlanip(ctx: &Ctx) -> HostIps {
    let mut ipv4: Vec<String> = Vec::new();
    let mut ipv6: Vec<String> = Vec::new();
    let mut i = 1;
    while i <= 20 {
        ipv4 = util::stdout(&Cmd::new("ip", &["route", "show", "scope", "link"]))
            .map(|t| parse_lan_ipv4(&t))
            .unwrap_or_default();
        if ctx.ipv6_redir() {
            ipv6 = util::stdout(&Cmd::new("ip", &["-6", "route", "show", "default"]))
                .map(|t| parse_default_ipv6(&t))
                .unwrap_or_default();
        }
        if util::is_file(&ctx.log_file()) {
            break;
        }
        if !ipv4.is_empty() && !ctx.ipv6_redir() {
            break;
        }
        if !ipv4.is_empty() && !ipv6.is_empty() {
            break;
        }
        util::sleep_secs(1);
        i += 1;
    }

    let cust_ipv4 = split_ws(ctx.get_str("cust_host_ipv4"));
    let replace_default = ctx.get_str("replace_default_host_ipv4") == "ON";
    if replace_default {
        ipv4 = cust_ipv4;
    } else {
        ipv4.extend(cust_ipv4);
    }
    let mut host_ipv4 = join_ws(&ipv4);
    if host_ipv4.trim().is_empty() {
        host_ipv4 = "192.168.0.0/16 10.0.0.0/12 172.16.0.0/12".to_string();
        logx::log(
            ctx,
            "无法获取本地LAN-IPV4网段，请前往流量过滤设置界面设置自定义网段！",
            Some(31),
        );
    }

    let mut v6 = vec!["fe80::/10".to_string(), "fd00::/8".to_string()];
    v6.extend(ipv6);
    let host_ipv6 = join_ws(&v6);

    let reserve_ipv4 = if ctx.get_str("reserve_ipv4").trim().is_empty() {
        "0.0.0.0/8 10.0.0.0/8 127.0.0.0/8 100.64.0.0/10 169.254.0.0/16 172.16.0.0/12 192.168.0.0/16 224.0.0.0/4 240.0.0.0/4".to_string()
    } else {
        ctx.get_str("reserve_ipv4").trim().to_string()
    };
    let reserve_ipv6 = if ctx.get_str("reserve_ipv6").trim().is_empty() {
        "::/128 ::1/128 ::ffff:0:0/96 64:ff9b::/96 100::/64 2001::/32 2001:20::/28 2001:db8::/32 2002::/16 fe80::/10 ff00::/8".to_string()
    } else {
        ctx.get_str("reserve_ipv6").trim().to_string()
    };

    HostIps {
        ipv4: split_ws(&host_ipv4),
        ipv6: split_ws(&host_ipv6),
        reserve_ipv4: split_ws(&reserve_ipv4),
        reserve_ipv6: split_ws(&reserve_ipv6),
    }
}

fn read_list(ctx: &Ctx, name: &str) -> Vec<String> {
    util::read(&ctx.configs_dir().join(name))
        .map(|t| {
            split_ws(&t)
                .into_iter()
                .filter(|s| !s.trim().is_empty())
                .collect()
        })
        .unwrap_or_default()
}

fn ports_args(ctx: &Ctx) -> Vec<String> {
    if ctx.common_ports_on() {
        vec![
            "-m".to_string(),
            "multiport".to_string(),
            "--dports".to_string(),
            ctx.multiport(),
        ]
    } else {
        Vec::new()
    }
}

fn jump_args(ctx: &Ctx) -> Vec<String> {
    vec![
        "TPROXY".to_string(),
        "--on-port".to_string(),
        ctx.tproxy_port().to_string(),
        "--tproxy-mark".to_string(),
        ctx.fwmark().to_string(),
    ]
}

/// 生成防火墙启动计划。
pub fn plan_start(ctx: &Ctx, host: &HostIps, probe: &mut dyn Probe) -> Plan {
    let mut plan = Plan::default();
    // 对应 fw_iptables.sh 顶层的 `iptable='iptables -w'` / `ip6table='ip6tables -w'`
    let w4 = probe.iptables_has_w();
    let w6 = probe.ip6tables_has_w() && probe.has_cmd("ip6tables");
    let macfilter = ctx.macfilter_type();
    let mac_list = read_list(ctx, "mac");
    let ipfilter = read_list(ctx, "ip_filter");
    let dns_mod = ctx.dns_mod();
    let cn_ip_route = ctx.is_on("cn_ip_route");
    let common_ports = ctx.common_ports_on();

    // 1. policy routing（Tproxy）
    plan.push(Cmd::new(
        "ip",
        &[
            "route",
            "add",
            "local",
            "default",
            "dev",
            "lo",
            "table",
            &ctx.table().to_string(),
        ],
    ));
    plan.push(Cmd::new(
        "ip",
        &[
            "rule",
            "add",
            "fwmark",
            &ctx.fwmark().to_string(),
            "table",
            &ctx.table().to_string(),
        ],
    ));
    if ctx.ipv6_redir() {
        plan.push(Cmd::new(
            "ip",
            &[
                "-6",
                "route",
                "add",
                "local",
                "default",
                "dev",
                "lo",
                "table",
                &(ctx.table() + 1).to_string(),
            ],
        ));
        plan.push(Cmd::new(
            "ip",
            &[
                "-6",
                "rule",
                "add",
                "fwmark",
                &ctx.fwmark().to_string(),
                "table",
                &(ctx.table() + 1).to_string(),
            ],
        ));
    }

    // 2. fw_wan：公网访问防火墙（默认开启；fw_wan=OFF 时跳过）
    if ctx.get_str("fw_wan") != "OFF" {
        let reject_ports = ctx.mix_port().to_string();
        for proto in ["tcp", "udp"] {
            plan.ipt(
                Family::V4,
                w4,
                vec![
                    "-I".into(),
                    "INPUT".into(),
                    "-p".into(),
                    proto.into(),
                    "-m".into(),
                    "multiport".into(),
                    "--dports".into(),
                    reject_ports.clone(),
                    "-j".into(),
                    "REJECT".into(),
                ],
            );
            if probe.has_cmd("ip6tables") {
                plan.ipt(
                    Family::V6,
                    w6,
                    vec![
                        "-I".into(),
                        "INPUT".into(),
                        "-p".into(),
                        proto.into(),
                        "-m".into(),
                        "multiport".into(),
                        "--dports".into(),
                        reject_ports.clone(),
                        "-j".into(),
                        "REJECT".into(),
                    ],
                );
            }
        }
        for ip in &host.ipv4 {
            plan.ipt(
                Family::V4,
                w4,
                vec![
                    "-I".into(),
                    "INPUT".into(),
                    "-s".into(),
                    ip.clone(),
                    "-j".into(),
                    "ACCEPT".into(),
                ],
            );
        }
        if probe.has_cmd("ip6tables") {
            for ip in &host.ipv6 {
                plan.ipt(
                    Family::V6,
                    w6,
                    vec![
                        "-I".into(),
                        "INPUT".into(),
                        "-s".into(),
                        ip.clone(),
                        "-j".into(),
                        "ACCEPT".into(),
                    ],
                );
            }
        }
        plan.ipt(
            Family::V4,
            w4,
            vec![
                "-I".into(),
                "INPUT".into(),
                "-i".into(),
                "lo".into(),
                "-j".into(),
                "ACCEPT".into(),
            ],
        );
        if probe.has_cmd("ip6tables") {
            plan.ipt(
                Family::V6,
                w6,
                vec![
                    "-I".into(),
                    "INPUT".into(),
                    "-i".into(),
                    "lo".into(),
                    "-j".into(),
                    "ACCEPT".into(),
                ],
            );
        }
    }

    // 3. Tproxy：仅劫持局域网流量
    plan.push(Cmd::new("modprobe", &["xt_TPROXY"]));
    if probe.supports_tproxy(Family::V4) {
        plan_route(
            &mut plan,
            ctx,
            Family::V4,
            "mangle",
            "PREROUTING",
            "shellcrash_mark",
            host,
            &mac_list,
            &ipfilter,
            &dns_mod,
            cn_ip_route,
            common_ports,
            &macfilter,
            probe,
        );
    } else {
        plan.warnings.push((
            "当前设备内核可能缺少kmod_ipt_tproxy模块支持，已放弃启动相关规则！".to_string(),
            Some(31),
        ));
    }
    if ctx.ipv6_redir() {
        if probe.supports_tproxy(Family::V6) {
            plan_route(
                &mut plan,
                ctx,
                Family::V6,
                "mangle",
                "PREROUTING",
                "shellcrashv6_mark",
                host,
                &mac_list,
                &ipfilter,
                &dns_mod,
                cn_ip_route,
                common_ports,
                &macfilter,
                probe,
            );
        } else {
            plan.warnings.push((
                "当前设备内核可能缺少kmod_ipt_tproxy或者xt_mark模块支持，已放弃启动相关规则！"
                    .to_string(),
                Some(31),
            ));
        }
    }

    // 4. DNS 劫持
    plan_dns(
        &mut plan,
        ctx,
        Family::V4,
        "PREROUTING",
        "shellcrash_dns",
        host,
        &mac_list,
        &ipfilter,
        &macfilter,
        probe,
    );
    let ip6tables_ok = probe.has_cmd("ip6tables");
    if ip6tables_ok && probe.supports_redirect(Family::V6) {
        plan_dns(
            &mut plan,
            ctx,
            Family::V6,
            "PREROUTING",
            "shellcrashv6_dns",
            host,
            &mac_list,
            &ipfilter,
            &macfilter,
            probe,
        );
    } else {
        // 与原脚本一致：ip6tables 不支持 REDIRECT 时退回 REJECT（命令不存在也会静默失败）
        plan.ipt(
            Family::V6,
            w6,
            vec![
                "-I".into(),
                "INPUT".into(),
                "-p".into(),
                "tcp".into(),
                "--dport".into(),
                "53".into(),
                "-j".into(),
                "REJECT".into(),
            ],
        );
        plan.ipt(
            Family::V6,
            w6,
            vec![
                "-I".into(),
                "INPUT".into(),
                "-p".into(),
                "udp".into(),
                "--dport".into(),
                "53".into(),
                "-j".into(),
                "REJECT".into(),
            ],
        );
    }

    // 5. 屏蔽 QUIC
    if ctx.get_str("quic_rj") == "ON" {
        let mut cn4: Vec<String> = Vec::new();
        let mut cn6: Vec<String> = Vec::new();
        if dns_mod != "fake-ip" && cn_ip_route {
            cn4 = vec![
                "-m".into(),
                "set".into(),
                "!".into(),
                "--match-set".into(),
                "cn_ip".into(),
                "dst".into(),
            ];
            cn6 = vec![
                "-m".into(),
                "set".into(),
                "!".into(),
                "--match-set".into(),
                "cn_ip6".into(),
                "dst".into(),
            ];
        }
        let mut args = vec![
            "-I".into(),
            "INPUT".into(),
            "-p".into(),
            "udp".into(),
            "--dport".into(),
            "443".into(),
        ];
        args.extend(cn4);
        args.extend(["-j".into(), "REJECT".into()]);
        plan.ipt(Family::V4, w4, args);
        let mut args = vec![
            "-I".into(),
            "INPUT".into(),
            "-p".into(),
            "udp".into(),
            "--dport".into(),
            "443".into(),
        ];
        args.extend(cn6);
        args.extend(["-j".into(), "REJECT".into()]);
        plan.ipt(Family::V6, w6, args);
    }

    // 6. 移除 openwrt-dnsmasq 的 DNS 重定向
    if probe.uci_dns_redirect() {
        plan.push(Cmd::new("uci", &["del", "dhcp.@dnsmasq[0].dns_redirect"]));
        plan.push(Cmd::new("uci", &["commit", "dhcp.@dnsmasq[0]"]));
    }

    plan
}

#[allow(clippy::too_many_arguments)]
fn plan_route(
    plan: &mut Plan,
    ctx: &Ctx,
    family: Family,
    table: &str,
    chain: &str,
    new_chain: &str,
    host: &HostIps,
    mac_list: &[String],
    ipfilter: &[String],
    dns_mod: &str,
    cn_ip_route: bool,
    common_ports: bool,
    macfilter: &str,
    probe: &mut dyn Probe,
) {
    let w = match family {
        Family::V4 => probe.iptables_has_w(),
        Family::V6 => probe.ip6tables_has_w(),
    };
    let (reserved, host_ips) = match family {
        Family::V4 => (host.reserve_ipv4.clone(), host.ipv4.clone()),
        Family::V6 => (host.reserve_ipv6.clone(), host.ipv6.clone()),
    };

    let mut push = |args: Vec<String>| plan.ipt(family, w, args);
    push(vec![
        "-t".into(),
        table.into(),
        "-N".into(),
        new_chain.into(),
    ]);
    // 过滤 dns
    for proto in ["tcp", "udp"] {
        push(vec![
            "-t".into(),
            table.into(),
            "-A".into(),
            new_chain.into(),
            "-p".into(),
            proto.into(),
            "--dport".into(),
            "53".into(),
            "-j".into(),
            "RETURN".into(),
        ]);
    }
    // 防回环
    push(vec![
        "-t".into(),
        table.into(),
        "-A".into(),
        new_chain.into(),
        "-m".into(),
        "mark".into(),
        "--mark".into(),
        ctx.routing_mark().to_string(),
        "-j".into(),
        "RETURN".into(),
    ]);
    // 未启用常用端口过滤时，放行代理端口自身
    if !common_ports {
        let dports = format!(
            "{},{},{}",
            ctx.mix_port(),
            ctx.redir_port(),
            ctx.tproxy_port()
        );
        for proto in ["tcp", "udp"] {
            push(vec![
                "-t".into(),
                table.into(),
                "-A".into(),
                new_chain.into(),
                "-p".into(),
                proto.into(),
                "-m".into(),
                "multiport".into(),
                "--dports".into(),
                dports.clone(),
                "-j".into(),
                "RETURN".into(),
            ]);
        }
    }
    // 跳过目标保留地址及目标本机网段
    for ip in host_ips.iter().chain(reserved.iter()) {
        push(vec![
            "-t".into(),
            table.into(),
            "-A".into(),
            new_chain.into(),
            "-d".into(),
            ip.clone(),
            "-j".into(),
            "RETURN".into(),
        ]);
    }
    // 绕过 CN_IP
    if dns_mod != "fake-ip" && cn_ip_route {
        let (file, set) = match family {
            Family::V4 => ("cn_ip.txt", "cn_ip"),
            Family::V6 => ("cn_ipv6.txt", "cn_ip6"),
        };
        if util::is_file(&ctx.bindir.join(file)) {
            push(vec![
                "-t".into(),
                table.into(),
                "-A".into(),
                new_chain.into(),
                "-m".into(),
                "set".into(),
                "--match-set".into(),
                set.into(),
                "dst".into(),
                "-j".into(),
                "RETURN".into(),
            ]);
        }
    }
    // 局域网设备过滤：黑名单模式下列表内设备直接 RETURN
    if macfilter != "白名单" {
        for mac in mac_list {
            push(vec![
                "-t".into(),
                table.into(),
                "-A".into(),
                new_chain.into(),
                "-m".into(),
                "mac".into(),
                "--mac-source".into(),
                mac.clone(),
                "-j".into(),
                "RETURN".into(),
            ]);
        }
        if matches!(family, Family::V4) {
            for ip in ipfilter {
                push(vec![
                    "-t".into(),
                    table.into(),
                    "-A".into(),
                    new_chain.into(),
                    "-s".into(),
                    ip.clone(),
                    "-j".into(),
                    "RETURN".into(),
                ]);
            }
        }
    }

    let whitelist_active = macfilter == "白名单" && (!mac_list.is_empty() || !ipfilter.is_empty());
    let ports = ports_args(ctx);
    let jump = jump_args(ctx);
    for proto in ["tcp", "udp"] {
        if whitelist_active {
            for mac in mac_list {
                let mut a = vec![
                    "-t".into(),
                    table.into(),
                    "-A".into(),
                    new_chain.into(),
                    "-p".into(),
                    proto.into(),
                    "-m".into(),
                    "mac".into(),
                    "--mac-source".into(),
                    mac.clone(),
                    "-j".into(),
                ];
                a.extend(jump.clone());
                push(a);
            }
            if matches!(family, Family::V4) {
                for ip in ipfilter {
                    let mut a = vec![
                        "-t".into(),
                        table.into(),
                        "-A".into(),
                        new_chain.into(),
                        "-p".into(),
                        proto.into(),
                        "-s".into(),
                        ip.clone(),
                        "-j".into(),
                    ];
                    a.extend(jump.clone());
                    push(a);
                }
            }
        } else {
            for ip in &host_ips {
                let mut a = vec![
                    "-t".into(),
                    table.into(),
                    "-A".into(),
                    new_chain.into(),
                    "-p".into(),
                    proto.into(),
                    "-s".into(),
                    ip.clone(),
                    "-j".into(),
                ];
                a.extend(jump.clone());
                push(a);
            }
        }
        // 将所在链指定流量指向 shellcrash 链表
        let mut ins = vec![
            "-t".into(),
            table.into(),
            "-I".into(),
            chain.into(),
            "-p".into(),
            proto.into(),
        ];
        ins.extend(ports.clone());
        ins.extend(["-j".into(), new_chain.into()]);
        push(ins);

        if (dns_mod == "mix" || dns_mod == "fake-ip") && common_ports {
            let dest = match family {
                Family::V4 => "28.0.0.0/8",
                Family::V6 => "fc00::/16",
            };
            push(vec![
                "-t".into(),
                table.into(),
                "-I".into(),
                chain.into(),
                "-p".into(),
                proto.into(),
                "-d".into(),
                dest.into(),
                "-j".into(),
                new_chain.into(),
            ]);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn plan_dns(
    plan: &mut Plan,
    ctx: &Ctx,
    family: Family,
    chain: &str,
    new_chain: &str,
    host: &HostIps,
    mac_list: &[String],
    ipfilter: &[String],
    macfilter: &str,
    probe: &mut dyn Probe,
) {
    let w = match family {
        Family::V4 => probe.iptables_has_w(),
        Family::V6 => probe.ip6tables_has_w(),
    };
    let host_ips = match family {
        Family::V4 => host.ipv4.clone(),
        Family::V6 => host.ipv6.clone(),
    };
    let dns_port = ctx.dns_redir_port().to_string();
    let mut push = |args: Vec<String>| plan.ipt(family, w, args);

    push(vec![
        "-t".into(),
        "nat".into(),
        "-N".into(),
        new_chain.into(),
    ]);
    push(vec![
        "-t".into(),
        "nat".into(),
        "-A".into(),
        new_chain.into(),
        "-m".into(),
        "mark".into(),
        "--mark".into(),
        ctx.routing_mark().to_string(),
        "-j".into(),
        "RETURN".into(),
    ]);
    if macfilter != "白名单" {
        for mac in mac_list {
            push(vec![
                "-t".into(),
                "nat".into(),
                "-A".into(),
                new_chain.into(),
                "-m".into(),
                "mac".into(),
                "--mac-source".into(),
                mac.clone(),
                "-j".into(),
                "RETURN".into(),
            ]);
        }
        if matches!(family, Family::V4) {
            for ip in ipfilter {
                push(vec![
                    "-t".into(),
                    "nat".into(),
                    "-A".into(),
                    new_chain.into(),
                    "-s".into(),
                    ip.clone(),
                    "-j".into(),
                    "RETURN".into(),
                ]);
            }
        }
    }
    let whitelist_active = macfilter == "白名单" && (!mac_list.is_empty() || !ipfilter.is_empty());
    if whitelist_active {
        // 与原脚本一致：按设备逐条添加 tcp、udp 规则
        for mac in mac_list {
            for proto in ["tcp", "udp"] {
                push(vec![
                    "-t".into(),
                    "nat".into(),
                    "-A".into(),
                    new_chain.into(),
                    "-p".into(),
                    proto.into(),
                    "-m".into(),
                    "mac".into(),
                    "--mac-source".into(),
                    mac.clone(),
                    "-j".into(),
                    "REDIRECT".into(),
                    "--to-ports".into(),
                    dns_port.clone(),
                ]);
            }
        }
        if matches!(family, Family::V4) {
            for ip in ipfilter {
                for proto in ["tcp", "udp"] {
                    push(vec![
                        "-t".into(),
                        "nat".into(),
                        "-A".into(),
                        new_chain.into(),
                        "-p".into(),
                        proto.into(),
                        "-s".into(),
                        ip.clone(),
                        "-j".into(),
                        "REDIRECT".into(),
                        "--to-ports".into(),
                        dns_port.clone(),
                    ]);
                }
            }
        }
    } else {
        for ip in &host_ips {
            for proto in ["tcp", "udp"] {
                push(vec![
                    "-t".into(),
                    "nat".into(),
                    "-A".into(),
                    new_chain.into(),
                    "-p".into(),
                    proto.into(),
                    "-s".into(),
                    ip.clone(),
                    "-j".into(),
                    "REDIRECT".into(),
                    "--to-ports".into(),
                    dns_port.clone(),
                ]);
            }
        }
    }
    // ipv6 屏蔽外部请求
    if matches!(family, Family::V6) {
        for proto in ["tcp", "udp"] {
            push(vec![
                "-t".into(),
                "nat".into(),
                "-A".into(),
                new_chain.into(),
                "-p".into(),
                proto.into(),
                "-j".into(),
                "RETURN".into(),
            ]);
        }
    }
    for proto in ["tcp", "udp"] {
        push(vec![
            "-t".into(),
            "nat".into(),
            "-I".into(),
            chain.into(),
            "-p".into(),
            proto.into(),
            "--dport".into(),
            "53".into(),
            "-j".into(),
            new_chain.into(),
        ]);
    }
}

/// 生成防火墙停止计划（对应 fw_stop.sh）。
pub fn plan_stop(ctx: &Ctx, host: &HostIps, probe: &mut dyn Probe) -> Plan {
    let mut plan = Plan::default();
    let ports = ports_args(ctx);
    let dns_mod = ctx.dns_mod();
    let cn_ip_route = ctx.get_str("cn_ip_route") != "OFF";
    let mut set_cn = Vec::new();
    let mut set_cn6 = Vec::new();
    if dns_mod != "fake-ip" && cn_ip_route {
        set_cn = vec![
            "-m".into(),
            "set".into(),
            "!".into(),
            "--match-set".into(),
            "cn_ip".into(),
            "dst".into(),
        ];
        set_cn6 = vec![
            "-m".into(),
            "set".into(),
            "!".into(),
            "--match-set".into(),
            "cn_ip6".into(),
            "dst".into(),
        ];
    }

    if probe.has_cmd("iptables") {
        let w = probe.iptables_has_w();
        let mut del = |args: Vec<String>| plan.ipt(Family::V4, w, args);
        for proto in ["tcp", "udp"] {
            del(vec![
                "-t".into(),
                "nat".into(),
                "-D".into(),
                "PREROUTING".into(),
                "-p".into(),
                proto.into(),
                "--dport".into(),
                "53".into(),
                "-j".into(),
                "shellcrash_dns".into(),
            ]);
        }
        for proto in ["tcp", "udp"] {
            let mut a = vec![
                "-t".into(),
                "mangle".into(),
                "-D".into(),
                "PREROUTING".into(),
                "-p".into(),
                proto.into(),
            ];
            a.extend(ports.clone());
            a.extend(["-j".into(), "shellcrash_mark".into()]);
            del(a);
        }
        for proto in ["tcp", "udp"] {
            del(vec![
                "-t".into(),
                "mangle".into(),
                "-D".into(),
                "PREROUTING".into(),
                "-p".into(),
                proto.into(),
                "-d".into(),
                "28.0.0.0/8".into(),
                "-j".into(),
                "shellcrash_mark".into(),
            ]);
        }
        for proto in ["tcp", "udp"] {
            del(vec![
                "-t".into(),
                "mangle".into(),
                "-D".into(),
                "PREROUTING".into(),
                "-m".into(),
                "mark".into(),
                "--mark".into(),
                ctx.fwmark().to_string(),
                "-p".into(),
                proto.into(),
                "-j".into(),
                "TPROXY".into(),
                "--on-port".into(),
                ctx.tproxy_port().to_string(),
            ]);
        }
        let mut a = vec![
            "-D".into(),
            "INPUT".into(),
            "-p".into(),
            "udp".into(),
            "--dport".into(),
            "443".into(),
        ];
        a.extend(set_cn.clone());
        a.extend(["-j".into(), "REJECT".into()]);
        del(a);
        del(vec![
            "-D".into(),
            "INPUT".into(),
            "-i".into(),
            "lo".into(),
            "-j".into(),
            "ACCEPT".into(),
        ]);
        for ip in &host.ipv4 {
            del(vec![
                "-D".into(),
                "INPUT".into(),
                "-s".into(),
                ip.clone(),
                "-j".into(),
                "ACCEPT".into(),
            ]);
        }
        for proto in ["tcp", "udp"] {
            del(vec![
                "-D".into(),
                "INPUT".into(),
                "-p".into(),
                proto.into(),
                "-m".into(),
                "multiport".into(),
                "--dports".into(),
                ctx.mix_port().to_string(),
                "-j".into(),
                "REJECT".into(),
            ]);
        }
        for table in ["nat", "mangle"] {
            let chain = if table == "nat" {
                "shellcrash_dns"
            } else {
                "shellcrash_mark"
            };
            del(vec!["-t".into(), table.into(), "-F".into(), chain.into()]);
            del(vec!["-t".into(), table.into(), "-X".into(), chain.into()]);
        }
    }

    if probe.has_cmd("ip6tables") {
        let w = probe.ip6tables_has_w();
        let mut del = |args: Vec<String>| plan.ipt(Family::V6, w, args);
        for proto in ["tcp", "udp"] {
            del(vec![
                "-t".into(),
                "nat".into(),
                "-D".into(),
                "PREROUTING".into(),
                "-p".into(),
                proto.into(),
                "--dport".into(),
                "53".into(),
                "-j".into(),
                "shellcrashv6_dns".into(),
            ]);
        }
        for proto in ["tcp", "udp"] {
            del(vec![
                "-D".into(),
                "INPUT".into(),
                "-p".into(),
                proto.into(),
                "--dport".into(),
                "53".into(),
                "-j".into(),
                "REJECT".into(),
            ]);
        }
        for proto in ["tcp", "udp"] {
            let mut a = vec![
                "-t".into(),
                "mangle".into(),
                "-D".into(),
                "PREROUTING".into(),
                "-p".into(),
                proto.into(),
            ];
            a.extend(ports.clone());
            a.extend(["-j".into(), "shellcrashv6_mark".into()]);
            del(a);
        }
        for proto in ["tcp", "udp"] {
            del(vec![
                "-t".into(),
                "mangle".into(),
                "-D".into(),
                "PREROUTING".into(),
                "-p".into(),
                proto.into(),
                "-d".into(),
                "fc00::/16".into(),
                "-j".into(),
                "shellcrashv6_mark".into(),
            ]);
        }
        for proto in ["tcp", "udp"] {
            del(vec![
                "-t".into(),
                "mangle".into(),
                "-D".into(),
                "PREROUTING".into(),
                "-m".into(),
                "mark".into(),
                "--mark".into(),
                ctx.fwmark().to_string(),
                "-p".into(),
                proto.into(),
                "-j".into(),
                "TPROXY".into(),
                "--on-port".into(),
                ctx.tproxy_port().to_string(),
            ]);
        }
        let mut a = vec![
            "-D".into(),
            "INPUT".into(),
            "-p".into(),
            "udp".into(),
            "--dport".into(),
            "443".into(),
        ];
        a.extend(set_cn6.clone());
        a.extend(["-j".into(), "REJECT".into()]);
        del(a);
        del(vec![
            "-D".into(),
            "INPUT".into(),
            "-i".into(),
            "lo".into(),
            "-j".into(),
            "ACCEPT".into(),
        ]);
        for ip in &host.ipv6 {
            del(vec![
                "-D".into(),
                "INPUT".into(),
                "-s".into(),
                ip.clone(),
                "-j".into(),
                "ACCEPT".into(),
            ]);
        }
        for proto in ["tcp", "udp"] {
            del(vec![
                "-D".into(),
                "INPUT".into(),
                "-p".into(),
                proto.into(),
                "-m".into(),
                "multiport".into(),
                "--dports".into(),
                ctx.mix_port().to_string(),
                "-j".into(),
                "REJECT".into(),
            ]);
        }
        for table in ["nat", "mangle"] {
            let chain = if table == "nat" {
                "shellcrashv6_dns"
            } else {
                "shellcrashv6_mark"
            };
            del(vec!["-t".into(), table.into(), "-F".into(), chain.into()]);
            del(vec!["-t".into(), table.into(), "-X".into(), chain.into()]);
        }
    }

    plan.push(Cmd::new("ipset", &["destroy", "cn_ip"]));
    plan.push(Cmd::new("ipset", &["destroy", "cn_ip6"]));
    plan.push(Cmd::new(
        "ip",
        &[
            "rule",
            "del",
            "fwmark",
            &ctx.fwmark().to_string(),
            "table",
            &ctx.table().to_string(),
        ],
    ));
    plan.push(Cmd::new(
        "ip",
        &["route", "flush", "table", &ctx.table().to_string()],
    ));
    plan.push(Cmd::new(
        "ip",
        &[
            "-6",
            "rule",
            "del",
            "fwmark",
            &ctx.fwmark().to_string(),
            "table",
            &(ctx.table() + 1).to_string(),
        ],
    ));
    plan.push(Cmd::new(
        "ip",
        &[
            "-6",
            "route",
            "flush",
            "table",
            &(ctx.table() + 1).to_string(),
        ],
    ));

    if util::file_size(Path::new("/etc/init.d/firewall.bak")) > 0 {
        plan.push(Cmd::new(
            "mv",
            &["-f", "/etc/init.d/firewall.bak", "/etc/init.d/firewall"],
        ));
    }
    plan
}

/// 执行计划（命令失败忽略且静默，保持与 shell `2>/dev/null` 语义一致）。
pub fn apply(plan: &Plan) {
    for cmd in &plan.commands {
        util::status_quiet(cmd);
    }
}

/// 测试/调试用：跳过真实防火墙操作（不修改 iptables / 路由）。
pub fn skip_firewall() -> bool {
    matches!(
        std::env::var("SHELLCRASH_SKIP_FIREWALL").as_deref(),
        Ok("1") | Ok("on") | Ok("ON") | Ok("true")
    )
}

/// 启动防火墙。
pub fn start(ctx: &Ctx) {
    if skip_firewall() {
        return;
    }
    let host = getlanip(ctx);
    let mut probe = RealProbe;
    let plan = plan_start(ctx, &host, &mut probe);
    for (msg, color) in &plan.warnings {
        logx::log(ctx, msg, *color);
    }
    apply(&plan);
}

/// 停止防火墙。
pub fn stop(ctx: &Ctx) {
    if skip_firewall() {
        return;
    }
    let host = getlanip(ctx);
    let mut probe = RealProbe;
    let plan = plan_stop(ctx, &host, &mut probe);
    apply(&plan);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conf::Conf;
    use std::path::PathBuf;

    struct FakeProbe {
        iptables: bool,
        ip6tables: bool,
        tproxy4: bool,
        tproxy6: bool,
        redirect6: bool,
        uci: bool,
    }

    impl FakeProbe {
        fn all_ok() -> Self {
            FakeProbe {
                iptables: true,
                ip6tables: true,
                tproxy4: true,
                tproxy6: true,
                redirect6: true,
                uci: false,
            }
        }
    }

    impl Probe for FakeProbe {
        fn has_cmd(&mut self, name: &str) -> bool {
            match name {
                "iptables" => self.iptables,
                "ip6tables" => self.ip6tables,
                "ipset" => true,
                _ => false,
            }
        }
        fn iptables_has_w(&mut self) -> bool {
            true
        }
        fn ip6tables_has_w(&mut self) -> bool {
            true
        }
        fn supports_tproxy(&mut self, family: Family) -> bool {
            match family {
                Family::V4 => self.tproxy4,
                Family::V6 => self.tproxy6,
            }
        }
        fn supports_redirect(&mut self, family: Family) -> bool {
            match family {
                Family::V4 => true,
                Family::V6 => self.redirect6,
            }
        }
        fn uci_dns_redirect(&mut self) -> bool {
            self.uci
        }
    }

    fn ctx() -> Ctx {
        let cfg = Conf::parse(
            "redir_mod=Tproxy模式\nfirewall_mod=iptables\ndns_mod=mix\ncn_ip_route=ON\n\
             mix_port=7890\nredir_port=7892\ntproxy_port=7893\ndns_port=1053\n\
             common_ports=ON\nmultiport=22,80,443,8080,8443\nmacfilter_type=黑名单\n",
        );
        Ctx {
            crashdir: PathBuf::from("/tmp/sc-test"),
            cfg,
            env: Conf::parse("TMPDIR=/tmp/sc-test/tmp\nBINDIR=/tmp/sc-test\n"),
            assets: Conf::new(),
            tmpdir: PathBuf::from("/tmp/sc-test/tmp"),
            bindir: PathBuf::from("/tmp/sc-test"),
        }
    }

    fn host() -> HostIps {
        HostIps {
            ipv4: vec!["192.168.1.0/24".into()],
            ipv6: vec!["fe80::/10".into(), "fd00::/8".into()],
            reserve_ipv4: vec!["10.0.0.0/8".into()],
            reserve_ipv6: vec!["::1/128".into()],
        }
    }

    #[test]
    fn start_plan_contains_core_rules() {
        let ctx = ctx();
        // CN-IP 文件存在时才会生成 ipset 绕过规则
        let _ = std::fs::create_dir_all("/tmp/sc-test");
        let _ = std::fs::write("/tmp/sc-test/cn_ip.txt", "1.1.8.0/24\n");
        let _ = std::fs::write("/tmp/sc-test/cn_ipv6.txt", "2001:250::/30\n");
        let mut probe = FakeProbe::all_ok();
        let plan = plan_start(&ctx, &host(), &mut probe);
        let joined: Vec<String> = plan.commands.iter().map(|c| c.to_string()).collect();
        let all = joined.join("\n");

        assert!(all.contains("iptables -w -t mangle -N shellcrash_mark"));
        assert!(all.contains("-m mark --mark 7894 -j RETURN"));
        assert!(all.contains("-m multiport --dports 22,80,443,8080,8443 -j shellcrash_mark"));
        assert!(all.contains("TPROXY --on-port 7893 --tproxy-mark 7892"));
        assert!(all.contains("-t nat -N shellcrash_dns"));
        assert!(all.contains("REDIRECT --to-ports 1053"));
        assert!(all.contains("ip route add local default dev lo table 100"));
        assert!(all.contains("ip rule add fwmark 7892 table 100"));
        assert!(all.contains("-d 28.0.0.0/8 -j shellcrash_mark"));
        assert!(all.contains("-m set --match-set cn_ip dst -j RETURN"));
        assert!(
            !all.contains("ip6tables -w -t mangle -N"),
            "ipv6_redir 默认关闭"
        );
        let _ = std::fs::remove_file("/tmp/sc-test/cn_ip.txt");
        let _ = std::fs::remove_file("/tmp/sc-test/cn_ipv6.txt");
    }

    #[test]
    fn ipv6_rules_when_enabled() {
        let mut ctx = ctx();
        ctx.cfg.set("ipv6_redir", "ON");
        let mut probe = FakeProbe::all_ok();
        let plan = plan_start(&ctx, &host(), &mut probe);
        let all: Vec<String> = plan.commands.iter().map(|c| c.to_string()).collect();
        let all = all.join("\n");
        assert!(all.contains("ip6tables -w -t mangle -N shellcrashv6_mark"));
        assert!(all.contains("ip -6 route add local default dev lo table 101"));
        assert!(all.contains("ip6tables -w -t nat -N shellcrashv6_dns"));
    }

    #[test]
    fn whitelist_mode_uses_mac_jump() {
        let mut ctx = ctx();
        ctx.cfg.set("macfilter_type", "白名单");
        let tmp = std::env::temp_dir().join("sc-firewall-test");
        let _ = std::fs::create_dir_all(tmp.join("configs"));
        let _ = std::fs::write(tmp.join("configs/mac"), "aa:bb:cc:dd:ee:ff\n");
        ctx.crashdir = tmp.clone();
        ctx.bindir = tmp.clone();
        let mut probe = FakeProbe::all_ok();
        let plan = plan_start(&ctx, &host(), &mut probe);
        let all: Vec<String> = plan.commands.iter().map(|c| c.to_string()).collect();
        let all = all.join("\n");
        assert!(all.contains("--mac-source aa:bb:cc:dd:ee:ff -j TPROXY"));
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn stop_plan_deletes_and_cleans() {
        let ctx = ctx();
        let mut probe = FakeProbe::all_ok();
        let plan = plan_stop(&ctx, &host(), &mut probe);
        let all: Vec<String> = plan.commands.iter().map(|c| c.to_string()).collect();
        let all = all.join("\n");
        assert!(all.contains("-t mangle -D PREROUTING -p tcp -m multiport --dports 22,80,443,8080,8443 -j shellcrash_mark"));
        assert!(all.contains("-t nat -X shellcrash_dns"));
        assert!(all.contains("ipset destroy cn_ip"));
        assert!(all.contains("ip rule del fwmark 7892 table 100"));
    }

    #[test]
    fn missing_tproxy_produces_warning() {
        let ctx = ctx();
        let mut probe = FakeProbe::all_ok();
        probe.tproxy4 = false;
        let plan = plan_start(&ctx, &host(), &mut probe);
        assert!(plan
            .warnings
            .iter()
            .any(|(m, _)| m.contains("kmod_ipt_tproxy")));
        let all: Vec<String> = plan.commands.iter().map(|c| c.to_string()).collect();
        assert!(!all.join("\n").contains("-N shellcrash_mark"));
    }

    /// 生成 "prog|arg1|arg2" 形式的可比较文本（与 shell 参考日志一致）。
    fn plan_lines(plan: &Plan) -> String {
        let mut out = String::new();
        for cmd in &plan.commands {
            out.push_str(&cmd.prog);
            for arg in &cmd.args {
                out.push('|');
                out.push_str(arg);
            }
            out.push('\n');
        }
        out
    }

    const BASE_CFG: &str = "\
firewall_mod=iptables
redir_mod=Tproxy模式
firewall_area=1
crashcore=singbox
dns_mod=mix
update_url=https://raw.githubusercontent.com/zhemed/ShellCrash-Rs/main
mix_port=7890
redir_port=7892
tproxy_port=7893
dns_port=1053
fwmark=7892
table=100
dns_nameserver='223.5.5.5'
dns_fallback='1.1.1.1'
dns_resolver='223.5.5.5'
multiport='22,80,443,8080,8443'
quic_rj=ON
cn_ip_route=ON
";

    /// 构造与 shell 参考环境一致的 Ctx（含 mac/ip_filter/cn 文件）。
    fn golden_ctx(tag: &str, extra: &str) -> Ctx {
        let dir = std::env::temp_dir().join(format!("sc-fw-golden-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::create_dir_all(dir.join("configs"));
        let _ = std::fs::write(dir.join("configs/mac"), "aa:bb:cc:dd:ee:ff\n");
        let _ = std::fs::write(dir.join("configs/ip_filter"), "192.168.1.100\n");
        let _ = std::fs::write(dir.join("cn_ip.txt"), "192.168.1.0/24\n");
        let _ = std::fs::write(dir.join("cn_ipv6.txt"), "2001:250::/30\n");
        let mut cfg = Conf::parse(BASE_CFG);
        for line in extra.lines() {
            if let Some((k, v)) = line.split_once('=') {
                cfg.set(k, v);
            }
        }
        Ctx {
            crashdir: dir.clone(),
            cfg,
            env: Conf::parse(""),
            assets: Conf::new(),
            tmpdir: dir.join("tmp"),
            bindir: dir,
        }
    }

    /// 与 shell 参考脚本 fixtures（tests/fixtures/firewall/）逐条比对。
    fn assert_plan_matches(ctx: &Ctx, probe: &mut dyn Probe, stop: bool, expected: &str) {
        let host = golden_host(ctx.ipv6_redir());
        let plan = if stop {
            plan_stop(ctx, &host, probe)
        } else {
            plan_start(ctx, &host, probe)
        };
        assert_eq!(
            plan_lines(&plan),
            expected,
            "防火墙命令计划与 shell 版参考不一致"
        );
    }

    fn golden_host(with_gateway: bool) -> HostIps {
        let mut ipv6 = vec!["fe80::/10".to_string(), "fd00::/8".to_string()];
        if with_gateway {
            ipv6.push("fe80::1".to_string());
        }
        HostIps {
            ipv4: vec!["192.168.1.0/24".to_string()],
            ipv6,
            reserve_ipv4: "0.0.0.0/8 10.0.0.0/8 127.0.0.0/8 100.64.0.0/10 169.254.0.0/16 172.16.0.0/12 192.168.0.0/16 224.0.0.0/4 240.0.0.0/4"
                .split_whitespace()
                .map(|s| s.to_string())
                .collect(),
            reserve_ipv6: "::/128 ::1/128 ::ffff:0:0/96 64:ff9b::/96 100::/64 2001::/32 2001:20::/28 2001:db8::/32 2002::/16 fe80::/10 ff00::/8"
                .split_whitespace()
                .map(|s| s.to_string())
                .collect(),
        }
    }

    #[test]
    fn p1_plan_matches_shell_reference() {
        let ctx = golden_ctx(
            "p1",
            "ipv6_redir=OFF\nipv6_support=OFF\nmacfilter_type=黑名单\ncommon_ports=ON\n",
        );
        let mut probe = FakeProbe::all_ok();
        probe.uci = true;
        assert_plan_matches(
            &ctx,
            &mut probe,
            false,
            include_str!("../tests/fixtures/firewall/p1-start.txt"),
        );
        assert_plan_matches(
            &ctx,
            &mut probe,
            true,
            include_str!("../tests/fixtures/firewall/p1-stop.txt"),
        );
        let _ = std::fs::remove_dir_all(&ctx.crashdir);
    }

    #[test]
    fn p2_plan_matches_shell_reference() {
        let ctx = golden_ctx(
            "p2",
            "ipv6_redir=ON\nipv6_support=ON\nipv6_dns=ON\nmacfilter_type=白名单\ncommon_ports=OFF\n",
        );
        let mut probe = FakeProbe::all_ok();
        probe.uci = true;
        assert_plan_matches(
            &ctx,
            &mut probe,
            false,
            include_str!("../tests/fixtures/firewall/p2-start.txt"),
        );
        assert_plan_matches(
            &ctx,
            &mut probe,
            true,
            include_str!("../tests/fixtures/firewall/p2-stop.txt"),
        );
        let _ = std::fs::remove_dir_all(&ctx.crashdir);
    }

    #[test]
    fn p3_plan_without_ipv6_tproxy_matches_shell_reference() {
        let ctx = golden_ctx(
            "p3",
            "ipv6_redir=ON\nipv6_support=ON\nipv6_dns=ON\nmacfilter_type=白名单\ncommon_ports=OFF\n",
        );
        let mut probe = FakeProbe::all_ok();
        probe.uci = true;
        probe.tproxy6 = false;
        probe.redirect6 = false;
        assert_plan_matches(
            &ctx,
            &mut probe,
            false,
            include_str!("../tests/fixtures/firewall/p3-start.txt"),
        );
        let _ = std::fs::remove_dir_all(&ctx.crashdir);
    }

    #[test]
    fn parse_lan_ipv4_filters_virtual() {
        let text = "192.168.1.0/24 dev br0 proto kernel scope link src 192.168.1.1\n\
                    10.0.0.0/24 dev docker0 proto kernel scope link src 10.0.0.1\n\
                    192.168.2.0/24 dev eth0 proto kernel scope link src 192.168.2.1\n";
        assert_eq!(
            parse_lan_ipv4(text),
            vec!["192.168.1.0/24".to_string(), "192.168.2.0/24".to_string()]
        );
    }
}
