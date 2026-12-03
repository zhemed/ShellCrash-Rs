//! Geo/CN-IP 资源：数据库文件检查下载、ipset 规则集生成。
//!
//! 对应 scripts/starts/check_geo.sh、check_cnip.sh、menus/9_upgrade.sh 的数据库部分。

use std::path::Path;

use crate::ctx::Ctx;
use crate::logx;
use crate::net::{self, FetchOpts};
use crate::util::{self, Cmd};

/// 检查并下载 Geo 数据库文件：`name` 相对 `$BINDIR`，`remote` 为仓库内 bin/geodata 文件名。
pub fn check_geo(ctx: &mut Ctx, name: &str, remote: &str) -> bool {
    let _ = util::mkdir_p(&ctx.ruleset_dir());
    let target = ctx.bindir.join(name);
    let need = util::file_size(&target) <= 20;
    if !need {
        return true;
    }
    logx::log(
        ctx,
        &format!("未找到{}文件，正在下载！", base_name(name)),
        Some(33),
    );
    if !net::get_bin(ctx, &target, &remote_path(remote), &FetchOpts::quiet()) {
        let _ = std::fs::remove_file(&target);
        logx::log(
            ctx,
            &format!(
                "{}文件下载失败,已退出！请前往更新界面尝试手动下载！",
                base_name(name)
            ),
            Some(31),
        );
        return false;
    }
    let geo_v = format!("{}_v", remote.split('.').next().unwrap_or(remote));
    let today = util::today_compact();
    ctx.set(&geo_v, &today);
    true
}

fn remote_path(name: &str) -> String {
    format!("bin/geodata/{name}")
}

fn base_name(path: &str) -> String {
    path.rsplit('/').next().unwrap_or(path).to_string()
}

/// 生成 ipset restore 文本（CN-IP 列表）。
pub fn build_ipset_restore(
    set_name: &str,
    family: &str,
    hashsize: u32,
    maxelem: u32,
    list_text: &str,
) -> String {
    let mut out = format!(
        "create {set_name} hash:net family {family} hashsize {hashsize} maxelem {maxelem}\n"
    );
    for line in list_text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        out.push_str(&format!("add {set_name} {line}\n"));
    }
    out
}

fn restore_ipset(ctx: &Ctx, set_name: &str, content: &str) -> bool {
    let file = ctx.tmpdir.join(format!("{set_name}.ipset"));
    let _ = util::write(&file, content);
    let _ = util::status_quiet(&Cmd::new("ipset", &["destroy", set_name]));
    let ok = util::run_with_stdin(&Cmd::new("ipset", &["-!", "restore"]), &file);
    let _ = std::fs::remove_file(&file);
    ok
}

/// CN-IPV4 绕过（ipset: cn_ip）。
pub fn ck_cn_ipv4(ctx: &mut Ctx) {
    if !check_geo(ctx, "cn_ip.txt", "china_ip_list.txt") {
        return;
    }
    let list = util::read(&ctx.bindir.join("cn_ip.txt")).unwrap_or_default();
    let content = build_ipset_restore("cn_ip", "inet", 10240, 10240, &list);
    restore_ipset(ctx, "cn_ip", &content);
}

/// CN-IPV6 绕过（ipset: cn_ip6）。
pub fn ck_cn_ipv6(ctx: &mut Ctx) {
    if !check_geo(ctx, "cn_ipv6.txt", "china_ipv6_list.txt") {
        return;
    }
    let list = util::read(&ctx.bindir.join("cn_ipv6.txt")).unwrap_or_default();
    let content = build_ipset_restore("cn_ip6", "inet6", 5120, 5120, &list);
    restore_ipset(ctx, "cn_ip6", &content);
}

/// 启动前检查：CN-IP 绕过所需文件与 ipset。
pub fn prepare_cnip(ctx: &mut Ctx) {
    if !util::has_cmd("ipset") {
        return;
    }
    ck_cn_ipv4(ctx);
    if ctx.ipv6_redir() {
        ck_cn_ipv6(ctx);
    }
}

/// 判断某个规则集文件是否存在（大小 > 20 字节）。
pub fn geo_exists(ctx: &Ctx, name: &str) -> bool {
    util::file_size(&ctx.bindir.join(name)) > 20
}

/// 数据库清理（更新菜单里的“清理数据库文件”）。
pub fn clean_geo(ctx: &mut Ctx) {
    for file in ["cn_ip.txt", "cn_ipv6.txt", "geoip.db", "geosite.db"] {
        let _ = std::fs::remove_file(ctx.bindir.join(file));
    }
    for key in ["china_ip_list_v", "china_ipv6_list_v"] {
        ctx.unset(key);
    }
    util::clear_dir(&ctx.ruleset_dir());
}

/// 判断文件是否是规则集/数据库压缩包（升级逻辑用）。
pub fn needs_ruleset_dir(name: &str) -> bool {
    name.contains(".mrs") || name.contains(".srs") || name.contains(".tar.gz")
}

/// 把下载好的数据库文件归位到 `$BINDIR`（或 ruleset/）。
pub fn install_geo_file(ctx: &Ctx, temp: &Path, name: &str) -> bool {
    let mut target_dir = ctx.bindir.clone();
    if needs_ruleset_dir(name) {
        target_dir = ctx.bindir.join("ruleset");
    }
    let _ = util::mkdir_p(&target_dir);
    if name.ends_with(".tar.gz") {
        let mut args = vec!["-zxf".to_string(), temp.display().to_string()];
        if util::combined(&Cmd::new("tar", &["--help"])).contains("no-same-owner") {
            args.push("--no-same-owner".to_string());
        }
        args.push("-C".to_string());
        args.push(target_dir.display().to_string());
        return util::status(&Cmd::from_parts("tar", args));
    }
    util::rename(temp, &target_dir.join(name)).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ipset_content_format() {
        let list = "1.1.8.0/24\n# comment\n\n1.2.4.0/24\n";
        let text = build_ipset_restore("cn_ip", "inet", 10240, 10240, list);
        assert_eq!(
            text,
            "create cn_ip hash:net family inet hashsize 10240 maxelem 10240\nadd cn_ip 1.1.8.0/24\nadd cn_ip 1.2.4.0/24\n"
        );
    }

    #[test]
    fn path_helpers() {
        assert_eq!(
            remote_path("china_ip_list.txt"),
            "bin/geodata/china_ip_list.txt"
        );
        assert_eq!(base_name("ruleset/cn.srs"), "cn.srs");
        assert!(needs_ruleset_dir("cn.srs"));
        assert!(!needs_ruleset_dir("cn_ip.txt"));
    }
}
