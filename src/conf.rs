//! 配置文件读写：兼容 shell 赋值语法（`key=value`，支持单/双引号与变量展开）。
//!
//! ShellCrash 的配置文件历史上由 shell 脚本 `source`，因此这里必须按 shell 的规则解析：
//! - `key=value`，允许 `#` 注释行；
//! - 单引号内不做任何展开，双引号内做变量展开，裸值按到行尾解析（忽略注释）；
//! - `$VAR` / `${VAR}` 优先用同一文件内已解析的变量，其次用进程环境变量。

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

/// 顺序保留的 key=value 配置。
#[derive(Debug, Clone, Default)]
pub struct Conf {
    path: Option<PathBuf>,
    preamble: Vec<String>,
    keys: Vec<String>,
    map: BTreeMap<String, String>,
}

impl Conf {
    pub fn new() -> Self {
        Conf::default()
    }

    /// 解析配置文件文本（按 shell `source` 语义做变量展开）。
    pub fn parse(text: &str) -> Self {
        let mut conf = Conf::new();
        let mut lookup = BTreeMap::<String, String>::new();
        for raw_line in text.lines() {
            let line = raw_line.trim_end_matches('\r');
            let trimmed = line.trim_start();
            if trimmed.is_empty() || trimmed.starts_with('#') {
                conf.preamble.push(line.to_string());
                continue;
            }
            match split_assignment(trimmed) {
                Some((key, value)) => {
                    let resolved = resolve_value(value, &lookup);
                    lookup.insert(key.clone(), resolved.clone());
                    conf.insert(&key, resolved);
                }
                None => conf.preamble.push(line.to_string()),
            }
        }
        conf
    }

    /// 从文件读取；文件不存在或不可读时返回空配置。
    pub fn load(path: &Path) -> Self {
        match fs::read_to_string(path) {
            Ok(text) => {
                let mut conf = Conf::parse(&text);
                conf.path = Some(path.to_path_buf());
                conf
            }
            Err(_) => {
                let mut conf = Conf::new();
                conf.path = Some(path.to_path_buf());
                conf
            }
        }
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    pub fn set_path(&mut self, path: impl Into<PathBuf>) {
        self.path = Some(path.into());
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.map.get(key).map(|s| s.as_str())
    }

    /// 取字符串，缺失时返回空串（等价 shell 里未定义变量）。
    pub fn get_str(&self, key: &str) -> &str {
        self.get(key).unwrap_or("")
    }

    pub fn get_or<'a>(&'a self, key: &str, default: &'a str) -> &'a str {
        match self.get(key) {
            Some(v) if !v.is_empty() => v,
            _ => default,
        }
    }

    pub fn contains(&self, key: &str) -> bool {
        self.map.contains_key(key)
    }

    fn insert(&mut self, key: &str, value: String) {
        if self.map.insert(key.to_string(), value).is_none() {
            self.keys.push(key.to_string());
        }
    }

    /// 等价 shell 的 `setconfig`：覆盖同名键（值已按需 quote），保留其它行。
    pub fn set(&mut self, key: &str, value: &str) {
        self.insert(key, value.to_string());
    }

    /// 删除一个键。
    pub fn unset(&mut self, key: &str) {
        if self.map.remove(key).is_some() {
            self.keys.retain(|k| k != key);
        }
    }

    pub fn keys(&self) -> &[String] {
        &self.keys
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// 渲染为可被 shell `source` 的文本。
    pub fn render(&self) -> String {
        let mut out = String::new();
        for line in &self.preamble {
            if !line.trim().is_empty() || line.is_empty() {
                out.push_str(line);
                out.push('\n');
            }
        }
        for key in &self.keys {
            let value = self.map.get(key).cloned().unwrap_or_default();
            out.push_str(key);
            out.push('=');
            out.push_str(&quote_value(&value));
            out.push('\n');
        }
        out
    }

    pub fn save(&self) -> io::Result<()> {
        match &self.path {
            Some(path) => {
                if let Some(parent) = path.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                fs::write(path, self.render())
            }
            None => Ok(()),
        }
    }
}

/// 拆分 `key=value`，返回原始值的三种形态（裸值/单引号/双引号）。
fn split_assignment(line: &str) -> Option<(String, RawValue<'_>)> {
    let eq = line.find('=')?;
    let key = &line[..eq];
    if key.is_empty() || !is_valid_key(key) {
        return None;
    }
    let rest = &line[eq + 1..];
    let rest = rest.trim_start_matches([' ', '\t']);
    let value = if let Some(stripped) = rest.strip_prefix('\'') {
        match stripped.find('\'') {
            Some(end) => RawValue::Single(&stripped[..end]),
            None => RawValue::Single(stripped),
        }
    } else if let Some(stripped) = rest.strip_prefix('"') {
        let mut end = stripped.len();
        let bytes = stripped.as_bytes();
        let mut i = 0;
        while i < bytes.len() {
            match bytes[i] {
                b'\\' => i += 2,
                b'"' => {
                    end = i;
                    break;
                }
                _ => i += 1,
            }
        }
        RawValue::Double(&stripped[..end])
    } else {
        // 裸值：遇到“空白+#”视为注释
        let mut cut = rest.len();
        let bytes = rest.as_bytes();
        for i in 0..bytes.len() {
            if bytes[i] == b'#' && i > 0 && (bytes[i - 1] == b' ' || bytes[i - 1] == b'\t') {
                cut = i;
                break;
            }
        }
        RawValue::Plain(rest[..cut].trim_end())
    };
    Some((key.to_string(), value))
}

fn is_valid_key(key: &str) -> bool {
    let mut chars = key.chars();
    match chars.next() {
        Some(c) if c.is_ascii_alphabetic() || c == '_' => {}
        _ => return false,
    }
    chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
}

#[derive(Debug, Clone, Copy)]
enum RawValue<'a> {
    Plain(&'a str),
    Single(&'a str),
    Double(&'a str),
}

/// 按 shell 的引号语义解析值，并展开变量。
fn resolve_value(raw: RawValue<'_>, local: &BTreeMap<String, String>) -> String {
    match raw {
        RawValue::Single(s) => s.to_string(),
        RawValue::Plain(s) => expand_vars(s, local),
        RawValue::Double(s) => {
            // 先把 \$ 变成哨兵，展开变量后再还原为字面量 $
            let unescaped = unescape_double(s);
            expand_vars(&unescaped, local).replace('\u{0}', "$")
        }
    }
}

fn unescape_double(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('"') => out.push('"'),
                Some('\\') => out.push('\\'),
                Some('`') => out.push('`'),
                // 双引号内 \$ 表示字面量美元符：先转成哨兵，避免被展开
                Some('$') => out.push('\u{0}'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// shell 变量展开：支持 `$NAME`、`${NAME}`；未定义的变量展开为空串。
pub fn expand_vars(s: &str, local: &BTreeMap<String, String>) -> String {
    let mut out = String::with_capacity(s.len());
    let chars: Vec<char> = s.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if c == '\\' && i + 1 < chars.len() {
            out.push(chars[i + 1]);
            i += 2;
            continue;
        }
        if c != '$' {
            out.push(c);
            i += 1;
            continue;
        }
        // `$` 之后
        if i + 1 >= chars.len() {
            out.push('$');
            i += 1;
            continue;
        }
        let next = chars[i + 1];
        if next == '{' {
            if let Some(close) = chars[i + 2..].iter().position(|&c| c == '}') {
                let name: String = chars[i + 2..i + 2 + close].iter().collect();
                out.push_str(&lookup_var(&name, local));
                i = i + 3 + close;
                continue;
            }
            out.push('$');
            i += 1;
            continue;
        }
        if next.is_ascii_alphabetic() || next == '_' {
            let mut j = i + 1;
            while j < chars.len() && (chars[j].is_ascii_alphanumeric() || chars[j] == '_') {
                j += 1;
            }
            let name: String = chars[i + 1..j].iter().collect();
            out.push_str(&lookup_var(&name, local));
            i = j;
            continue;
        }
        // 其它（$1、$$、$( 等）保留原样
        out.push('$');
        i += 1;
    }
    out
}

fn lookup_var(name: &str, local: &BTreeMap<String, String>) -> String {
    if let Some(v) = local.get(name) {
        return v.clone();
    }
    std::env::var(name).unwrap_or_default()
}

/// 写成 shell 可 source 的形式（必要时加引号）。
pub fn quote_value(value: &str) -> String {
    if value.is_empty() {
        return String::new();
    }
    // shell 赋值里非 ASCII（中文等）是普通字节，无需引号；只对 shell 特殊字符加引号
    let safe = value.chars().all(|c| {
        !c.is_ascii_control()
            && c != ' '
            && c != '\t'
            && c != '\''
            && c != '"'
            && c != '$'
            && c != '`'
            && c != '\\'
            && c != '#'
            && c != ';'
            && c != '&'
            && c != '|'
            && c != '<'
            && c != '>'
            && c != '('
            && c != ')'
            && c != '*'
            && c != '?'
            && c != '['
            && c != ']'
            && c != '{'
            && c != '}'
            && c != '!'
            && c != '~'
    });
    if safe {
        return value.to_string();
    }
    if !value.contains('\'') {
        return format!("'{}'", value);
    }
    // 含单引号时用双引号并转义 shell 特殊字符
    let mut out = String::from("\"");
    for c in value.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '$' => out.push_str("\\$"),
            '`' => out.push_str("\\`"),
            other => out.push(other),
        }
    }
    out.push('"');
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_plain_and_quotes() {
        let text = "# 头部注释\n\
                    versionsh_l=1.9.4-ikuai\n\
                    dns_nameserver='https://583320.alidns.com'\n\
                    authentication='user:pass'\n\
                    empty=\n";
        let c = Conf::parse(text);
        assert_eq!(c.get_str("versionsh_l"), "1.9.4-ikuai");
        assert_eq!(c.get_str("dns_nameserver"), "https://583320.alidns.com");
        assert_eq!(c.get_str("authentication"), "user:pass");
        assert_eq!(c.get_str("empty"), "");
        assert!(c.get_str("missing").is_empty());
    }

    #[test]
    fn parse_expands_vars() {
        let text = "TMPDIR=/tmp/ShellCrash\n\
                    BINDIR=/usr/share/ShellCrash\n\
                    COMMAND=\"$TMPDIR/CrashCore run -D $BINDIR -C $TMPDIR/jsons\"\n\
                    LITERAL='$TMPDIR/keep'\n";
        let c = Conf::parse(text);
        assert_eq!(
            c.get_str("COMMAND"),
            "/tmp/ShellCrash/CrashCore run -D /usr/share/ShellCrash -C /tmp/ShellCrash/jsons"
        );
        assert_eq!(c.get_str("LITERAL"), "$TMPDIR/keep");
    }

    #[test]
    fn round_trip() {
        let mut c = Conf::parse("#header\nkey1=value\nempty=\n");
        c.set("cmd", "/tmp/a b -c \"quoted\"");
        c.set("has_single", "it's");
        c.set("chinese", "Tproxy模式");
        let rendered = c.render();
        let back = Conf::parse(&rendered);
        assert_eq!(back.get_str("cmd"), "/tmp/a b -c \"quoted\"");
        assert_eq!(back.get_str("has_single"), "it's");
        assert_eq!(back.get_str("chinese"), "Tproxy模式");
        assert_eq!(back.get_str("empty"), "");
    }

    #[test]
    fn set_replaces_existing() {
        let mut c = Conf::parse("a=1\nb=2\n");
        c.set("a", "3");
        assert_eq!(c.get_str("a"), "3");
        assert_eq!(c.keys().len(), 2);
        let back = Conf::parse(&c.render());
        assert_eq!(back.get_str("a"), "3");
    }

    #[test]
    fn double_quote_escape_dollar() {
        let c = Conf::parse("x=\"a\\$b\"\n");
        assert_eq!(c.get_str("x"), "a$b");
    }
}
