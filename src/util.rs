//! 通用工具：外部命令执行、文件操作、终端输入、时间/编码辅助。

use std::fs;
use std::io::{self, BufRead, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

/// 外部命令（程序 + 参数），便于先“生成计划”再统一执行。
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Cmd {
    pub prog: String,
    pub args: Vec<String>,
}

impl Cmd {
    pub fn new(prog: impl Into<String>, args: &[&str]) -> Self {
        Cmd {
            prog: prog.into(),
            args: args.iter().map(|s| s.to_string()).collect(),
        }
    }

    pub fn from_parts(prog: impl Into<String>, args: Vec<String>) -> Self {
        Cmd {
            prog: prog.into(),
            args,
        }
    }

    pub fn arg(mut self, a: impl Into<String>) -> Self {
        self.args.push(a.into());
        self
    }

    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: Into<String>,
    {
        self.args.extend(args.into_iter().map(Into::into));
        self
    }
}

impl std::fmt::Display for Cmd {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.prog)?;
        for a in &self.args {
            write!(f, " {}", a)?;
        }
        Ok(())
    }
}

/// 试运行模式：设置 `SHELLCRASH_DRY_RUN=1` 后只打印所有外部命令，不真正执行。
pub fn dry_run() -> bool {
    matches!(
        std::env::var("SHELLCRASH_DRY_RUN").as_deref(),
        Ok("1") | Ok("on") | Ok("ON") | Ok("true")
    )
}

fn build_command(cmd: &Cmd, envs: &[(String, String)], inherit: bool) -> Command {
    let mut c = Command::new(&cmd.prog);
    c.args(&cmd.args);
    for (k, v) in envs {
        c.env(k, v);
    }
    if !inherit {
        c.stdin(Stdio::null());
        c.stdout(Stdio::null());
    }
    c
}

/// 执行命令并捕获输出（失败/不存在返回 None）。
pub fn output_env(cmd: &Cmd, envs: &[(String, String)]) -> Option<Output> {
    if dry_run() {
        eprintln!("[dry-run] {cmd}");
        return None;
    }
    build_command(cmd, envs, false)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .ok()
}

pub fn output(cmd: &Cmd) -> Option<Output> {
    output_env(cmd, &[])
}

/// 执行命令并返回是否成功（命令不存在视为失败）。
pub fn status(cmd: &Cmd) -> bool {
    status_env(cmd, &[])
}

pub fn status_env(cmd: &Cmd, envs: &[(String, String)]) -> bool {
    if dry_run() {
        eprintln!("[dry-run] {cmd}");
        return false;
    }
    match build_command(cmd, envs, false).status() {
        Ok(s) => s.success(),
        Err(_) => false,
    }
}

/// 静默执行：stdout/stderr 都丢弃（对应 shell 里大量 `>/dev/null 2>&1` 的清理类命令）。
///
/// 用于“允许失败”的命令，例如删除不存在的 iptables 链/ipset/路由：
/// 失败是预期行为，不应把内核/iptables 的报错泄漏到终端。
pub fn status_quiet(cmd: &Cmd) -> bool {
    status_env_quiet(cmd, &[])
}

pub fn status_env_quiet(cmd: &Cmd, envs: &[(String, String)]) -> bool {
    if dry_run() {
        eprintln!("[dry-run] {cmd}");
        return false;
    }
    match build_command(cmd, envs, false)
        .stderr(Stdio::null())
        .status()
    {
        Ok(s) => s.success(),
        Err(_) => false,
    }
}

/// 执行命令并把输出接到当前进程的 stdout/stderr（对应 shell 里直接调用命令）。
pub fn run_inherit(cmd: &Cmd) -> bool {
    if dry_run() {
        eprintln!("[dry-run] {cmd}");
        return false;
    }
    let mut c = Command::new(&cmd.prog);
    c.args(&cmd.args);
    c.stdin(Stdio::inherit())
        .stdout(Stdio::inherit())
        .stderr(Stdio::inherit());
    match c.status() {
        Ok(s) => s.success(),
        Err(_) => false,
    }
}

/// 执行命令，把 stdout 写入文件（对应 shell 的 `cmd > file`）。
pub fn run_to_file(cmd: &Cmd, out: &Path) -> bool {
    if let Some(parent) = out.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }
    if dry_run() {
        eprintln!("[dry-run] {cmd} > {}", out.display());
        return false;
    }
    let Ok(file) = fs::File::create(out) else {
        return false;
    };
    let mut c = Command::new(&cmd.prog);
    c.args(&cmd.args)
        .stdin(Stdio::null())
        .stdout(Stdio::from(file))
        .stderr(Stdio::null());
    matches!(c.status(), Ok(s) if s.success())
}

/// 执行命令，从文件读取 stdin（对应 shell 的 `cmd < file`）。
pub fn run_with_stdin(cmd: &Cmd, input: &Path) -> bool {
    if dry_run() {
        eprintln!("[dry-run] {cmd} < {}", input.display());
        return false;
    }
    let Ok(file) = fs::File::open(input) else {
        return false;
    };
    let mut c = Command::new(&cmd.prog);
    c.args(&cmd.args)
        .stdin(Stdio::from(file))
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    matches!(c.status(), Ok(s) if s.success())
}

/// 执行命令，成功时返回 stdout 文本。
pub fn stdout(cmd: &Cmd) -> Option<String> {
    output(cmd).map(|o| String::from_utf8_lossy(&o.stdout).to_string())
}

/// 执行命令，返回 stdout+stderr 合并文本（对应 `2>&1`）。
pub fn combined(cmd: &Cmd) -> String {
    match output(cmd) {
        Some(o) => {
            let mut s = String::from_utf8_lossy(&o.stdout).to_string();
            s.push_str(&String::from_utf8_lossy(&o.stderr));
            s
        }
        None => String::new(),
    }
}

/// 判断命令是否在 PATH 中可用。
pub fn has_cmd(name: &str) -> bool {
    if name.contains('/') {
        return is_executable(Path::new(name));
    }
    let Some(path) = std::env::var_os("PATH") else {
        return false;
    };
    for dir in std::env::split_paths(&path) {
        let cand = dir.join(name);
        if is_executable(&cand) {
            return true;
        }
    }
    false
}

pub fn is_executable(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    match fs::metadata(path) {
        Ok(m) => m.is_file() && (m.permissions().mode() & 0o111) != 0,
        Err(_) => false,
    }
}

// ---------- 文件操作 ----------

pub fn read(path: &Path) -> Option<String> {
    fs::read_to_string(path).ok()
}

pub fn read_trim(path: &Path) -> String {
    read(path).map(|s| s.trim().to_string()).unwrap_or_default()
}

pub fn write(path: &Path, text: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    fs::write(path, text)
}

pub fn append(path: &Path, text: &str) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    let mut f = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)?;
    f.write_all(text.as_bytes())
}

pub fn mkdir_p(path: &Path) -> io::Result<()> {
    fs::create_dir_all(path)
}

pub fn exists(path: &Path) -> bool {
    path.exists()
}

pub fn is_file(path: &Path) -> bool {
    path.is_file()
}

pub fn is_dir(path: &Path) -> bool {
    path.is_dir()
}

pub fn file_size(path: &Path) -> u64 {
    fs::metadata(path).map(|m| m.len()).unwrap_or(0)
}

pub fn remove_file(path: &Path) {
    let _ = fs::remove_file(path);
}

pub fn remove_dir_all(path: &Path) {
    let _ = fs::remove_dir_all(path);
}

/// 清空目录内容（保留目录本身）。
pub fn clear_dir(path: &Path) {
    if let Ok(entries) = fs::read_dir(path) {
        for entry in entries.flatten() {
            let p = entry.path();
            if p.is_dir() && !p.is_symlink() {
                let _ = fs::remove_dir_all(&p);
            } else {
                let _ = fs::remove_file(&p);
            }
        }
    }
}

pub fn copy_file(from: &Path, to: &Path) -> io::Result<u64> {
    if let Some(parent) = to.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    fs::copy(from, to)
}

pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    if let Some(parent) = to.parent() {
        if !parent.as_os_str().is_empty() {
            fs::create_dir_all(parent)?;
        }
    }
    fs::rename(from, to)
}

pub fn chmod(path: &Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
}

pub fn chmod_x(path: &Path) {
    chmod(path, 0o755);
}

pub fn touch(path: &Path) {
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::OpenOptions::new().create(true).append(true).open(path);
}

pub fn symlink(original: &Path, link: &Path) {
    let _ = fs::remove_file(link);
    if let Some(parent) = link.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = std::os::unix::fs::symlink(original, link);
}

/// 按文件名排序列出目录项（不存在返回空）。
pub fn list_dir(path: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Ok(entries) = fs::read_dir(path) {
        for e in entries.flatten() {
            out.push(e.path());
        }
    }
    out.sort();
    out
}

/// 递归查找目录下满足条件的普通文件。
pub fn walk_files(dir: &Path, out: &mut Vec<PathBuf>) {
    if let Ok(entries) = fs::read_dir(dir) {
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() && !p.is_symlink() {
                walk_files(&p, out);
            } else if p.is_file() {
                out.push(p);
            }
        }
    }
}

// ---------- 终端交互 ----------

/// 等价 `read -p "prompt" var`：打印提示并读一行，去掉换行。
pub fn input(prompt: &str) -> String {
    print!("{prompt}");
    let _ = io::stdout().flush();
    let mut line = String::new();
    let stdin = io::stdin();
    match stdin.lock().read_line(&mut line) {
        Ok(0) | Err(_) => String::new(),
        Ok(_) => line.trim_end_matches(['\n', '\r']).to_string(),
    }
}

/// 读取一行（不打印提示）。
pub fn read_line() -> String {
    let mut line = String::new();
    let _ = io::stdin().lock().read_line(&mut line);
    line.trim_end_matches(['\n', '\r']).to_string()
}

pub fn sleep_secs(secs: u64) {
    if secs > 0 {
        std::thread::sleep(std::time::Duration::from_secs(secs));
    }
}

/// 等价 `date +格式`。
pub fn date_format(fmt: &str) -> String {
    stdout(&Cmd::new("date", &[fmt]))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

pub fn now_stamp() -> String {
    date_format("+%G-%m-%d_%H:%M:%S")
}

pub fn now_epoch() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn today_compact() -> String {
    date_format("+%Y%m%d")
}

/// 人类可读的运行时长（对应 `date -u -d @秒 +%H小时%M分%S秒`）。
pub fn format_duration(total: u64) -> String {
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    format!("{h:02}小时{m:02}分{s:02}秒")
}

// ---------- 编码辅助 ----------

/// 标准 base64（用于 curl Proxy-Authorization）。
pub fn base64_encode(input: &str) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes = input.as_bytes();
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = *chunk.get(1).unwrap_or(&0) as u32;
        let b2 = *chunk.get(2).unwrap_or(&0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 63) as usize] as char);
        out.push(TABLE[((n >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

/// 按空白拆分为 shell 风格参数（用于 COMMAND 配置项）。
pub fn split_command(cmdline: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut chars = cmdline.chars();
    while let Some(c) = chars.next() {
        match quote {
            Some(q) => {
                if c == q {
                    quote = None;
                } else if c == '\\' && q == '"' {
                    if let Some(n) = chars.next() {
                        cur.push(n);
                    }
                } else {
                    cur.push(c);
                }
            }
            None => {
                if c == '\'' || c == '"' {
                    quote = Some(c);
                } else if c == '\\' {
                    if let Some(n) = chars.next() {
                        cur.push(n);
                    }
                } else if c.is_whitespace() {
                    if !cur.is_empty() {
                        out.push(std::mem::take(&mut cur));
                    }
                } else {
                    cur.push(c);
                }
            }
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

/// 从多行文本中取第一行非空内容。
pub fn first_line(text: &str) -> String {
    text.lines().next().unwrap_or("").trim().to_string()
}

/// 拆分“逗号分隔”的 DNS 列表并取第一个。
pub fn first_csv(s: &str) -> String {
    s.split(',').next().unwrap_or("").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cmd_display() {
        let c = Cmd::new("iptables", &["-w", "-t", "mangle", "-A", "x"]);
        assert_eq!(c.to_string(), "iptables -w -t mangle -A x");
    }

    #[test]
    fn base64_works() {
        assert_eq!(base64_encode("user:pass"), "dXNlcjpwYXNz");
        assert_eq!(base64_encode("a"), "YQ==");
        assert_eq!(base64_encode("ab"), "YWI=");
        assert_eq!(base64_encode(""), "");
    }

    #[test]
    fn split_command_quotes() {
        assert_eq!(
            split_command("/tmp/x/CrashCore run -D /a -C /tmp/b"),
            vec!["/tmp/x/CrashCore", "run", "-D", "/a", "-C", "/tmp/b"]
        );
        assert_eq!(split_command("echo 'a b' c"), vec!["echo", "a b", "c"]);
    }

    #[test]
    fn duration_format() {
        assert_eq!(format_duration(3661), "01小时01分01秒");
    }
}
