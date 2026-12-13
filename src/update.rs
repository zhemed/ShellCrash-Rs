//! 远端资源更新：管理脚本、内核、数据库（对应 menus/9_upgrade.sh 的非交互部分）。

use std::path::Path;

use crate::core;
use crate::ctx::Ctx;
use crate::geo;
use crate::install;
use crate::net::{self, FetchOpts};
use crate::service;
use crate::util::{self, Cmd};
use crate::version::RemoteVersion;

/// 检查更新：拉取远端 `bin/version`。
pub fn checkupdate(ctx: &Ctx) -> Option<RemoteVersion> {
    print!("\u{1b}[32m正在检查更新！\u{1b}[0m\r");
    let _ = std::io::Write::flush(&mut std::io::stdout());
    let path = ctx.tmpdir.join("version_new");
    let _ = util::mkdir_p(&ctx.tmpdir);
    // 清单走分支：固定提交号会把已安装版本锁死在打包时的清单上。
    if net::get_branch(ctx, &path, "bin/version", &FetchOpts::quiet()) {
        let version = RemoteVersion::from_file(&path);
        util::remove_file(&path);
        if version.versionsh.is_empty() && version.kernel_v.is_empty() {
            println!("\u{1b}[31m检查更新失败！请检查网络或安装源后重试！\u{1b}[0m");
            util::sleep_secs(1);
            return None;
        }
        Some(version)
    } else {
        println!("\u{1b}[31m检查更新失败！请检查网络或安装源后重试！\u{1b}[0m");
        util::sleep_secs(1);
        None
    }
}

pub fn error_down() {
    println!("\u{1b}[33m请检查网络后重新下载！\u{1b}[0m");
    util::sleep_secs(1);
}

/// 下载并更新管理脚本（Rust 运行包）；成功后返回 true（调用方退出脚本）。
pub fn setscripts(ctx: &mut Ctx) -> bool {
    let pkg = ctx.tmpdir.join("ShellCrash-Rs.tar.gz");
    let _ = util::mkdir_p(&ctx.tmpdir);
    if !net::get_bin(ctx, &pkg, "ShellCrash-Rs.tar.gz", &FetchOpts::echo()) {
        println!("\u{1b}[33m文件下载失败！\u{1b}[0m");
        error_down();
        return false;
    }
    print_err_stop(ctx);
    println!("-----------------------------------------------");
    println!("开始解压文件！");

    // 先解压到临时目录，再覆盖到安装目录（运行中的二进制不能被直接覆盖）
    let staging = ctx.tmpdir.join("update_staging");
    util::remove_dir_all(&staging);
    if util::mkdir_p(&staging).is_err() {
        println!("\u{1b}[33m文件解压失败！\u{1b}[0m");
        error_down();
        return false;
    }
    let mut args = vec!["-zxf".to_string(), pkg.display().to_string()];
    if util::combined(&Cmd::new("tar", &["--help"])).contains("no-same-owner") {
        args.push("--no-same-owner".to_string());
    }
    args.push("-C".to_string());
    args.push(staging.display().to_string());
    if !util::status(&Cmd::from_parts("tar", args)) {
        println!("\u{1b}[33m文件解压失败！\u{1b}[0m");
        error_down();
        return false;
    }
    // 覆盖安装目录
    for entry in util::list_dir(&staging) {
        if let Some(name) = entry.file_name() {
            let target = ctx.crashdir.join(name);
            util::remove_file(&target);
            if util::rename(&entry, &target).is_err() {
                let _ = util::copy_file(&entry, &target);
            }
        }
    }
    util::remove_dir_all(&staging);
    util::remove_file(&pkg);
    for name in ["crash", "start.sh", "menu.sh"] {
        util::chmod_x(&ctx.crashdir.join(name));
    }

    // 用新二进制执行初始化
    let crash = ctx.crashdir.join("crash");
    let ok = if crash.exists() {
        std::process::Command::new(&crash)
            .arg("-i")
            .status()
            .map(|s| s.success())
            .unwrap_or(false)
    } else {
        false
    };
    if !ok {
        ctx.reload();
        install::init(ctx);
    }
    println!("\u{1b}[32m脚本更新成功！\u{1b}[0m");
    true
}

fn print_err_stop(ctx: &Ctx) {
    let mut ctx2 = ctx.clone();
    service::stop(&mut ctx2);
}

/// 更新内核。
pub fn getcore(ctx: &mut Ctx) -> bool {
    println!("-----------------------------------------------");
    println!("正在在线获取{}核心文件……", ctx.core_name());
    let result = core::core_webget(ctx);
    match result {
        core::CoreCheck::Ok => {
            println!("\u{1b}[32m{}核心下载成功！\u{1b}[0m", ctx.core_name());
            util::sleep_secs(1);
            true
        }
        core::CoreCheck::Download => {
            println!("\u{1b}[31m核心文件下载失败！\u{1b}[0m");
            error_down();
            false
        }
        core::CoreCheck::ExecFail => {
            println!(
                "\u{1b}[31m核心文件下载成功但校验失败！请检查内核文件是否匹配 arm64 架构\u{1b}[0m"
            );
            let _ = std::fs::remove_file(ctx.tmpdir.join("core_new"));
            let _ = std::fs::remove_file(ctx.tmpdir.join("core_new.tar.gz"));
            false
        }
    }
}

/// 下载数据库文件（cn ip / cn ipv6）。
pub fn getgeo(ctx: &mut Ctx, geotype: &str, geoname: &str, geo_version: &str) -> bool {
    println!("-----------------------------------------------");
    println!("正在从服务器获取数据库文件…………");
    let temp = ctx.tmpdir.join(geoname);
    let _ = util::mkdir_p(&ctx.tmpdir);
    if !net::get_bin(
        ctx,
        &temp,
        &format!("bin/geodata/{geotype}"),
        &FetchOpts::echo(),
    ) {
        println!("-----------------------------------------------");
        println!("\u{1b}[31m文件下载失败！\u{1b}[0m");
        error_down();
        return false;
    }
    if !geo::install_geo_file(ctx, &temp, geoname) {
        println!("文件解压失败！");
        util::remove_file(&temp);
        return false;
    }
    println!("-----------------------------------------------");
    println!("\u{1b}[32m{geotype}数据库文件下载成功！\u{1b}[0m");
    let geo_v = format!("{}_v", geotype.split('.').next().unwrap_or(geotype));
    ctx.set(&geo_v, geo_version);
    util::sleep_secs(1);
    true
}

/// 清理数据库文件（菜单项 3）。
pub fn clean_geo(ctx: &mut Ctx) {
    println!("-----------------------------------------------");
    println!(
        "\u{1b}[33m这将清理{}目录及/ruleset目录下所有数据库文件！\u{1b}[0m",
        ctx.crashdir.display()
    );
    println!("\u{1b}[36m清理后启动服务即可自动下载所需文件~\u{1b}[0m");
    println!("-----------------------------------------------");
    let res = util::input("确认清理？[1/0] > ");
    if res == "1" {
        geo::clean_geo(ctx);
        println!("\u{1b}[33m所有数据库文件均已清理！\u{1b}[0m");
        util::sleep_secs(1);
    }
}

/// 目录剩余空间（对应 dir_avail -h）。
pub fn dir_avail(path: &Path) -> String {
    let out = util::stdout(&Cmd::new("df", &["-h"]).arg(path.display().to_string()));
    match out {
        Some(text) => text
            .lines()
            .nth(1)
            .and_then(|l| l.split_whitespace().nth(3))
            .unwrap_or("未知")
            .to_string(),
        None => "未知".to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dir_avail_returns_text() {
        let v = dir_avail(Path::new("/"));
        assert!(!v.is_empty());
    }
}
