//! 初始化安装目录的集成测试：`crash -i` 在隔离目录里完成配置、运行参数、快捷命令等初始化。

use std::path::PathBuf;
use std::process::Command;

fn crash_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_crash"))
}

struct Sandbox {
    root: PathBuf,
    alias_bin_dir: PathBuf,
}

impl Sandbox {
    fn new(tag: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("shellcrash-init-{}-{}", tag, std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("crashdir")).unwrap();
        std::fs::create_dir_all(root.join("bin")).unwrap();
        std::fs::write(root.join("profile"), "# /etc/profile\n").unwrap();
        let alias_bin_dir = root.join("bin");
        Sandbox {
            root,
            alias_bin_dir,
        }
    }

    fn crashdir(&self) -> PathBuf {
        self.root.join("crashdir")
    }

    fn run_init(&self) -> std::process::Output {
        Command::new(crash_bin())
            .arg("-i")
            .env("CRASHDIR", self.crashdir())
            .env("my_alias", "sc")
            .env(
                "url",
                "https://raw.githubusercontent.com/zhemed/ShellCrash-Rs/main",
            )
            .env("__profile_path", self.root.join("profile"))
            .env("__alias_bin_dir", &self.alias_bin_dir)
            .output()
            .expect("运行 crash -i 失败")
    }

    fn read(&self, rel: &str) -> String {
        std::fs::read_to_string(self.crashdir().join(rel)).unwrap_or_default()
    }
}

#[test]
fn init_creates_runtime_layout_and_config() {
    let sb = Sandbox::new("layout");
    // 模拟运行包里的公共列表
    std::fs::write(sb.crashdir().join("fake_ip_filter.list"), "# list\n*.lan\n").unwrap();
    std::fs::write(sb.crashdir().join("version"), "2.0.0\n").unwrap();
    std::fs::write(sb.crashdir().join("crash"), "# placeholder\n").unwrap();

    let out = sb.run_init();
    assert!(
        out.status.success(),
        "crash -i 失败：{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    // 配置固定项
    let cfg = sb.read("configs/ShellCrash.cfg");
    for (key, value) in [
        ("firewall_mod", "iptables"),
        ("redir_mod", "Tproxy模式"),
        ("firewall_area", "1"),
        ("crashcore", "crashcore"),
        ("dns_mod", "mix"),
        ("cn_ip_route", "ON"),
        ("versionsh_l", "2.0.0"),
        ("my_alias", "sc"),
        (
            "update_url",
            "https://raw.githubusercontent.com/zhemed/ShellCrash-Rs/main",
        ),
    ] {
        assert!(
            cfg.contains(&format!("{key}={value}")),
            "配置缺少 {key}={value}\n{cfg}"
        );
    }

    // 运行参数
    let env = sb.read("configs/command.env");
    assert!(env.contains("TMPDIR=/tmp/ShellCrash"), "{env}");
    assert!(
        env.contains(&format!("BINDIR={}", sb.crashdir().display())),
        "{env}"
    );
    assert!(env.contains("COMMAND="), "{env}");

    // 目录
    assert!(sb.crashdir().join("jsons").is_dir());
    assert!(sb.crashdir().join("ruleset").is_dir());

    // 公共列表归位
    assert!(sb.crashdir().join("configs/fake_ip_filter.list").exists());

    // profile 快捷命令
    let profile = std::fs::read_to_string(sb.root.join("profile")).unwrap();
    assert!(profile.contains("alias sc="), "{profile}");
    assert!(profile.contains("export CRASHDIR="), "{profile}");

    // /usr/local/bin 快捷入口（软链）
    let link = sb.root.join("bin/sc");
    assert!(link.symlink_metadata().is_ok(), "缺少快捷命令软链");

    let _ = std::fs::remove_dir_all(&sb.root);
}

#[test]
fn init_is_idempotent_and_keeps_user_values() {
    let sb = Sandbox::new("idempotent");
    std::fs::write(sb.crashdir().join("version"), "2.0.0\n").unwrap();
    std::fs::write(sb.crashdir().join("crash"), "# placeholder\n").unwrap();

    assert!(sb.run_init().status.success());
    // 用户改端口后再初始化，应保留用户值
    let cfg_path = sb.crashdir().join("configs/ShellCrash.cfg");
    let mut cfg = std::fs::read_to_string(&cfg_path).unwrap();
    cfg.push_str("mix_port=17890\ntable=101\n");
    std::fs::write(&cfg_path, cfg).unwrap();

    assert!(sb.run_init().status.success());
    let cfg = std::fs::read_to_string(&cfg_path).unwrap();
    assert!(cfg.contains("mix_port=17890"), "{cfg}");
    assert!(cfg.contains("table=101"), "{cfg}");
    // profile 不应重复追加
    let profile = std::fs::read_to_string(sb.root.join("profile")).unwrap();
    assert_eq!(profile.matches("alias sc=").count(), 1, "{profile}");

    let _ = std::fs::remove_dir_all(&sb.root);
}

#[test]
fn init_reads_legacy_shell_config() {
    // 兼容从 shell 版升级：已有 ShellCrash.cfg / command.env 应被正确读取
    let sb = Sandbox::new("legacy");
    std::fs::create_dir_all(sb.crashdir().join("configs")).unwrap();
    std::fs::write(sb.crashdir().join("version"), "1.9.4-ikuai\n").unwrap();
    std::fs::write(sb.crashdir().join("crash"), "# placeholder\n").unwrap();
    std::fs::write(
        sb.crashdir().join("configs/ShellCrash.cfg"),
        "#ShellCrash配置文件，不明勿动！\n\
         firewall_mod=iptables\n\
         redir_mod=Tproxy模式\n\
         dns_nameserver='https://583320.alidns.com'\n\
         authentication='user:pass'\n\
         mix_port=7890\n",
    )
    .unwrap();
    std::fs::write(
        sb.crashdir().join("configs/command.env"),
        "TMPDIR=/tmp/ShellCrash\nBINDIR=/usr/share/ShellCrash\nCOMMAND=\"$TMPDIR/CrashCore run -D $BINDIR -C $TMPDIR/jsons\"\n",
    )
    .unwrap();

    assert!(sb.run_init().status.success());
    let cfg = std::fs::read_to_string(sb.crashdir().join("configs/ShellCrash.cfg")).unwrap();
    // 旧值保留（重写后引号形式可能变化，语义不变）
    assert!(
        cfg.contains("dns_nameserver=https://583320.alidns.com"),
        "{cfg}"
    );
    assert!(cfg.contains("authentication=user:pass"), "{cfg}");
    // 版本号已更新
    assert!(cfg.contains("versionsh_l=1.9.4-ikuai"), "{cfg}");

    let _ = std::fs::remove_dir_all(&sb.root);
}

#[test]
fn init_warns_when_alias_bin_dir_missing() {
    // 新系统可能没有 /usr/local/bin：此时必须明确提示，而不是静默跳过
    let mut sb = Sandbox::new("no-bin-dir");
    sb.alias_bin_dir = sb.root.join("missing-bin");
    std::fs::write(sb.crashdir().join("version"), "2.0.0\n").unwrap();
    std::fs::write(sb.crashdir().join("crash"), "# placeholder\n").unwrap();

    let out = sb.run_init();
    assert!(out.status.success());
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(text.contains("未找到系统目录"), "缺少目录缺失告警：{text}");
    assert!(
        text.contains("快捷指令仍可用"),
        "告警应说明 alias 仍可用：{text}"
    );
    assert!(text.contains("crash -i"), "告警未给出修复方式：{text}");
    // profile 的 alias 仍应写入（登录 shell 可用）
    let profile = std::fs::read_to_string(sb.root.join("profile")).unwrap();
    assert!(profile.contains("alias sc="), "{profile}");

    let _ = std::fs::remove_dir_all(&sb.root);
}
