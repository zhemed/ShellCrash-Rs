//! 服务启停：对应 scripts/start.sh + starts/bfstart.sh + starts/afstart.sh + starts/start_legacy.sh。
//!
//! 内核由 `kernel-supervisor.sh` 守护启动：记录每次退出的退出码/信号，异常退出自动重启，
//! 避免内核崩溃后长时间断网；管理器 stop 时通过 `.kernel-stop` 标记让守护进程退出。
//!
//! 流程与 shell 版本一致：
//! 1. `start`：停旧实例 -> 清理防火墙 -> 后台拉起 worker；
//! 2. worker：启动前准备（配置、内核、规则集、配置装配）-> 后台启动内核 -> 启动后处理（防火墙）；
//! 3. `stop`：按 pid 文件终止 -> 清理防火墙 -> killall 内核 -> 删除运行目录内核。

use std::path::{Path, PathBuf};

use crate::ctx::Ctx;
use crate::install::ensure_init;
use crate::singbox;
use crate::{firewall, geo, logx, procx, util};

/// `crash -s <子命令>` / `start.sh <子命令>` 分发。
pub fn dispatch(args: &[String]) -> i32 {
    match args.first().map(String::as_str) {
        Some("start") => {
            let mut ctx = Ctx::bootstrap();
            ensure_init(&mut ctx);
            start(&mut ctx);
            0
        }
        Some("stop") => {
            let mut ctx = Ctx::bootstrap();
            ensure_init(&mut ctx);
            stop(&mut ctx);
            0
        }
        Some("restart") => {
            let mut ctx = Ctx::bootstrap();
            ensure_init(&mut ctx);
            stop(&mut ctx);
            start(&mut ctx);
            0
        }
        None | Some("") => 0,
        Some(other) => {
            // 与原脚本一致：未知子命令当作外部命令执行
            let mut cmd = std::process::Command::new(other);
            cmd.args(&args[1..]);
            match cmd.status() {
                Ok(s) => s.code().unwrap_or(1),
                Err(_) => 1,
            }
        }
    }
}

/// 启动服务：主进程只负责清理并拉起后台 worker，随后立即返回。
pub fn start(ctx: &mut Ctx) {
    // 禁止多实例（内核可能刚好处在守护进程的重启间隙，也要把守护进程算在内）
    if procx::core_running() || supervisor_running(ctx) {
        stop(ctx);
    }
    stop_firewall(ctx);
    util::remove_file(&ctx.start_error_file());
    // 后台 worker 负责完整启动流程
    let _ = procx::spawn_detached(
        &[procx::current_exe(), "__svc-start-worker".to_string()],
        true,
    );
}

/// 后台 worker：启动前准备 -> 启动内核 -> 启动后处理。
pub fn start_worker(ctx: &mut Ctx) -> i32 {
    if !bfstart(ctx) {
        return 1;
    }
    start_legacy(ctx);
    afstart(ctx)
}

/// 启动前准备（bfstart.sh）。
pub fn bfstart(ctx: &mut Ctx) -> bool {
    let _ = util::mkdir_p(&ctx.tmpdir);

    // 上次启动失败时终止自启动
    if ctx.start_error_file().exists() {
        return false;
    }

    // 检查内核配置文件
    if !ctx.core_config().exists() {
        if !ctx.get_str("Url").is_empty() || !ctx.get_str("Https").is_empty() {
            logx::log(ctx, "未找到配置文件，正在下载！", Some(33));
            if !singbox::get_core_config(ctx) {
                return false;
            }
        } else {
            logx::log(ctx, "未找到配置文件链接，请先导入配置文件！", Some(31));
            return false;
        }
    }

    // 内核及规则集检查
    singbox::singbox_check(ctx);

    // 准备启动目录
    let jsons = ctx.tmp_jsons_dir();
    if jsons.is_dir() {
        util::clear_dir(&jsons);
    } else {
        let _ = util::mkdir_p(&jsons);
    }

    if !ctx.disoverride() {
        if !singbox::modify_json(ctx) {
            return false;
        }
    } else {
        util::symlink(&ctx.core_config(), &jsons.join("config.json"));
    }

    // 检查下载 cnip 绕过相关文件
    if ctx.is_on("cn_ip_route") && ctx.dns_mod() != "fake-ip" {
        geo::prepare_cnip(ctx);
    }
    true
}

fn supervisor_script(ctx: &Ctx) -> PathBuf {
    ctx.tmpdir.join("kernel-supervisor.sh")
}

fn supervisor_pid_file(ctx: &Ctx) -> PathBuf {
    ctx.tmpdir.join("kernel-supervisor.pid")
}

fn kernel_stop_flag(ctx: &Ctx) -> PathBuf {
    ctx.tmpdir.join(".kernel-stop")
}

/// 守护进程是否在运行（读 pid 文件 + cmdline 校验，避免 pid 复用误判）。
fn supervisor_running(ctx: &Ctx) -> bool {
    let Some(pid) =
        util::read(&supervisor_pid_file(ctx)).and_then(|text| text.trim().parse::<i32>().ok())
    else {
        return false;
    };
    if !procx::is_alive(pid) {
        return false;
    }
    util::read(&PathBuf::from(format!("/proc/{pid}/cmdline")))
        .map(|cmdline| cmdline.contains("kernel-supervisor.sh"))
        .unwrap_or(false)
}

/// 生成内核守护脚本：启动内核、等待退出、记录退出码/信号、异常自动重启。
fn write_supervisor_script(ctx: &Ctx) -> Option<PathBuf> {
    let path = supervisor_script(ctx);
    let script = r#"#!/bin/sh
# ShellCrash-Rs 内核守护脚本（管理器生成，勿手改）
# 1. 记录每次内核退出的退出码/信号，便于定位异常退出；
# 2. 非管理器停止（无 .kernel-stop）时自动重启内核，避免长时间断网。
TMPDIR="$1"
shift
: "${TMPDIR:=/tmp/ShellCrash}"
LOG="$TMPDIR/CrashCore.log"
EXIT_LOG="$TMPDIR/CrashCore-exit.log"
PID_FILE="$TMPDIR/shellcrash.pid"
STOP_FILE="$TMPDIR/.kernel-stop"
RESTART_FILE="$TMPDIR/.kernel-restarts"
ulimit -c unlimited 2>/dev/null
# 内核 0.13.6+ 的 tproxy UDP 流表按 RLIMIT_NOFILE 自适应（init 继承来的软上限常见只有
# 1024）。root 可以把 hard 一起抬到 65535，再拉平 soft；BusyBox 不支持 -H/-S 时退回 -n。
ulimit -Hn 65535 2>/dev/null
ulimit -Sn 65535 2>/dev/null || ulimit -n 4096 2>/dev/null
echo "[$(date '+%Y-%m-%d %H:%M:%S')] supervisor started pid=$$" >> "$EXIT_LOG"
while :; do
    [ -f "$STOP_FILE" ] && break
    [ -x "$1" ] || { echo "[$(date '+%Y-%m-%d %H:%M:%S')] core binary missing, supervisor exit" >> "$EXIT_LOG"; break; }
    "$@" >> "$LOG" 2>&1 &
    KPID=$!
    echo "$KPID" > "$PID_FILE"
    wait "$KPID"
    RC=$?
    SIG=""
    [ "$RC" -gt 128 ] && SIG=" signal=$((RC-128))"
    echo "[$(date '+%Y-%m-%d %H:%M:%S')] kernel exited rc=$RC$SIG" >> "$EXIT_LOG"
    [ -f "$STOP_FILE" ] && break
    N=$(cat "$RESTART_FILE" 2>/dev/null || echo 0)
    N=$((N+1))
    echo "$N" > "$RESTART_FILE"
    if [ "$N" -le 20 ]; then
        sleep 3
    elif [ "$N" -le 50 ]; then
        sleep 15
    else
        [ "$N" -eq 51 ] && echo "[$(date '+%Y-%m-%d %H:%M:%S')] kernel restarted 50 times; backing off to 300s (check CrashCore.log)" >> "$EXIT_LOG"
        sleep 300
    fi
done
echo "[$(date '+%Y-%m-%d %H:%M:%S')] supervisor stopped" >> "$EXIT_LOG"
"#;
    let _ = util::mkdir_p(&ctx.tmpdir);
    if util::write(&path, script).is_err() {
        return None;
    }
    util::chmod_x(&path);
    Some(path)
}

/// 后台启动内核（start_legacy.sh）：通过守护脚本启动，日志/退出状态落盘。
pub fn start_legacy(ctx: &Ctx) {
    let argv = ctx.core_command_argv();
    if argv.is_empty() {
        return;
    }
    let _ = util::mkdir_p(&ctx.tmpdir);
    let Some(script) = write_supervisor_script(ctx) else {
        return;
    };
    // 清理上次的停止标记与重启计数
    util::remove_file(&kernel_stop_flag(ctx));
    util::remove_file(&ctx.tmpdir.join(".kernel-restarts"));
    let mut spawn_argv: Vec<String> = vec![
        "/bin/sh".to_string(),
        script.display().to_string(),
        ctx.tmpdir.display().to_string(),
    ];
    spawn_argv.extend(argv.iter().cloned());
    let envs = vec![(
        "CRASHCORE_CRASH_LOG".to_string(),
        ctx.tmpdir.join("CrashCore-crash.log").display().to_string(),
    )];
    let log_path = ctx.tmpdir.join("kernel-supervisor.log");
    if let Ok(pid) = procx::spawn_detached_with_log_env(&spawn_argv, &log_path, &envs) {
        let _ = util::write(&supervisor_pid_file(ctx), &format!("{pid}\n"));
    }
}

/// 启动后处理（afstart.sh）：延迟、等待内核、配置防火墙、记录启动时间。
pub fn afstart(ctx: &mut Ctx) -> i32 {
    // 延迟启动
    if !ctx.start_time_file().exists() && ctx.start_delay() > 0 {
        let delay = ctx.start_delay();
        logx::log(ctx, &format!("ShellCrash将延迟{delay}秒启动"), Some(31));
        util::sleep_secs(delay);
    }

    // 等待内核启动（最多15秒）
    let mut i = 1;
    while !procx::core_running() && i < 15 {
        util::sleep_secs(1);
        i += 1;
    }

    if procx::core_running() {
        util::sleep_secs(1);
        firewall::start(ctx);
        let _ = util::write(&ctx.start_time_file(), &format!("{}\n", util::now_epoch()));
        if !procx::core_running() {
            logx::log(
                ctx,
                &format!(
                    "内核启动后异常退出，服务启动失败！错误详情见 {}/core_test.log",
                    ctx.tmpdir.display()
                ),
                Some(31),
            );
            start_error(ctx);
            return 1;
        }
        // 异步提示启动成功（对应原脚本的后台 subshell）
        let _ = procx::spawn_detached(&[procx::current_exe(), "__svc-notify".to_string()], false);
        0
    } else {
        start_error(ctx);
        1
    }
}

/// 后台通知（等价 `{ sleep 5; logger ShellCrash服务已启动！; } &`）。
pub fn notify_started(ctx: &Ctx) -> i32 {
    util::sleep_secs(5);
    logx::log(ctx, "ShellCrash服务已启动！", None);
    0
}

/// 启动失败处理（start_error.sh）。
pub fn start_error(ctx: &mut Ctx) {
    for pid in procx::core_pids() {
        procx::send_signal(pid, procx::SIGKILL);
    }
    // 前台试跑一次内核，收集错误日志
    let argv = ctx.core_command_argv();
    let log_path = ctx.tmpdir.join("core_test.log");
    if !argv.is_empty() {
        let _ = util::mkdir_p(&ctx.tmpdir);
        if let Ok(file) = std::fs::File::create(&log_path) {
            let err_file = file.try_clone();
            let mut cmd = std::process::Command::new(&argv[0]);
            cmd.args(&argv[1..])
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::from(file));
            if let Ok(err_file) = err_file {
                cmd.stderr(std::process::Stdio::from(err_file));
            }
            if let Ok(mut child) = cmd.spawn() {
                util::sleep_secs(2);
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
    util::touch(&ctx.start_error_file());
    logx::log(
        ctx,
        &format!(
            "服务启动失败！请查看报错信息！详细信息请查看{}/core_test.log",
            ctx.tmpdir.display()
        ),
        Some(33),
    );
    if let Some(line) = first_error_line(&log_path) {
        logx::log(ctx, &line, Some(31));
    }
    stop(ctx);
}

fn first_error_line(log_path: &Path) -> Option<String> {
    let text = util::read(log_path)?;
    text.lines()
        .find(|line| {
            let lower = line.to_ascii_lowercase();
            lower.contains("error") || lower.contains("fatal")
        })
        .map(|s| s.trim().to_string())
}

/// 停止服务（start.sh stop）。
pub fn stop(ctx: &mut Ctx) {
    logx::log(ctx, "ShellCrash服务即将关闭……", None);
    // 先放停止标记，阻止守护进程重启内核
    let _ = util::write(&kernel_stop_flag(ctx), "1\n");
    if let Some(pid) =
        util::read(&supervisor_pid_file(ctx)).and_then(|text| text.trim().parse::<i32>().ok())
    {
        procx::send_signal(pid, procx::SIGTERM);
    }
    if let Some(text) = util::read(&ctx.pid_file()) {
        if let Ok(pid) = text.trim().parse::<i32>() {
            procx::send_signal(pid, procx::SIGTERM);
        }
        util::remove_file(&ctx.pid_file());
    }
    stop_firewall(ctx);
    procx::killall("CrashCore");
    remove_path(&ctx.tmpdir.join("CrashCore"));
}

/// 清理防火墙（仅当存在相关命令时）。
pub fn stop_firewall(ctx: &Ctx) {
    let has = util::has_cmd("iptables") || util::has_cmd("ip6tables") || util::has_cmd("ipset");
    if has {
        firewall::stop(ctx);
    }
}

fn remove_path(path: &Path) {
    if path.is_dir() && !path.is_symlink() {
        util::remove_dir_all(path);
    } else {
        util::remove_file(path);
    }
}

/// 供菜单使用：通知重启。
pub fn restart_notice(ctx: &Ctx) {
    println!("-----------------------------------------------");
    println!("\u{1b}[32m检测到已变更的内容，请重启服务！\u{1b}[0m");
    println!("-----------------------------------------------");
    let res = util::input("是否现在重启服务？(1/0) > ");
    if res == "1" {
        let mut ctx2 = ctx.clone();
        stop(&mut ctx2);
        start(&mut ctx2);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dispatch_unknown_runs_command() {
        // 只验证未知子命令会执行系统命令（true 返回 0）
        assert_eq!(dispatch(&["true".to_string()]), 0);
    }
}
