//! 运行上下文：安装目录、配置（ShellCrash.cfg）、运行参数（command.env）、资产提交号。

use std::path::PathBuf;

use crate::conf::Conf;
use crate::util;

/// 运行目录默认值。
pub const DEFAULT_TMPDIR: &str = "/tmp/ShellCrash";
/// 默认更新源（本项目自建 zrco 镜像的 main 分支）。
pub const DEFAULT_UPDATE_URL: &str = "https://zrco.cc/gh/zhemed/ShellCrash-Rs/main";
/// 默认安装目录。
pub const DEFAULT_CRASHDIR: &str = "/usr/share/ShellCrash";

pub const CFG_NAME: &str = "ShellCrash.cfg";
pub const ENV_NAME: &str = "command.env";
pub const ASSETS_NAME: &str = "assets.conf";

/// 全局运行上下文（等价原脚本里到处 source 的全局变量）。
#[derive(Debug, Clone)]
pub struct Ctx {
    pub crashdir: PathBuf,
    pub cfg: Conf,
    pub env: Conf,
    pub assets: Conf,
    pub tmpdir: PathBuf,
    pub bindir: PathBuf,
}

impl Ctx {
    /// 根据环境变量/可执行文件位置确定安装目录并加载配置（不自动初始化）。
    pub fn bootstrap() -> Self {
        let crashdir = detect_crashdir();
        let cfg = Conf::load(&crashdir.join("configs").join(CFG_NAME));
        let env = Conf::load(&crashdir.join("configs").join(ENV_NAME));
        let assets = Conf::load(&crashdir.join(ASSETS_NAME));
        let tmpdir = env
            .get("TMPDIR")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(DEFAULT_TMPDIR));
        let bindir = env
            .get("BINDIR")
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| crashdir.clone());
        Ctx {
            crashdir,
            cfg,
            env,
            assets,
            tmpdir,
            bindir,
        }
    }

    /// 重新读取磁盘配置（菜单子流程修改后调用）。
    pub fn reload(&mut self) {
        self.cfg = Conf::load(&self.cfg_path());
        self.env = Conf::load(&self.cmd_env_path());
        self.assets = Conf::load(&self.assets_path());
        if let Some(t) = self.env.get("TMPDIR").filter(|s| !s.is_empty()) {
            self.tmpdir = PathBuf::from(t);
        }
        if let Some(b) = self.env.get("BINDIR").filter(|s| !s.is_empty()) {
            self.bindir = PathBuf::from(b);
        }
    }

    // ---------- 路径 ----------

    pub fn cfg_path(&self) -> PathBuf {
        self.crashdir.join("configs").join(CFG_NAME)
    }

    pub fn cmd_env_path(&self) -> PathBuf {
        self.crashdir.join("configs").join(ENV_NAME)
    }

    pub fn assets_path(&self) -> PathBuf {
        self.crashdir.join(ASSETS_NAME)
    }

    pub fn configs_dir(&self) -> PathBuf {
        self.crashdir.join("configs")
    }

    pub fn jsons_dir(&self) -> PathBuf {
        self.crashdir.join("jsons")
    }

    pub fn ruleset_dir(&self) -> PathBuf {
        self.crashdir.join("ruleset")
    }

    pub fn version_file(&self) -> PathBuf {
        self.crashdir.join("version")
    }

    pub fn core_config(&self) -> PathBuf {
        self.jsons_dir().join("config.json")
    }

    pub fn core_bin(&self) -> PathBuf {
        self.tmpdir.join("CrashCore")
    }

    pub fn log_file(&self) -> PathBuf {
        self.tmpdir.join("ShellCrash.log")
    }

    pub fn pid_file(&self) -> PathBuf {
        self.tmpdir.join("shellcrash.pid")
    }

    pub fn start_time_file(&self) -> PathBuf {
        self.tmpdir.join("crash_start_time")
    }

    pub fn start_error_file(&self) -> PathBuf {
        self.crashdir.join(".start_error")
    }

    pub fn dis_startup_file(&self) -> PathBuf {
        self.crashdir.join(".dis_startup")
    }

    pub fn tmp_jsons_dir(&self) -> PathBuf {
        self.tmpdir.join("jsons")
    }

    /// 本机版本号（安装包里的 version 文件）。
    pub fn local_version(&self) -> String {
        let v = util::read_trim(&self.version_file());
        if v.is_empty() {
            env!("CARGO_PKG_VERSION").to_string()
        } else {
            v
        }
    }

    // ---------- 配置读写 ----------

    pub fn get_str(&self, key: &str) -> &str {
        self.cfg.get_str(key)
    }

    pub fn get_or<'a>(&'a self, key: &str, default: &'a str) -> &'a str {
        self.cfg.get_or(key, default)
    }

    pub fn is_on(&self, key: &str) -> bool {
        self.cfg.get_str(key) == "ON"
    }

    pub fn is_off(&self, key: &str) -> bool {
        self.cfg.get_str(key) == "OFF"
    }

    pub fn set(&mut self, key: &str, value: &str) {
        self.cfg.set(key, value);
        let _ = self.cfg.save();
    }

    pub fn unset(&mut self, key: &str) {
        self.cfg.unset(key);
        let _ = self.cfg.save();
    }

    pub fn set_env(&mut self, key: &str, value: &str) {
        self.env.set(key, value);
        let _ = self.env.save();
    }

    pub fn save_cfg(&self) {
        let _ = self.cfg.save();
    }

    /// 写入 `$CRASHDIR/version`（管理脚本版本）。
    pub fn write_local_version(&self, value: &str) {
        let _ = util::write(&self.version_file(), &format!("{value}\n"));
    }

    // ---------- 数值/计算项（对应 get_config.sh 的默认值） ----------

    pub fn u16_or(&self, key: &str, default: u16) -> u16 {
        self.cfg
            .get(key)
            .and_then(|v| v.trim().parse::<u16>().ok())
            .filter(|p| *p > 0)
            .unwrap_or(default)
    }

    pub fn u32_or(&self, key: &str, default: u32) -> u32 {
        self.cfg
            .get(key)
            .and_then(|v| v.trim().parse::<u32>().ok())
            .unwrap_or(default)
    }

    pub fn mix_port(&self) -> u16 {
        self.u16_or("mix_port", 7890)
    }

    pub fn redir_port(&self) -> u16 {
        self.u16_or("redir_port", 7892)
    }

    pub fn tproxy_port(&self) -> u16 {
        self.u16_or("tproxy_port", 7893)
    }

    pub fn dns_port(&self) -> u16 {
        self.u16_or("dns_port", 1053)
    }

    pub fn dns_redir_port(&self) -> u16 {
        self.u16_or("dns_redir_port", self.dns_port())
    }

    pub fn fwmark(&self) -> u32 {
        self.u32_or("fwmark", self.redir_port() as u32)
    }

    /// Tproxy 防回环 mark = fwmark + 2。
    pub fn routing_mark(&self) -> u32 {
        self.fwmark() + 2
    }

    pub fn table(&self) -> u32 {
        self.u32_or("table", 100)
    }

    pub fn ipv6_redir(&self) -> bool {
        self.is_on("ipv6_redir")
    }

    pub fn ipv6_dns(&self) -> bool {
        !self.is_off("ipv6_dns")
    }

    pub fn sniffer(&self) -> bool {
        if let Some(v) = self.cfg.get("sniffer") {
            !v.is_empty() && v != "OFF"
        } else {
            // 默认开启：CrashCore-Rs 与官方 sing-box 均支持 sniff
            true
        }
    }

    /// 内核类型：`crashcore`（CrashCore-Rs）或 `singbox`（官方 Go 内核）。
    pub fn core_flavor(&self) -> String {
        self.get_or("core_flavor", "crashcore").to_string()
    }

    /// 当前是否为 CrashCore-Rs（IPv4-only 的 Rust 内核）。
    pub fn rust_kernel(&self) -> bool {
        self.core_flavor() == "crashcore"
    }

    pub fn crashcore(&self) -> String {
        let v = self.get_str("crashcore").trim().to_string();
        if v.is_empty() {
            "crashcore".to_string()
        } else {
            v
        }
    }

    /// 内核展示名（菜单/日志用）。
    pub fn core_name(&self) -> String {
        if self.rust_kernel() {
            "CrashCore-Rs".to_string()
        } else {
            "sing-box".to_string()
        }
    }

    pub fn dns_mod(&self) -> String {
        let v = self.get_str("dns_mod").trim().to_string();
        if v.is_empty() {
            "mix".to_string()
        } else {
            v
        }
    }

    pub fn redir_mod(&self) -> String {
        let v = self.get_str("redir_mod").trim().to_string();
        if v.is_empty() {
            "Tproxy模式".to_string()
        } else {
            v
        }
    }

    pub fn macfilter_type(&self) -> String {
        let v = self.get_str("macfilter_type").trim().to_string();
        if v.is_empty() {
            "黑名单".to_string()
        } else {
            v
        }
    }

    pub fn common_ports_on(&self) -> bool {
        let v = self.get_str("common_ports");
        if v.is_empty() {
            true
        } else {
            v == "ON"
        }
    }

    pub fn multiport(&self) -> String {
        let v = self.get_str("multiport").trim().to_string();
        if v.is_empty() {
            "22,80,443,8080,8443".to_string()
        } else {
            v
        }
    }

    pub fn skip_cert(&self) -> bool {
        self.get_str("skip_cert") != "OFF"
    }

    pub fn hosts_opt(&self) -> bool {
        self.get_str("hosts_opt") != "OFF"
    }

    pub fn dns_protect(&self) -> bool {
        self.get_str("dns_protect") != "OFF"
    }

    pub fn start_delay(&self) -> u64 {
        self.cfg
            .get("start_delay")
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(0)
    }

    pub fn disoverride(&self) -> bool {
        self.get_str("disoverride") == "1"
    }

    pub fn authentication(&self) -> String {
        self.get_str("authentication").trim().to_string()
    }

    pub fn dns_nameserver(&self) -> String {
        let v = self.get_str("dns_nameserver").trim();
        if !v.is_empty() {
            return v.to_string();
        }
        if local_dns_listening() {
            "127.0.0.1".to_string()
        } else {
            "223.5.5.5, 1.2.4.8".to_string()
        }
    }

    pub fn dns_fallback(&self) -> String {
        let v = self.get_str("dns_fallback").trim();
        if !v.is_empty() {
            return v.to_string();
        }
        "1.1.1.1, 8.8.8.8".to_string()
    }

    pub fn dns_resolver(&self) -> String {
        let v = self.get_str("dns_resolver").trim();
        if !v.is_empty() {
            return v.to_string();
        }
        "223.5.5.5, 2400:3200::1".to_string()
    }

    pub fn update_url(&self) -> String {
        let v = self.get_str("update_url").trim();
        if v.is_empty() {
            DEFAULT_UPDATE_URL.to_string()
        } else {
            v.trim_end_matches('/').to_string()
        }
    }

    /// 仓库基地址：由更新源去掉末尾分支名推导（兼容 GitHub 直连与镜像）。
    pub fn repo_base_url(&self) -> String {
        let u = self.update_url();
        match u.rfind('/') {
            Some(idx) if idx > 8 => u[..idx].to_string(),
            _ => "https://raw.githubusercontent.com/zhemed/ShellCrash-Rs".to_string(),
        }
    }

    /// 打包时注入的资产固定提交号；为空时回退到分支地址。
    ///
    /// 只用于数据库/规则集（`bin/geodata/`）：版本清单与内核走分支，
    /// 否则已安装的旧版本会被锁在打包时的快照上，发现不了新发布。
    pub fn core_assets_commit(&self) -> String {
        self.assets
            .get("core_assets_commit")
            .unwrap_or("")
            .trim()
            .to_string()
    }

    /// 内核启动命令（来自 command.env 的 COMMAND，缺失时用默认值）。
    pub fn core_command(&self) -> String {
        let v = self.env.get_str("COMMAND").trim();
        if !v.is_empty() {
            return v.to_string();
        }
        format!(
            "{}/CrashCore run -D {} -C {}/jsons",
            self.tmpdir.display(),
            self.bindir.display(),
            self.tmpdir.display()
        )
    }

    /// 内核启动命令展开后的 argv。
    pub fn core_command_argv(&self) -> Vec<String> {
        let mut vars = std::collections::BTreeMap::new();
        vars.insert("TMPDIR".to_string(), self.tmpdir.display().to_string());
        vars.insert("BINDIR".to_string(), self.bindir.display().to_string());
        vars.insert("CRASHDIR".to_string(), self.crashdir.display().to_string());
        let expanded = crate::conf::expand_vars(&self.core_command(), &vars);
        util::split_command(&expanded)
    }

    /// 管理脚本版本（ShellCrash.cfg 里记录的 versionsh_l）。
    pub fn version_sh(&self) -> String {
        let v = self.get_str("versionsh_l").trim();
        if v.is_empty() {
            self.local_version()
        } else {
            v.to_string()
        }
    }

    /// 内核版本（配置里的 core_v）。
    pub fn core_v(&self) -> String {
        self.get_str("core_v").trim().to_string()
    }
}

fn detect_crashdir() -> PathBuf {
    if let Ok(v) = std::env::var("CRASHDIR") {
        if !v.trim().is_empty() {
            return PathBuf::from(v.trim());
        }
    }
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|p| p.to_path_buf()))
    {
        return dir;
    }
    PathBuf::from(DEFAULT_CRASHDIR)
}

/// 本机是否已有进程监听 127.0.0.1:53（对应原脚本 netstat 判断）。
fn local_dns_listening() -> bool {
    if !util::has_cmd("netstat") {
        return false;
    }
    let out = util::stdout(&util::Cmd::new("netstat", &["-ntlup"]));
    match out {
        Some(text) => text
            .lines()
            .any(|l| l.contains("127.0.0.1:53") || l.contains("0.0.0.0:53")),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_ctx() -> Ctx {
        let mut cfg = Conf::parse("redir_port=7892\n");
        cfg.set_path("/nonexistent/ShellCrash.cfg");
        let env = Conf::parse("TMPDIR=/tmp/test-sc\nBINDIR=/opt/sc\n");
        Ctx {
            crashdir: PathBuf::from("/opt/sc"),
            cfg,
            env,
            assets: Conf::parse("core_assets_commit=abc123\n"),
            tmpdir: PathBuf::from("/tmp/test-sc"),
            bindir: PathBuf::from("/opt/sc"),
        }
    }

    #[test]
    fn computed_defaults() {
        let ctx = test_ctx();
        assert_eq!(ctx.mix_port(), 7890);
        assert_eq!(ctx.redir_port(), 7892);
        assert_eq!(ctx.tproxy_port(), 7893);
        assert_eq!(ctx.dns_port(), 1053);
        assert_eq!(ctx.fwmark(), 7892);
        assert_eq!(ctx.routing_mark(), 7894);
        assert_eq!(ctx.table(), 100);
        assert_eq!(ctx.dns_redir_port(), 1053);
        assert_eq!(ctx.core_assets_commit(), "abc123");
        assert_eq!(ctx.crashcore(), "crashcore");
        assert_eq!(ctx.core_name(), "CrashCore-Rs");
        assert_eq!(ctx.dns_mod(), "mix");
        assert_eq!(ctx.redir_mod(), "Tproxy模式");
        assert!(ctx.common_ports_on());
        assert_eq!(ctx.multiport(), "22,80,443,8080,8443");
        assert!(!ctx.disoverride());
    }

    #[test]
    fn repo_base_url_derivation() {
        let mut ctx = test_ctx();
        ctx.cfg
            .set("update_url", "https://zrco.cc/gh/zhemed/ShellCrash/main");
        assert_eq!(ctx.repo_base_url(), "https://zrco.cc/gh/zhemed/ShellCrash");
        ctx.cfg.set(
            "update_url",
            "https://raw.githubusercontent.com/zhemed/ShellCrash/main",
        );
        assert_eq!(
            ctx.repo_base_url(),
            "https://raw.githubusercontent.com/zhemed/ShellCrash"
        );
    }

    #[test]
    fn command_argv_expansion() {
        let mut ctx = test_ctx();
        ctx.env.set(
            "COMMAND",
            "$TMPDIR/CrashCore run -D $BINDIR -C $TMPDIR/jsons",
        );
        assert_eq!(
            ctx.core_command_argv(),
            vec![
                "/tmp/test-sc/CrashCore",
                "run",
                "-D",
                "/opt/sc",
                "-C",
                "/tmp/test-sc/jsons"
            ]
        );
    }
}
