//! sing-box 配置装配：把用户配置拆成启动目录下的多个 JSON 片段。
//!
//! 对应 scripts/starts/singbox_modify.sh 的 modify_json：
//! `CrashCore format` 解析用户配置 → 提取 outbounds/route → 生成 DNS/路由/入站等片段
//! → 叠加用户自定义 jsons → `CrashCore check` 校验 → 清理临时文件。

use std::path::Path;

use serde_json::{json, Map, Value};

use crate::core;
use crate::ctx::Ctx;
use crate::geo;
use crate::logx;
use crate::singbox::dns;
use crate::util;

/// 生成后的配置片段（文件名, JSON）。
pub type Fragments = Vec<(String, Value)>;

/// 装配并校验配置文件；成功返回 true。
pub fn modify_json(ctx: &mut Ctx) -> bool {
    let Some(formatted) = core::format_config(ctx) else {
        logx::log(
            ctx,
            "配置文件无法被当前内核解析（可能为旧版格式），请重新导入 sing-box 1.13 配置文件！",
            Some(31),
        );
        return false;
    };

    let jsons_dir = ctx.tmp_jsons_dir();
    let _ = util::mkdir_p(&jsons_dir);

    let outbounds = formatted
        .get("outbounds")
        .cloned()
        .unwrap_or_else(|| Value::Array(Vec::new()));
    let route = formatted
        .get("route")
        .cloned()
        .unwrap_or_else(|| Value::Object(Map::new()));

    let fragments = build_fragments(ctx, &outbounds, &route);
    for (name, value) in &fragments {
        write_json(&jsons_dir.join(name), value);
    }

    apply_custom_overrides(ctx, &jsons_dir);

    if let Err(err) = core::check_config_dir(ctx) {
        println!("{}", err.trim());
        let error_file = extract_error_file(&err);
        if let Some(name) = error_file {
            let path = ctx.jsons_dir().join(&name);
            logx::log(
                ctx,
                &format!("自定义配置文件校验失败，请检查【{}】文件！", path.display()),
                Some(31),
            );
            logx::log(ctx, "尝试使用基础配置文件启动~", Some(33));
        }
        // 清理自定义配置文件并还原基础配置
        remove_custom_links(&jsons_dir);
        restore_base_files(ctx, &jsons_dir);
    }

    // 清理缓存文件
    for f in util::list_dir(&ctx.tmpdir) {
        if f.extension().and_then(|s| s.to_str()) == Some("json") {
            util::remove_file(&f);
        }
    }
    util::remove_dir_all(&ctx.tmpdir.join("jsons_base"));
    true
}

/// 由用户配置的 outbounds/route 生成所有配置片段。
pub fn build_fragments(ctx: &Ctx, outbounds: &Value, route: &Value) -> Fragments {
    let mut frags: Fragments = Vec::new();

    frags.push((
        "log.json".to_string(),
        json!({"log": {"level": "info", "timestamp": true}}),
    ));

    if ctx.hosts_opt() {
        frags.push(("add_hosts.json".to_string(), build_hosts(ctx)));
    }

    frags.push(("dns.json".to_string(), build_dns(ctx, outbounds)));

    if !user_jsons_has_tag(ctx, "cn") {
        frags.push(("add_rule_set.json".to_string(), build_rule_set(ctx)));
    }

    frags.push(("add_route.json".to_string(), build_add_route(ctx)));

    frags.push((
        "certificate.json".to_string(),
        json!({"certificate": {"store": "mozilla"}}),
    ));

    frags.push(("inbounds.json".to_string(), build_inbounds(ctx)));

    // 用户 outbounds：跳过证书验证
    let mut ob = json!({ "outbounds": outbounds.clone() });
    set_insecure(&mut ob, ctx.skip_cert());
    frags.push(("outbounds.json".to_string(), ob));

    // 用户 route：清理 process_name / auto_detect_interface / DNS 泄露
    let mut rt = json!({ "route": route.clone() });
    if let Some(route_obj) = rt.get_mut("route") {
        remove_key_recursive(route_obj, "process_name");
        if let Some(obj) = route_obj.as_object_mut() {
            if obj.get("auto_detect_interface").and_then(Value::as_bool) == Some(true) {
                obj.insert("auto_detect_interface".to_string(), Value::Bool(false));
            }
        }
        if !ctx.dns_protect() {
            replace_member_value(route_obj, "server", "dns_proxy", "dns_direct");
        }
    }
    frags.push(("route.json".to_string(), rt));

    if let Some(extra) = build_add_outbounds(outbounds) {
        frags.push(("add_outbounds.json".to_string(), extra));
    }

    frags
}

fn write_json(path: &Path, value: &Value) {
    let text = serde_json::to_string_pretty(value).unwrap_or_default();
    let _ = util::write(path, &format!("{text}\n"));
}

fn build_hosts(_ctx: &Ctx) -> Value {
    let mut paths: Vec<Value> = Vec::new();
    if util::file_size(Path::new("/data/etc/custom_hosts")) > 0 {
        paths.push(Value::String("/data/etc/custom_hosts".to_string()));
    }
    let home = std::env::var("HOME").unwrap_or_else(|_| "/root".to_string());
    paths.push(Value::String(format!("{home}/.hosts")));
    paths.push(Value::String("/etc/hosts".to_string()));
    json!({
        "dns": {
            "servers": [{
                "type": "hosts",
                "tag": "hosts",
                "path": paths,
                "predefined": {
                    "localhost": ["127.0.0.1", "::1"],
                    "time.android.com": "203.107.6.88",
                    "time.facebook.com": "203.107.6.88"
                }
            }],
            "rules": [{"ip_accept_any": true, "server": "hosts"}]
        }
    })
}

fn build_dns(ctx: &Ctx, outbounds: &Value) -> Value {
    // CrashCore-Rs 为 IPv4-only：DNS 策略固定 ipv4_only
    let strategy = if ctx.rust_kernel() || !ctx.ipv6_dns() {
        "ipv4_only"
    } else {
        "prefer_ipv4"
    };
    let auto_detour = pick_auto_detour(outbounds);
    let fake = load_fake_ip_filters(ctx);

    let mut servers: Vec<Value> = Vec::new();
    let proxy = dns::parse_singbox_dns(&ctx.dns_fallback());
    let direct = dns::parse_singbox_dns(&ctx.dns_nameserver());
    let resolver = dns::parse_singbox_dns(&ctx.dns_resolver());

    let mut proxy_obj = json!({
        "tag": "dns_proxy",
        "type": proxy.kind,
        "server": proxy.server,
        "server_port": proxy.port,
        "routing_mark": ctx.routing_mark(),
    });
    // sing-box 不允许 DNS detour 指向空 direct 出口，没有可用代理组时不写 detour
    if let Some(tag) = &auto_detour {
        if tag != "DIRECT" {
            if let Some(obj) = proxy_obj.as_object_mut() {
                obj.insert("detour".to_string(), Value::String(tag.clone()));
            }
        }
    }
    if let Some(obj) = proxy_obj.as_object_mut() {
        obj.insert(
            "domain_resolver".to_string(),
            Value::String("dns_resolver".to_string()),
        );
    }
    servers.push(proxy_obj);

    servers.push(json!({
        "tag": "dns_direct",
        "type": direct.kind,
        "server": direct.server,
        "server_port": direct.port,
        "routing_mark": ctx.routing_mark(),
        "domain_resolver": "dns_resolver",
    }));

    let mut fakeip = json!({
        "tag": "dns_fakeip",
        "type": "fakeip",
        "inet4_range": "28.0.0.0/8",
    });
    if !ctx.rust_kernel() {
        if let Some(obj) = fakeip.as_object_mut() {
            obj.insert(
                "inet6_range".to_string(),
                Value::String("fc00::/16".to_string()),
            );
        }
    }
    servers.push(fakeip);

    servers.push(json!({
        "tag": "dns_resolver",
        "type": resolver.kind,
        "server": resolver.server,
        "server_port": resolver.port,
        "routing_mark": ctx.routing_mark(),
    }));

    let mut rules: Vec<Value> = Vec::new();
    rules.push(json!({
        "domain_suffix": ["services.googleapis.cn"],
        "server": "dns_fakeip",
        "strategy": strategy,
        "rewrite_ttl": 1,
    }));
    if !fake.domains.is_empty() {
        rules.push(json!({"domain": fake.domains, "server": "dns_direct"}));
    }
    if !fake.suffixes.is_empty() {
        rules.push(json!({"domain_suffix": fake.suffixes, "server": "dns_direct"}));
    }
    if !fake.regexes.is_empty() {
        rules.push(json!({"domain_regex": fake.regexes, "server": "dns_direct"}));
    }
    rules.push(json!({"rule_set": ["cn"], "server": "dns_direct"}));
    rules.push(json!({
        "query_type": ["A", "AAAA"],
        "server": "dns_fakeip",
        "strategy": strategy,
        "rewrite_ttl": 1,
    }));

    let mut dns_obj = json!({
        "servers": servers,
        "rules": rules,
        "final": "dns_proxy",
        "strategy": strategy,
        "independent_cache": true,
    });
    if let Some(obj) = dns_obj.as_object_mut() {
        // client_subnet 在配置里保存为 JSON 片段（历史行为），这里合并进 dns 对象
        if let Some(fragment) = client_subnet_fragment(ctx) {
            for (k, v) in fragment {
                obj.insert(k, v);
            }
        }
        obj.insert("reverse_mapping".to_string(), Value::Bool(true));
    }
    json!({"dns": dns_obj})
}

fn client_subnet_fragment(ctx: &Ctx) -> Option<Map<String, Value>> {
    let raw = ctx.get_str("client_subnet").trim();
    if raw.is_empty() {
        return None;
    }
    let trimmed = raw.trim_end_matches(',').trim();
    let text = if trimmed.starts_with('{') {
        trimmed.to_string()
    } else if trimmed.contains(':') {
        format!("{{{trimmed}}}")
    } else {
        format!("{{\"client_subnet\": \"{trimmed}\"}}")
    };
    serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|v| v.as_object().cloned())
}

/// 读取并分类 fake-ip 过滤列表（自定义文件 + 公共列表）。
fn load_fake_ip_filters(ctx: &Ctx) -> dns::FakeIpFilters {
    let mut text = String::new();
    for name in ["fake_ip_filter", "fake_ip_filter.list"] {
        if let Some(content) = util::read(&ctx.configs_dir().join(name)) {
            text.push_str(&content);
            if !content.ends_with('\n') {
                text.push('\n');
            }
        }
    }
    dns::classify_fake_ip_filters(&text)
}

/// 选择 DNS detour 出口：优先“自动”策略组，其次第一个 urltest，再其次第一个 selector。
pub fn pick_auto_detour(outbounds: &Value) -> Option<String> {
    let arr = outbounds.as_array()?;
    let of_type = |kind: &str| -> Vec<&Value> {
        arr.iter()
            .filter(|o| o.get("type").and_then(Value::as_str) == Some(kind))
            .collect()
    };
    let tag_of = |v: &Value| -> Option<String> {
        v.get("tag").and_then(Value::as_str).map(|s| s.to_string())
    };
    let urltest = of_type("urltest");
    if let Some(found) = urltest
        .iter()
        .filter_map(|v| tag_of(v))
        .find(|t| t.contains("自动"))
    {
        return Some(found);
    }
    if let Some(first) = urltest.first().and_then(|v| tag_of(v)) {
        return Some(first);
    }
    let selector = of_type("selector");
    if let Some(first) = selector.first().and_then(|v| tag_of(v)) {
        return Some(first);
    }
    None
}

fn build_rule_set(ctx: &Ctx) -> Value {
    if ctx.rust_kernel() {
        // CrashCore-Rs 只支持本地 .srs（资产在 $BINDIR/ruleset/cn.srs）
        return json!({
            "route": {
                "rule_set": [{
                    "tag": "cn",
                    "type": "local",
                    "format": "binary",
                    "path": ctx.ruleset_dir().join("cn.srs").display().to_string()
                }]
            }
        });
    }
    let url = format!(
        "{}/{}/bin/geodata/srs_geosite_cn.srs",
        ctx.repo_base_url(),
        ctx.core_assets_commit()
    );
    json!({
        "route": {
            "rule_set": [{
                "tag": "cn",
                "type": "remote",
                "format": "binary",
                "url": url,
                "download_detour": "DIRECT"
            }]
        }
    })
}

fn build_add_route(ctx: &Ctx) -> Value {
    let mut rules: Vec<Value> = vec![json!({"inbound": ["dns-in"], "action": "hijack-dns"})];
    if ctx.sniffer() {
        rules.push(json!({"action": "sniff", "timeout": "500ms"}));
    }
    json!({
        "route": {
            "default_domain_resolver": "dns_resolver",
            "default_mark": ctx.routing_mark(),
            "rules": rules
        }
    })
}

fn build_inbounds(ctx: &Ctx) -> Value {
    // CrashCore-Rs 只支持 IPv4，监听地址必须显式 0.0.0.0
    let listen = if ctx.rust_kernel() { "0.0.0.0" } else { "::" };
    let mut mixed = json!({"type": "mixed", "tag": "mixed-in", "listen": listen});
    let auth = ctx.authentication();
    if !auth.is_empty() {
        let (username, password) = match auth.split_once(':') {
            Some((u, p)) => (u.to_string(), p.to_string()),
            None => (auth.clone(), String::new()),
        };
        if let Some(obj) = mixed.as_object_mut() {
            obj.insert(
                "users".to_string(),
                json!([{"username": username, "password": password}]),
            );
        }
    }
    if let Some(obj) = mixed.as_object_mut() {
        obj.insert(
            "listen_port".to_string(),
            Value::Number(serde_json::Number::from(ctx.mix_port())),
        );
    }
    json!({
        "inbounds": [
            mixed,
            {
                "type": "direct",
                "tag": "dns-in",
                "listen": listen,
                "listen_port": ctx.dns_port(),
            },
            {
                "type": "tproxy",
                "tag": "tproxy-in",
                "listen": listen,
                "listen_port": ctx.tproxy_port(),
            }
        ]
    })
}

fn build_add_outbounds(outbounds: &Value) -> Option<Value> {
    let mut arr: Vec<Value> = Vec::new();
    if !has_tag(outbounds, "DIRECT") {
        arr.push(json!({"tag": "DIRECT", "type": "direct"}));
    }
    if !has_tag(outbounds, "REJECT") {
        arr.push(json!({"tag": "REJECT", "type": "block"}));
    }
    if arr.is_empty() {
        None
    } else {
        Some(json!({"outbounds": arr}))
    }
}

/// 递归判断 JSON 中是否存在某个 `tag` 值。
pub fn has_tag(value: &Value, tag: &str) -> bool {
    match value {
        Value::Object(map) => {
            if map.get("tag").and_then(Value::as_str) == Some(tag) {
                return true;
            }
            map.values().any(|v| has_tag(v, tag))
        }
        Value::Array(arr) => arr.iter().any(|v| has_tag(v, tag)),
        _ => false,
    }
}

fn remove_key_recursive(value: &mut Value, key: &str) {
    match value {
        Value::Object(map) => {
            map.remove(key);
            for v in map.values_mut() {
                remove_key_recursive(v, key);
            }
        }
        Value::Array(arr) => {
            for v in arr.iter_mut() {
                remove_key_recursive(v, key);
            }
        }
        _ => {}
    }
}

fn replace_member_value(value: &mut Value, key: &str, from: &str, to: &str) {
    match value {
        Value::Object(map) => {
            if map.get(key).and_then(Value::as_str) == Some(from) {
                map.insert(key.to_string(), Value::String(to.to_string()));
            }
            for v in map.values_mut() {
                replace_member_value(v, key, from, to);
            }
        }
        Value::Array(arr) => {
            for v in arr.iter_mut() {
                replace_member_value(v, key, from, to);
            }
        }
        _ => {}
    }
}

fn set_insecure(value: &mut Value, enabled: bool) {
    match value {
        Value::Object(map) => {
            if map.get("insecure").map(|v| v.is_boolean()).unwrap_or(false) {
                map.insert("insecure".to_string(), Value::Bool(enabled));
            }
            for v in map.values_mut() {
                set_insecure(v, enabled);
            }
        }
        Value::Array(arr) => {
            for v in arr.iter_mut() {
                set_insecure(v, enabled);
            }
        }
        _ => {}
    }
}

/// 用户 jsons 目录中是否已经定义了某个 tag（原脚本用 grep 实现）。
pub fn user_jsons_has_tag(ctx: &Ctx, tag: &str) -> bool {
    let dir = ctx.jsons_dir();
    for path in util::list_dir(&dir) {
        if path.extension().and_then(|s| s.to_str()) != Some("json") {
            continue;
        }
        let Some(content) = util::read(&path) else {
            continue;
        };
        if let Ok(value) = serde_json::from_str::<Value>(&content) {
            if has_tag(&value, tag) {
                return true;
            }
        } else if text_has_tag(&content, tag) {
            return true;
        }
    }
    false
}

/// 宽松文本匹配：`"tag" *: *"<tag>"`。
pub fn text_has_tag(text: &str, tag: &str) -> bool {
    let needle = format!("\"{tag}\"");
    let mut search = text;
    while let Some(idx) = search.find("\"tag\"") {
        let after = &search[idx + 5..];
        let after = after.trim_start();
        if let Some(rest) = after.strip_prefix(':') {
            let rest = rest.trim_start();
            if rest.starts_with(&needle) {
                return true;
            }
        }
        search = &search[idx + 5..];
    }
    false
}

/// 应用用户自定义 jsons（覆盖类 + 增量类）。
fn apply_custom_overrides(ctx: &Ctx, jsons_dir: &Path) {
    let base_dir = ctx.tmpdir.join("jsons_base");
    let _ = util::mkdir_p(&base_dir);
    let user_dir = ctx.jsons_dir();

    // 覆盖脚本生成的文件
    for name in ["log", "dns", "ntp", "certificate", "experimental"] {
        let src = user_dir.join(format!("{name}.json"));
        if util::file_size(&src) == 0 {
            continue;
        }
        util::symlink(&src, &jsons_dir.join(format!("cust_{name}.json")));
        let generated = jsons_dir.join(format!("{name}.json"));
        if generated.exists() {
            let _ = util::rename(&generated, &base_dir.join(format!("{name}.json")));
        }
    }
    // 增量添加的文件
    for name in [
        "others",
        "endpoints",
        "inbounds",
        "outbounds",
        "route",
        "services",
    ] {
        let src = user_dir.join(format!("{name}.json"));
        if util::file_size(&src) == 0 {
            continue;
        }
        util::symlink(&src, &jsons_dir.join(format!("cust_{name}.json")));
    }
}

fn remove_custom_links(jsons_dir: &Path) {
    for entry in util::list_dir(jsons_dir) {
        let name = entry
            .file_name()
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_string();
        if name.starts_with("cust_") {
            util::remove_file(&entry);
        }
    }
}

fn restore_base_files(ctx: &Ctx, jsons_dir: &Path) {
    let base_dir = ctx.tmpdir.join("jsons_base");
    for entry in util::list_dir(&base_dir) {
        if let Some(name) = entry.file_name() {
            let _ = util::rename(&entry, &jsons_dir.join(name));
        }
    }
}

/// 从内核 check 报错里提取自定义文件名（对应 grep -Eo 'cust.*\.json' + sed）。
pub fn extract_error_file(error: &str) -> Option<String> {
    let start = error.find("cust")?;
    let rest = &error[start..];
    let end = rest.rfind(".json")?;
    let matched = &rest[..end + 5];
    Some(matched.trim_start_matches("cust_").to_string())
}

/// 下载配置文件时的校验与旧格式清理（对应 singbox_config_check.sh:check_config）。
pub fn check_config_text(ctx: &Ctx, path: &Path) -> bool {
    let Some(mut text) = util::read(path) else {
        return false;
    };
    if !text_contains_node(&text) {
        println!("-----------------------------------------------");
        logx::log(
            ctx,
            &format!(
                "获取到了配置文件【{}】，但似乎并不包含正确的节点信息！",
                path.display()
            ),
            Some(31),
        );
        println!("请确认链接为 sing-box 完整配置文件（JSON），或使用本地导入！");
        return false;
    }
    // 删除不兼容的旧版内容
    if text.lines().count() < 3 {
        text = fix_old_short_config(&text);
    }
    // 检查不支持的旧版内容
    if text.contains("\"sni\"") {
        logx::log(
            ctx,
            &format!(
                "获取到了不支持的旧版(<1.12)配置文件【{}】！",
                path.display()
            ),
            Some(31),
        );
        println!("请尝试使用支持1.12以上版本内核的方式生成配置文件！");
        return false;
    }
    // 检测并去除无效策略组（历史订阅转换产物）
    if !ctx.get_str("url_type").is_empty() {
        text = remove_invalid_urltest(text);
    }
    // 清理多余逗号
    let cleaned = cleanup_commas(&text);
    if util::write(path, &cleaned).is_err() {
        return false;
    }
    true
}

fn text_contains_node(text: &str) -> bool {
    const NODE_TYPES: &[&str] = &[
        "socks",
        "http",
        "shadowsocks",
        "shadowsocksr",
        "vmess",
        "trojan",
        "wireguard",
        "hysteria",
        "hysteria2",
        "vless",
        "shadowtls",
        "tuic",
        "ssh",
        "tor",
        "providers",
        "anytls",
    ];
    NODE_TYPES
        .iter()
        .any(|t| text.contains(&format!("\"{t}\"")))
}

fn fix_old_short_config(text: &str) -> String {
    let mut out = String::new();
    for line in text.lines() {
        if let Some(idx) = line.rfind("\"inbounds\":") {
            out.push_str(&format!("{{\"inbounds\":{}", &line[idx + 11..]));
        } else {
            out.push_str(line);
        }
        out.push('\n');
    }
    remove_simple_objects_containing(&out, "\"dns-out\"")
}

/// 删除 `{...}` 中不含嵌套花括号且包含指定字符串的简单对象。
fn remove_simple_objects_containing(text: &str, needle: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '{' {
            let mut j = i + 1;
            let mut ok = true;
            while j < chars.len() && chars[j] != '}' {
                if chars[j] == '{' {
                    ok = false;
                    break;
                }
                j += 1;
            }
            if ok && j < chars.len() {
                let inner: String = chars[i..=j].iter().collect();
                if inner.contains(needle) {
                    i = j + 1;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn remove_invalid_urltest(text: String) -> String {
    // 收集空策略组 tag：{"type":"urltest","tag":"X","outbounds":["DIRECT"]
    let mut tags: Vec<String> = Vec::new();
    let needle = "{\"type\":\"urltest\",\"tag\":\"";
    let mut search = text.as_str();
    while let Some(idx) = search.find(needle) {
        let rest = &search[idx + needle.len()..];
        if let Some(end) = rest.find('"') {
            let tag = &rest[..end];
            let after = &rest[end..];
            if after.starts_with("\",\"outbounds\":[\"DIRECT\"]") {
                tags.push(tag.to_string());
            }
        }
        search = &search[idx + needle.len()..];
    }
    let mut out = text;
    for tag in &tags {
        let obj = format!("{{\"type\":\"urltest\",\"tag\":\"{tag}\",\"outbounds\":[\"DIRECT\"]");
        out = out.replace(&obj, "");
        out = out.replace(&format!("\"{tag}\""), "");
    }
    out
}

/// 清理 JSON 文本里多余逗号（保持与原脚本一致）。
pub fn cleanup_commas(text: &str) -> String {
    let mut prev;
    let mut cur = text.to_string();
    loop {
        prev = cur.clone();
        // 连续逗号合并
        while cur.contains(",,") {
            cur = cur.replace(",,", ",");
        }
        while cur.contains(", ,") {
            cur = cur.replace(", ,", ", ");
        }
        cur = cur.replace("[,", "[");
        cur = cur.replace(",]", "]");
        if cur == prev {
            break;
        }
    }
    cur
}

/// 启动前检查：保证内核与 cn 规则集就绪。
pub fn singbox_check(ctx: &mut Ctx) -> bool {
    let core_ok = core::check_core(ctx);
    if !core_ok {
        // 与原脚本一致：继续尝试，由后续启动流程报错
    }
    // 按实际内核类型选择兼容配置分支（官方 Go 内核 / CrashCore-Rs）
    let core_bin = ctx.core_bin();
    if util::file_size(&core_bin) > 0 {
        let flavor = core::detect_kernel_flavor(&core_bin);
        if ctx.core_flavor() != flavor {
            ctx.set("core_flavor", flavor);
            ctx.save_cfg();
            logx::log(
                ctx,
                &format!(
                    "检测到内核类型：{}",
                    if flavor == "crashcore" {
                        "CrashCore-Rs（Rust，IPv4-only）"
                    } else {
                        "sing-box 官方 Go 内核"
                    }
                ),
                None,
            );
        }
    }
    if !user_jsons_has_tag(ctx, "cn") {
        geo::check_geo(ctx, "ruleset/cn.srs", "srs_geosite_cn.srs");
    }
    true
}

/// 下载用户配置文件（完整配置直链）。
pub fn get_core_config(ctx: &mut Ctx) -> bool {
    let ua = generate_user_agent(ctx);
    let mut https = ctx.get_str("Https").trim().to_string();
    if https.is_empty() {
        println!("-----------------------------------------------");
        logx::log(
            ctx,
            "检测到订阅链接，本项目已移除第三方订阅转换服务！",
            Some(31),
        );
        println!("请使用完整配置文件直链（配置文件管理-在线获取配置文件）或本地导入！");
        return false;
    }
    https = https.replace("\\&", "&");

    println!("-----------------------------------------------");
    logx::log(ctx, "正在连接服务器获取【singbox】配置文件…………", None);
    println!("链接地址为：\u{1b}[4;32m{https}\u{1b}[0m");
    println!("可以手动复制该链接到浏览器打开并查看数据是否正常！");

    let new_path = ctx.tmpdir.join("singbox_config.json");
    util::remove_file(&new_path);
    let opts = crate::net::FetchOpts {
        echo_on: true,
        redirect_off: false,
        skip_cert_off: false,
        user_agent: ua,
    };
    if !crate::net::fetch_external(ctx, &new_path, &https, &opts) {
        println!("-----------------------------------------------");
        logx::log(ctx, "配置文件获取失败！", Some(31));
        println!("\u{1b}[31m请检查链接格式以及网络连接状态！\u{1b}[0m");
        println!("\u{1b}[32m也可用浏览器下载以上链接后，手动上传到/tmp目录后执行crash命令本地导入！\u{1b}[0m");
        println!("-----------------------------------------------");
        return false;
    }
    // 注意：配置里的 Https 链接要保留，供“更新配置文件”使用（原脚本也只清空 shell 变量）
    if !check_config_text(ctx, &new_path) {
        return false;
    }

    // 内容不同则备份并替换
    let config = ctx.core_config();
    if util::file_size(&config) > 0 {
        let same = compare_files(&new_path, &config);
        if !same {
            let _ = util::copy_file(&config, &config.with_extension("json.bak"));
            let _ = util::rename(&new_path, &config);
        } else {
            let _ = util::rename(&new_path, &config);
        }
    } else {
        let _ = util::rename(&new_path, &config);
    }
    println!("\u{1b}[32m已成功获取配置文件！\u{1b}[0m");
    true
}

fn generate_user_agent(ctx: &Ctx) -> Option<String> {
    let ua = ctx.get_str("user_agent").trim().to_string();
    if ua.is_empty() || ua == "auto" {
        return Some(format!("sing-box/singbox/{}", ctx.core_v()));
    }
    if ua == "none" {
        return None;
    }
    Some(ua)
}

fn compare_files(a: &Path, b: &Path) -> bool {
    match (util::read(a), util::read(b)) {
        (Some(x), Some(y)) => x == y,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::conf::Conf;
    use std::path::PathBuf;

    fn ctx() -> Ctx {
        Ctx {
            crashdir: PathBuf::from("/tmp/sc-modify-test"),
            cfg: Conf::parse(
                "crashcore=singbox\ndns_mod=mix\ncn_ip_route=ON\nsniffer=ON\nskip_cert=ON\n\
                 mix_port=7890\ntproxy_port=7893\ndns_port=1053\nredir_port=7892\n\
                 update_url=https://raw.githubusercontent.com/zhemed/ShellCrash-Rs/main\n",
            ),
            env: Conf::parse("TMPDIR=/tmp/sc-modify-test/tmp\nBINDIR=/tmp/sc-modify-test\n"),
            assets: Conf::parse("core_assets_commit=abc\n"),
            tmpdir: PathBuf::from("/tmp/sc-modify-test/tmp"),
            bindir: PathBuf::from("/tmp/sc-modify-test"),
        }
    }

    fn sample_outbounds() -> Value {
        json!([
            {"type": "selector", "tag": "🚀 节点选择", "outbounds": ["node1"]},
            {"type": "hysteria2", "tag": "node1", "server": "example.com", "server_port": 443}
        ])
    }

    #[test]
    fn pick_detour_prefers_auto_urltest() {
        let ob = json!([
            {"type": "selector", "tag": "手动选择", "outbounds": ["自动选择"]},
            {"type": "urltest", "tag": "自动选择", "outbounds": ["node1"]},
            {"type": "urltest", "tag": "备用", "outbounds": ["node2"]}
        ]);
        assert_eq!(pick_auto_detour(&ob).as_deref(), Some("自动选择"));
        let ob2 = json!([
            {"type": "selector", "tag": "手动选择", "outbounds": ["node1"]},
            {"type": "direct", "tag": "DIRECT"}
        ]);
        assert_eq!(pick_auto_detour(&ob2).as_deref(), Some("手动选择"));
        let ob3 = json!([{"type": "direct", "tag": "DIRECT"}]);
        assert_eq!(pick_auto_detour(&ob3), None);
    }

    #[test]
    fn fragments_contain_expected_fields() {
        let ctx = ctx();
        let route = json!({"final": "🚀 节点选择"});
        let frags = build_fragments(&ctx, &sample_outbounds(), &route);
        let names: Vec<&str> = frags.iter().map(|(n, _)| n.as_str()).collect();
        assert!(names.contains(&"dns.json"));
        assert!(names.contains(&"outbounds.json"));
        assert!(names.contains(&"route.json"));
        assert!(names.contains(&"inbounds.json"));
        assert!(names.contains(&"add_outbounds.json"));

        let dns_frag = frags
            .iter()
            .find(|(n, _)| n == "dns.json")
            .map(|(_, v)| v)
            .unwrap();
        assert_eq!(dns_frag["dns"]["final"], "dns_proxy");
        assert_eq!(
            dns_frag["dns"]["servers"][0]["tag"],
            serde_json::Value::String("dns_proxy".to_string())
        );
        assert_eq!(dns_frag["dns"]["servers"][0]["detour"], "🚀 节点选择");
        assert_eq!(dns_frag["dns"]["servers"][1]["server"], "223.5.5.5");
        assert_eq!(
            dns_frag["dns"]["rules"][0]["domain_suffix"][0],
            "services.googleapis.cn"
        );

        let inb = frags
            .iter()
            .find(|(n, _)| n == "inbounds.json")
            .map(|(_, v)| v)
            .unwrap();
        assert_eq!(inb["inbounds"][0]["listen_port"], 7890);
        assert_eq!(inb["inbounds"][2]["type"], "tproxy");

        let ob = frags
            .iter()
            .find(|(n, _)| n == "outbounds.json")
            .map(|(_, v)| v)
            .unwrap();
        assert_eq!(ob["outbounds"][1]["tag"], "node1");
    }

    #[test]
    fn add_outbounds_only_when_missing() {
        let ob = sample_outbounds();
        let extra = build_add_outbounds(&ob).unwrap();
        assert_eq!(extra["outbounds"][0]["tag"], "DIRECT");
        assert_eq!(extra["outbounds"][1]["tag"], "REJECT");
        let with = json!([
            {"type": "direct", "tag": "DIRECT"},
            {"type": "block", "tag": "REJECT"}
        ]);
        assert!(build_add_outbounds(&with).is_none());
    }

    #[test]
    fn route_cleanup_removes_process_name() {
        let mut v = json!({"route": {"rules": [
            {"process_name": ["curl"], "outbound": "DIRECT"},
            {"inbound": ["dns-in"], "action": "hijack-dns"}
        ], "auto_detect_interface": true}});
        if let Some(route) = v.get_mut("route") {
            remove_key_recursive(route, "process_name");
            if let Some(obj) = route.as_object_mut() {
                if obj.get("auto_detect_interface").and_then(Value::as_bool) == Some(true) {
                    obj.insert("auto_detect_interface".to_string(), Value::Bool(false));
                }
            }
        }
        assert_eq!(v["route"]["rules"][0].get("process_name"), None);
        assert_eq!(v["route"]["auto_detect_interface"], false);
    }

    #[test]
    fn tag_detection() {
        let v = json!({"route": {"rule_set": [{"tag": "cn"}]}});
        assert!(has_tag(&v, "cn"));
        assert!(!has_tag(&v, "geosite"));
        assert!(text_has_tag("\"tag\" : \"cn\"", "cn"));
        assert!(!text_has_tag("\"tag\": \"cns\"", "cn"));
    }

    #[test]
    fn error_file_extraction() {
        let err = "error: decode config at /tmp/x/jsons/cust_dns.json: unknown field";
        assert_eq!(extract_error_file(err).as_deref(), Some("dns.json"));
        assert_eq!(extract_error_file("no custom file"), None);
    }

    #[test]
    fn comma_cleanup() {
        assert_eq!(
            cleanup_commas("{\"a\":1,,,\"b\":[,1,]}"),
            "{\"a\":1,\"b\":[1]}"
        );
    }

    #[test]
    fn insecure_flip() {
        let mut v =
            json!({"outbounds": [{"tls": {"insecure": false}}, {"tls": {"insecure": true}}]});
        set_insecure(&mut v, true);
        assert_eq!(v["outbounds"][0]["tls"]["insecure"], true);
        set_insecure(&mut v, false);
        assert_eq!(v["outbounds"][1]["tls"]["insecure"], false);
    }

    #[test]
    fn client_subnet_fragment_merge() {
        let mut ctx = ctx();
        ctx.cfg
            .set("client_subnet", "\"client_subnet\": \"1.2.3.4\",");
        let frag = build_dns(&ctx, &sample_outbounds());
        assert_eq!(frag["dns"]["client_subnet"], "1.2.3.4");
    }

    #[test]
    fn short_old_config_fix() {
        let fixed = fix_old_short_config("x\"inbounds\":[{}]\n");
        assert!(fixed.starts_with("{\"inbounds\":"));
    }
}
