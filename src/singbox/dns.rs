//! DNS 相关解析：sing-box DNS 服务器字符串解析、fake-ip 过滤列表分类。
//!
//! 对应 scripts/starts/singbox_modify.sh 的 parse_singbox_dns 与 fake-ip 过滤逻辑。

/// 解析出的 sing-box DNS 服务器条目。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DnsServer {
    pub kind: String,
    pub server: String,
    pub port: u16,
}

/// 解析 `dns_nameserver` / `dns_fallback` / `dns_resolver` 里的第一个地址。
///
/// 支持：`223.5.5.5`、`223.5.5.5:5353`、`[2400:3200::1]:53`、
/// `https://doh.example.com`、`tls://dot.example.com`、`udp://1.2.3.4`。
pub fn parse_singbox_dns(value: &str) -> DnsServer {
    let first = first_dns(value);
    let (kind, rest) = match first.split_once("://") {
        Some((k, r)) => (k.to_string(), r.to_string()),
        None => ("udp".to_string(), first.clone()),
    };
    let (server, port_text) = if let Some(stripped) = rest.strip_prefix('[') {
        // IPv6 字面量 [addr]:port
        match stripped.find(']') {
            Some(end) => {
                let server = stripped[..end].to_string();
                let tail = &stripped[end + 1..];
                let port = tail.strip_prefix(':').unwrap_or("").to_string();
                (server, port)
            }
            None => (stripped.to_string(), String::new()),
        }
    } else {
        let server_end = rest.find([':', '/']).unwrap_or(rest.len());
        let server = rest[..server_end].to_string();
        let port = match rest.find(':') {
            Some(idx) => rest[idx + 1..].to_string(),
            None => String::new(),
        };
        // 端口部分若带路径（如 host:443/dns-query）只取数字前缀
        let port = port.split('/').next().unwrap_or("").trim().to_string();
        (server, port)
    };
    let port = match port_text.trim().parse::<u16>() {
        Ok(p) if p > 0 => p,
        _ => match kind.as_str() {
            "tcp" | "udp" => 53,
            "doh" | "https" => 443,
            "dot" | "tls" => 853,
            _ => 53,
        },
    };
    DnsServer { kind, server, port }
}

/// 取逗号列表里的第一项，再去掉空白。
pub fn first_dns(value: &str) -> String {
    value.split(',').next().unwrap_or("").trim().to_string()
}

/// fake-ip 过滤列表分类结果。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FakeIpFilters {
    /// 精确域名（交给 domain 规则）
    pub domains: Vec<String>,
    /// 域名后缀（交给 domain_suffix 规则）
    pub suffixes: Vec<String>,
    /// 正则（交给 domain_regex 规则）
    pub regexes: Vec<String>,
}

/// 按原脚本的 grep/sed 语义分类 fake-ip 过滤条目。
///
/// 输入是 `configs/fake_ip_filter` 与 `configs/fake_ip_filter.list` 的拼接文本。
pub fn classify_fake_ip_filters(text: &str) -> FakeIpFilters {
    let mut filters = FakeIpFilters::default();
    for raw in text.lines() {
        let line = raw.trim_end_matches('\r');
        if line.trim().is_empty() {
            continue;
        }
        let field = line.split_whitespace().next().unwrap_or("");
        if field.is_empty() {
            continue;
        }
        // domain：不含 #、*、+ 与 “Mijia”
        let contains_star = field.contains('*') || line.contains('*');
        let contains_plus = field.contains('+') || line.contains('+');
        if !line.contains('#') && !contains_star && !contains_plus && !line.contains("Mijia") {
            filters.domains.push(field.to_string());
            continue;
        }
        // regex：含“任意字符 + *”，例如 `time.*.com`
        if has_char_before_star(line) {
            filters.regexes.push(to_regex(field));
            continue;
        }
        // suffix：以 *. 或 +. 开头（或单独 *）
        if contains_star || contains_plus {
            let suffix = strip_leading_wildcard(field);
            if !suffix.is_empty() {
                filters.suffixes.push(suffix);
            }
        }
    }
    filters
}

/// 是否存在“某个字符后紧跟 *”（对应 grep -v '.\*' 的反向判断）。
fn has_char_before_star(line: &str) -> bool {
    line.chars().skip(1).any(|c| c == '*')
}

fn strip_leading_wildcard(field: &str) -> String {
    let mut s = field;
    if let Some(rest) = s.strip_prefix("*.") {
        s = rest;
    } else if let Some(rest) = s.strip_prefix("+.") {
        s = rest;
    }
    s.to_string()
}

/// 把过滤条目转成 sing-box 的 domain_regex 形式。
pub fn to_regex(field: &str) -> String {
    let escaped = field.replace('.', "\\.");
    let starred = match escaped.find('*') {
        Some(idx) => {
            let mut out = String::with_capacity(escaped.len() + 1);
            out.push_str(&escaped[..idx]);
            out.push_str(".*");
            out.push_str(&escaped[idx + 1..]);
            out
        }
        None => escaped,
    };
    if let Some(rest) = starred.strip_prefix('+') {
        format!(".+{rest}")
    } else {
        starred
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dns_plain_udp() {
        let d = parse_singbox_dns("223.5.5.5, 2400:3200::1");
        assert_eq!(d.kind, "udp");
        assert_eq!(d.server, "223.5.5.5");
        assert_eq!(d.port, 53);
    }

    #[test]
    fn dns_https() {
        let d = parse_singbox_dns("https://583320.alidns.com");
        assert_eq!(d.kind, "https");
        assert_eq!(d.server, "583320.alidns.com");
        assert_eq!(d.port, 443);
    }

    #[test]
    fn dns_ipv6() {
        let d = parse_singbox_dns("[2400:3200::1]:5353");
        assert_eq!(d.kind, "udp");
        assert_eq!(d.server, "2400:3200::1");
        assert_eq!(d.port, 5353);
    }

    #[test]
    fn dns_explicit_port() {
        let d = parse_singbox_dns("1.1.1.1:5353, 8.8.8.8");
        assert_eq!(d.server, "1.1.1.1");
        assert_eq!(d.port, 5353);
    }

    #[test]
    fn fake_filter_classification() {
        let text = "#LAN\n\
                    *\n\
                    *.lan\n\
                    +.pool.ntp.org\n\
                    time.*.com\n\
                    localhost.*.weixin.qq.com\n\
                    Mijia Cloud\n\
                    music.163.com\n\
                    skip.*.regex.com\n";
        let f = classify_fake_ip_filters(text);
        assert!(f.domains.contains(&"music.163.com".to_string()));
        assert!(!f.domains.iter().any(|d| d.contains("Mijia")));
        assert!(f.suffixes.contains(&"lan".to_string()));
        assert!(f.suffixes.contains(&"pool.ntp.org".to_string()));
        assert!(f.suffixes.contains(&"*".to_string()));
        assert!(f.regexes.contains(&"time\\..*\\.com".to_string()));
        assert!(f
            .regexes
            .contains(&"localhost\\..*\\.weixin\\.qq\\.com".to_string()));
        assert!(f.regexes.contains(&"skip\\..*\\.regex\\.com".to_string()));
    }

    #[test]
    fn regex_plus_prefix() {
        let f = classify_fake_ip_filters("+.stun.*.*\n");
        assert_eq!(f.regexes, vec![".+\\.stun\\..*\\.*".to_string()]);
    }
}
