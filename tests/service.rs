//! 服务启停编排集成测试：`crash -s start/stop`。
//!
//! 用 mock 内核（shell 脚本把自己的 comm 改成 CrashCore，然后常驻）验证：
//! 启动 worker -> 配置装配 -> 内核拉起 -> afstart 写启动时间；停止 -> 清 pid、杀内核、删运行目录内核。
//! 防火墙操作通过 `SHELLCRASH_SKIP_FIREWALL=1` 跳过，不会真的改 iptables / 路由。

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

fn crash_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_crash"))
}

fn pid_alive(pid: i32) -> bool {
    Path::new(&format!("/proc/{pid}")).exists()
}

fn comm_of(pid: i32) -> String {
    std::fs::read_to_string(format!("/proc/{pid}/comm"))
        .map(|s| s.trim().to_string())
        .unwrap_or_default()
}

struct Sandbox {
    root: PathBuf,
}

impl Sandbox {
    fn setup(tag: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("shellcrash-svc-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let crashdir = root.join("crashdir");
        let tmpdir = root.join("tmp");
        std::fs::create_dir_all(crashdir.join("configs")).unwrap();
        std::fs::create_dir_all(crashdir.join("jsons")).unwrap();
        std::fs::create_dir_all(tmpdir.join("jsons")).unwrap();
        std::fs::write(crashdir.join("version"), "2.0.0\n").unwrap();
        std::fs::write(
            crashdir.join("assets.conf"),
            "core_assets_commit=testcommit\n",
        )
        .unwrap();
        std::fs::write(
            crashdir.join("configs/ShellCrash.cfg"),
            "versionsh_l=2.0.0\n\
             crashcore=crashcore\n\
             dns_mod=mix\n\
             cn_ip_route=OFF\n\
             ipv6_redir=OFF\n\
             mix_port=7890\n\
             redir_port=7892\n\
             tproxy_port=7893\n\
             dns_port=1053\n\
             fwmark=7892\n\
             table=100\n\
             dns_nameserver='223.5.5.5'\n\
             dns_fallback='1.1.1.1'\n\
             dns_resolver='223.5.5.5'\n\
             skip_cert=ON\n\
             sniffer=ON\n\
             common_ports=ON\n\
             hosts_opt=ON\n",
        )
        .unwrap();
        std::fs::write(
            crashdir.join("configs/command.env"),
            format!(
                "TMPDIR={}\nBINDIR={}\nCOMMAND=\"$TMPDIR/CrashCore run -D $BINDIR -C $TMPDIR/jsons\"\n",
                tmpdir.display(),
                crashdir.display()
            ),
        )
        .unwrap();
        // 用户配置：带 cn 规则集 tag，避免启动前触发规则集下载
        std::fs::write(
            crashdir.join("jsons/config.json"),
            r#"{
  "outbounds": [
    {"type": "selector", "tag": "🚀 节点选择", "outbounds": ["DIRECT"]},
    {"type": "direct", "tag": "DIRECT"}
  ],
  "route": {
    "rule_set": [{"tag": "cn", "type": "local", "format": "binary", "path": "/tmp/key.srs"}],
    "rules": [{"rule_set": ["cn"], "outbound": "DIRECT"}],
    "final": "🚀 节点选择"
  }
}"#,
        )
        .unwrap();

        // mock 内核：format 直接输出用户配置；其它子命令成功；常驻并伪装 comm
        let script = format!(
            "#!/bin/sh\n\
             echo CrashCore > /proc/$$/comm\n\
             case \"$1\" in\n\
               format) cat '{}/jsons/config.json'; exit 0 ;;\n\
               check) exit 0 ;;\n\
               version) printf 'CrashCore-Rs version 9.9.9\n\nEnvironment: rust kernel 9.9.9 aarch64-linux\n'; exit 0 ;;\n\
               -h) echo 'sing-box usage'; exit 0 ;;\n\
             esac\n\
             while :; do sleep 1; done\n",
            crashdir.display()
        );
        let mut script = script;
        while script.len() < 2200 {
            script.push_str("# padding for size check\n");
        }
        let core = tmpdir.join("CrashCore");
        std::fs::write(&core, script).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&core, std::fs::Permissions::from_mode(0o755)).unwrap();

        Sandbox { root }
    }

    fn crashdir(&self) -> PathBuf {
        self.root.join("crashdir")
    }

    fn tmpdir(&self) -> PathBuf {
        self.root.join("tmp")
    }

    fn run(&self, args: &[&str]) -> std::process::ExitStatus {
        Command::new(crash_bin())
            .args(args)
            .env("CRASHDIR", self.crashdir())
            .env("SHELLCRASH_SKIP_FIREWALL", "1")
            .env("HOME", "/root")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("运行 crash 失败")
    }

    fn cleanup(&self) {
        // 兜底清理可能残留的 mock 内核
        if let Ok(text) = std::fs::read_to_string(self.tmpdir().join("shellcrash.pid")) {
            if let Ok(pid) = text.trim().parse::<i32>() {
                unsafe {
                    extern "C" {
                        fn kill(pid: i32, sig: i32) -> i32;
                    }
                    kill(pid, 15);
                }
            }
        }
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

#[test]
fn start_and_stop_orchestration() {
    let sb = Sandbox::setup("orch");

    let status = sb.run(&["-s", "start"]);
    assert!(status.success(), "crash -s start 返回失败");

    // 等待后台 worker 完成启动：pid 文件出现、内核存活、启动时间写入
    let pid_file = sb.tmpdir().join("shellcrash.pid");
    let mut pid = 0;
    for _ in 0..100 {
        if let Ok(text) = std::fs::read_to_string(&pid_file) {
            if let Ok(v) = text.trim().parse::<i32>() {
                if pid_alive(v) && comm_of(v) == "CrashCore" {
                    pid = v;
                    break;
                }
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    assert!(pid > 0, "启动后未发现 CrashCore 进程");

    // afstart 会写启动时间
    let start_time = sb.tmpdir().join("crash_start_time");
    for _ in 0..100 {
        if start_time.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    assert!(start_time.exists(), "afstart 未写启动时间");

    // 生成的配置片段存在
    assert!(sb.tmpdir().join("jsons/outbounds.json").exists());
    assert!(sb.tmpdir().join("jsons/inbounds.json").exists());
    assert!(sb.tmpdir().join("jsons/dns.json").exists());

    // 守护脚本要给内核抬 nofile（0.13.6+ 的 UDP 流表按 RLIMIT_NOFILE 自适应）
    let supervisor = std::fs::read_to_string(sb.tmpdir().join("kernel-supervisor.sh"))
        .expect("未生成 kernel-supervisor.sh");
    assert!(
        supervisor.contains("ulimit -Hn 65535"),
        "守护脚本未抬 hard nofile"
    );
    assert!(
        supervisor.contains("ulimit -Sn 65535"),
        "守护脚本未抬 soft nofile"
    );
    // 永久性故障不能每 15 秒无限重启
    assert!(supervisor.contains("sleep 300"), "守护脚本缺少长退避");

    // 停止
    let status = sb.run(&["-s", "stop"]);
    assert!(status.success(), "crash -s stop 返回失败");
    for _ in 0..50 {
        if !pid_alive(pid) {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(200));
    }
    assert!(!pid_alive(pid), "停止后 CrashCore 进程仍存活");
    assert!(
        !sb.tmpdir().join("CrashCore").exists(),
        "停止后未删除运行目录内核"
    );
    assert!(!pid_file.exists(), "停止后未清理 pid 文件");

    sb.cleanup();
}

#[test]
fn worker_aborts_when_start_error_marker_exists() {
    let sb = Sandbox::setup("starterror");
    std::fs::write(sb.crashdir().join(".start_error"), "").unwrap();

    // 直接调用后台 worker：等价自动启动钩子绕过 start 清理时的 bfstart 入口。
    // 注意 `crash -s start` 会先移除 .start_error（与原脚本 start.sh 一致）。
    let status = sb.run(&["__svc-start-worker"]);
    assert!(!status.success(), ".start_error 存在时 worker 应失败退出");
    assert!(
        !sb.tmpdir().join("shellcrash.pid").exists(),
        ".start_error 存在时不应启动内核"
    );

    sb.cleanup();
}
