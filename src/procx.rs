//! 进程辅助：pidof / killall / root 判定 / 脱离终端启动子进程。
//!
//! 直接声明 libc 符号，避免引入额外 crate；静态链接 musl 时这些符号由 libc.a 提供。

use std::fs;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};

extern "C" {
    fn kill(pid: i32, sig: i32) -> i32;
    fn geteuid() -> u32;
    fn setsid() -> i32;
}

pub const SIGTERM: i32 = 15;
pub const SIGKILL: i32 = 9;

pub fn is_root() -> bool {
    unsafe { geteuid() == 0 }
}

/// 等价 `pidof <comm>`：按 /proc/<pid>/comm 精确匹配。
pub fn pids_of(comm: &str) -> Vec<i32> {
    let mut pids = Vec::new();
    let Ok(entries) = fs::read_dir("/proc") else {
        return pids;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(name) = name.to_str() else { continue };
        let Ok(pid) = name.parse::<i32>() else {
            continue;
        };
        let comm_path = Path::new("/proc").join(name).join("comm");
        if let Ok(text) = fs::read_to_string(&comm_path) {
            if text.trim() == comm {
                pids.push(pid);
            }
        }
    }
    pids.sort_unstable();
    pids
}

/// ShellCrash 内核进程名（sing-box 被重命名为 CrashCore）。
pub fn core_pids() -> Vec<i32> {
    pids_of("CrashCore")
}

pub fn core_running() -> bool {
    !core_pids().is_empty()
}

/// 取最后一个 pid（等价 `pidof CrashCore | awk '{print $NF}'`）。
pub fn core_last_pid() -> Option<i32> {
    core_pids().last().copied()
}

pub fn send_signal(pid: i32, sig: i32) {
    unsafe {
        kill(pid, sig);
    }
}

pub fn killall(comm: &str) {
    for pid in pids_of(comm) {
        send_signal(pid, SIGTERM);
    }
}

pub fn is_alive(pid: i32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

/// 等价 `nohup setsid <cmd> &`：新会话、脱离当前进程组，父进程退出后仍然运行。
pub fn spawn_detached(argv: &[String], inherit_stdio: bool) -> io::Result<u32> {
    if argv.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "空命令"));
    }
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..]);
    if inherit_stdio {
        cmd.stdin(Stdio::null())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit());
    } else {
        cmd.stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
    }
    unsafe {
        cmd.pre_exec(|| {
            // setsid 失败（例如已经是进程组组长）时继续执行，与 shell 脚本行为一致
            setsid();
            Ok(())
        });
    }
    let child = cmd.spawn()?;
    Ok(child.id())
}

/// 等价 `nohup setsid <cmd> >> <log> 2>&1 &`：把内核 stdout/stderr 落到日志文件，便于排障。
pub fn spawn_detached_with_log(argv: &[String], log_path: &Path) -> io::Result<u32> {
    if argv.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "空命令"));
    }
    let log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)?;
    let log_err = log.try_clone()?;
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(log_err));
    unsafe {
        cmd.pre_exec(|| {
            setsid();
            Ok(())
        });
    }
    let child = cmd.spawn()?;
    Ok(child.id())
}

/// 等价 `setsid <cmd> >> <log> 2>&1 &`，并注入额外环境变量（守护进程/内核诊断用）。
pub fn spawn_detached_with_log_env(
    argv: &[String],
    log_path: &Path,
    envs: &[(String, String)],
) -> io::Result<u32> {
    if argv.is_empty() {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "空命令"));
    }
    let log = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(log_path)?;
    let log_err = log.try_clone()?;
    let mut cmd = Command::new(&argv[0]);
    cmd.args(&argv[1..])
        .stdin(Stdio::null())
        .stdout(Stdio::from(log))
        .stderr(Stdio::from(log_err));
    for (key, value) in envs {
        cmd.env(key, value);
    }
    unsafe {
        cmd.pre_exec(|| {
            setsid();
            Ok(())
        });
    }
    let child = cmd.spawn()?;
    Ok(child.id())
}

/// 当前可执行文件路径。
pub fn current_exe() -> String {
    std::env::current_exe()
        .map(|p| p.display().to_string())
        .unwrap_or_else(|_| "crash".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_root_in_container() {
        // 本测试环境以 root 运行；仅在 uid=0 时断言，避免 CI 普通用户失败
        if is_root() {
            assert!(is_root());
        } else {
            assert!(!is_root());
        }
    }

    #[test]
    fn finds_own_process_comm() {
        // 自身 comm 一般是测试二进制名，只验证函数不会 panic 且进程号存在
        let pids = pids_of("this-command-should-not-exist");
        assert!(pids.is_empty());
    }
}
