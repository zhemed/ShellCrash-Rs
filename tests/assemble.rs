//! 配置装配集成测试：用真实的 `crash __modify` 跑完整片段生成流程，
//! 并与 shell 版（原脚本 + 官方 sing-box format 结果）产出的 golden 做语义对比。
//!
//! 测试用 mock 内核代替真实 sing-box：`format` 输出预先用 sing-box 1.13.18 生成的
//! `formatted-*.json`，`check` 直接成功，因此不依赖 qemu / arm64。

use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::Value;

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn fixture(name: &str) -> PathBuf {
    manifest_dir().join("tests/fixtures").join(name)
}

fn golden_dir(scenario: &str) -> PathBuf {
    fixture("golden").join(scenario)
}

struct Fixture {
    root: PathBuf,
}

impl Fixture {
    fn new(scenario: &str) -> Self {
        let root =
            std::env::temp_dir().join(format!("shellcrash-it-{}-{}", scenario, std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("crashdir/configs")).unwrap();
        std::fs::create_dir_all(root.join("crashdir/jsons")).unwrap();
        std::fs::create_dir_all(root.join("tmp/jsons")).unwrap();
        Fixture { root }
    }

    fn crashdir(&self) -> PathBuf {
        self.root.join("crashdir")
    }

    fn tmpdir(&self) -> PathBuf {
        self.root.join("tmp")
    }

    /// 写基础配置：$1 为额外键值。
    fn write_config(&self, extra: &str) {
        let base = "\
versionsh_l=2.0.0
firewall_mod=iptables
redir_mod=Tproxy模式
firewall_area=1
crashcore=crashcore
core_flavor=singbox
dns_mod=mix
update_url=https://raw.githubusercontent.com/zhemed/ShellCrash-Rs/main
my_alias=sc
mix_port=7890
redir_port=7892
tproxy_port=7893
dns_port=1053
fwmark=7892
table=100
dns_nameserver='https://583320.alidns.com'
dns_fallback='1.1.1.1, 8.8.8.8'
dns_resolver='223.5.5.5, 2400:3200::1'
common_ports=ON
multiport='22,80,443,8080,8443'
macfilter_type=黑名单
hosts_opt=ON
dns_protect=ON
core_v=0.8.0
";
        std::fs::write(
            self.crashdir().join("configs/ShellCrash.cfg"),
            format!("{base}{extra}"),
        )
        .unwrap();
        std::fs::write(self.crashdir().join("version"), "2.0.0\n").unwrap();
        std::fs::write(
            self.crashdir().join("assets.conf"),
            "core_assets_commit=testcommit\n",
        )
        .unwrap();
        // 安装时由 init 归位的公共列表
        for name in ["fake_ip_filter.list", "fallback_filter.list"] {
            std::fs::copy(
                manifest_dir().join("public").join(name),
                self.crashdir().join("configs").join(name),
            )
            .unwrap();
        }
        std::fs::write(
            self.crashdir().join("configs/command.env"),
            format!(
                "TMPDIR={}\nBINDIR={}\nCOMMAND=\"$TMPDIR/CrashCore run -D $BINDIR -C $TMPDIR/jsons\"\n",
                self.tmpdir().display(),
                self.crashdir().display()
            ),
        )
        .unwrap();
    }

    /// 安装 mock 内核：format 输出指定 JSON，其它子命令按需返回。
    fn install_mock_core(&self, formatted: &Path) {
        let mut script = format!(
            "#!/bin/sh\ncase \"$1\" in\n  format) cat '{}' ;;\n  check) exit 0 ;;\n  version) printf 'CrashCore-Rs version 0.8.0\n\nEnvironment: rust kernel 0.8.0 aarch64-linux\n' ;;\n  *) exit 0 ;;\nesac\n",
            formatted.display()
        );
        // 内核检测要求文件大于 2000 字节
        while script.len() < 2200 {
            script.push_str("# padding for size check\n");
        }
        let path = self.tmpdir().join("CrashCore");
        std::fs::write(&path, script).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn install_config(&self, config: &str) {
        std::fs::copy(fixture(config), self.crashdir().join("jsons/config.json")).unwrap();
    }

    fn run_modify(&self) -> std::process::Output {
        Command::new(env!("CARGO_BIN_EXE_crash"))
            .arg("__modify")
            .env("CRASHDIR", self.crashdir())
            .env("HOME", "/root")
            .output()
            .expect("运行 crash __modify 失败")
    }

    fn generated(&self, name: &str) -> Value {
        let path = self.tmpdir().join("jsons").join(name);
        let text = std::fs::read_to_string(&path)
            .unwrap_or_else(|_| panic!("缺少生成文件：{}", path.display()));
        serde_json::from_str(&text).unwrap_or_else(|e| panic!("{name} 不是合法 JSON：{e}"))
    }

    fn cleanup(&self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// 语义对比：JSON 对象字段顺序无关。
fn assert_json_eq(actual: &Value, expected: &Value, name: &str) {
    assert_eq!(
        actual,
        expected,
        "生成的 {name} 与原 shell 版参考结果不一致\nactual={}\nexpected={}",
        serde_json::to_string_pretty(actual).unwrap(),
        serde_json::to_string_pretty(expected).unwrap()
    );
}

fn golden(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

#[test]
fn scenario_a_generated_fragments_match_shell_reference() {
    let fx = Fixture::new("a");
    fx.write_config(
        "cn_ip_route=ON\nskip_cert=ON\nsniffer=ON\nipv6_redir=OFF\nipv6_support=OFF\nipv6_dns=ON\n",
    );
    fx.install_config("config-a.json");
    fx.install_mock_core(&fixture("formatted-a.json"));

    let out = fx.run_modify();
    assert!(
        out.status.success(),
        "crash __modify 失败：stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let dir = golden_dir("A");
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        assert_json_eq(&fx.generated(&name), &golden(&path), &name);
    }
    fx.cleanup();
}

#[test]
fn scenario_b_ipv6_auth_and_custom_dns_override() {
    let fx = Fixture::new("b");
    fx.write_config(
        "cn_ip_route=OFF\nskip_cert=ON\nsniffer=OFF\nipv6_redir=ON\nipv6_support=ON\nipv6_dns=OFF\nauthentication='user:pass'\n",
    );
    fx.install_config("config-a.json");
    fx.install_mock_core(&fixture("formatted-a.json"));
    std::fs::copy(
        fixture("dns-custom.json"),
        fx.crashdir().join("jsons/dns.json"),
    )
    .unwrap();
    std::fs::write(
        fx.crashdir().join("configs/fake_ip_filter"),
        "#自定义\nmy.example.com\n*.my-cdn.com\n+.my-suffix.com\nskip.*.regex.com\n",
    )
    .unwrap();
    // 公共过滤列表
    std::fs::copy(
        manifest_dir().join("public/fake_ip_filter.list"),
        fx.crashdir().join("configs/fake_ip_filter.list"),
    )
    .unwrap();

    let out = fx.run_modify();
    assert!(
        out.status.success(),
        "crash __modify 失败：stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    // 自定义 dns.json 变成 cust_dns.json，脚本生成的 dns.json 被覆盖
    let generated_dns = fx.tmpdir().join("jsons/dns.json");
    assert!(
        !generated_dns.exists(),
        "自定义 dns 覆盖时不应保留生成的 dns.json"
    );
    let cust = fx.tmpdir().join("jsons/cust_dns.json");
    assert!(cust.exists(), "缺少 cust_dns.json 覆盖文件");
    let cust_value: Value = serde_json::from_str(&std::fs::read_to_string(&cust).unwrap()).unwrap();
    assert_eq!(cust_value["dns"]["servers"][0]["server"], "1.1.1.1");

    // 其余片段与 shell 参考一致
    let dir = golden_dir("B");
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        if name == "cust_dns.json" || name == "dns.json" {
            continue;
        }
        assert_json_eq(&fx.generated(&name), &golden(&path), &name);
    }
    fx.cleanup();
}

#[test]
fn scenario_c_direct_only_outbounds() {
    let fx = Fixture::new("c");
    fx.write_config("cn_ip_route=ON\nskip_cert=OFF\nsniffer=ON\nipv6_redir=OFF\nipv6_support=OFF\nipv6_dns=ON\n");
    fx.install_config("config-c.json");
    fx.install_mock_core(&fixture("formatted-c.json"));

    let out = fx.run_modify();
    assert!(
        out.status.success(),
        "crash __modify 失败：stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );

    let dir = golden_dir("C");
    for entry in std::fs::read_dir(&dir).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_str().unwrap().to_string();
        assert_json_eq(&fx.generated(&name), &golden(&path), &name);
    }
    fx.cleanup();
}
