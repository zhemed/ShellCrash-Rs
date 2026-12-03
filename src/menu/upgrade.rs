//! 更新与支持（对应 menus/9_upgrade.sh）：更新管理脚本、内核、数据库，卸载，鸣谢。

use crate::ctx::Ctx;
use crate::menu::{errornum, line, uninstall};
use crate::update::{self, dir_avail};
use crate::util;
use crate::version::RemoteVersion;

/// 更新菜单。
pub fn upgrade_menu(ctx: &mut Ctx) {
    let mut remote: Option<RemoteVersion> = None;
    loop {
        if remote.is_none() {
            remote = update::checkupdate(ctx);
        }
        let core_v = if ctx.core_v().is_empty() {
            ctx.crashcore()
        } else {
            ctx.core_v()
        };
        let core_v_new = remote
            .as_ref()
            .map(|r| r.singbox_v.clone())
            .unwrap_or_default();
        let versionsh_l = ctx.version_sh();
        let version_new = remote
            .as_ref()
            .map(|r| r.versionsh.clone())
            .unwrap_or_default();
        let geo_v = remote
            .as_ref()
            .map(|r| r.geoip_v.clone())
            .unwrap_or_default();

        line();
        println!("\u{1b}[30;47m欢迎使用更新功能：\u{1b}[0m");
        line();
        println!(
            "当前目录(\u{1b}[32m{}\u{1b}[0m)剩余空间：\u{1b}[36m{}\u{1b}[0m",
            ctx.crashdir.display(),
            dir_avail(&ctx.crashdir)
        );
        line();
        println!(
            " 1 更新\u{1b}[36m管理脚本    \u{1b}[33m{versionsh_l}\u{1b}[0m > \u{1b}[32m{version_new}\u{1b}[0m"
        );
        println!(
            " 2 \u{1b}[33m更新内核文件    \u{1b}[33m{core_v}\u{1b}[0m > \u{1b}[32m{core_v_new}\u{1b}[0m"
        );
        println!(" 3 更新\u{1b}[32m数据库文件\u{1b}[0m\t> \u{1b}[32m{geo_v}\u{1b}[0m");
        line();
        println!(" 4 \u{1b}[31m卸载ShellCrash\u{1b}[0m");
        line();
        println!(" 99 \u{1b}[36m鸣谢！\u{1b}[0m");
        line();
        println!(" 0 返回上级菜单");
        line();
        let num = util::input("请输入对应数字 > ");
        match num.as_str() {
            "" | "0" => return,
            "1" => {
                let remote_versionsh = version_new.clone();
                setscripts(ctx, &versionsh_l, &remote_versionsh);
                // 脚本更新成功后进程退出（与原脚本一致）
                return;
            }
            "2" => {
                let target = core_v_new.clone();
                setcore(ctx, &target);
            }
            "3" => setgeo(ctx, &geo_v),
            "4" => uninstall(ctx),
            "99" => {
                line();
                println!(
                    "感谢：\u{1b}[32msing-box项目 \u{1b}[0m作者\u{1b}[36m SagerNet\u{1b}[0m 项目地址：\u{1b}[32mhttps://github.com/SagerNet/sing-box\u{1b}[0m"
                );
                line();
                println!("\u{1b}[36m特别感谢：\u{1b}[0m所有帮助及赞助过此项目的同仁们！\u{1b}[36m\u{1b}[0m");
                line();
                util::sleep_secs(2);
            }
            _ => {
                errornum();
                util::sleep_secs(1);
                return;
            }
        }
    }
}

fn setscripts(ctx: &mut Ctx, current: &str, new: &str) {
    line();
    println!("当前脚本版本为：\u{1b}[33m {current} \u{1b}[0m");
    println!("最新脚本版本为：\u{1b}[32m {new} \u{1b}[0m");
    println!("注意更新时会停止服务！");
    line();
    let res = util::input("是否更新脚本？[1/0] > ");
    if res == "1" && update::setscripts(ctx) {
        line();
        println!("\u{1b}[32m管理脚本更新成功!\u{1b}[0m");
        line();
        std::process::exit(0);
    }
}

/// 内核选择/更新（setcore）。
fn setcore(ctx: &mut Ctx, target_version: &str) {
    ctx.set("crashcore", "singbox");
    if ctx.get_str("cpucore").is_empty() {
        crate::core::check_cpucore(ctx);
    }
    let current = if ctx.core_v().is_empty() {
        "未知".to_string()
    } else {
        ctx.core_v()
    };
    line();
    println!(
        "当前内核：\u{1b}[42;30m {} \u{1b}[47;30m{}\u{1b}[0m",
        ctx.crashcore(),
        current
    );
    println!(
        "当前系统处理器架构：\u{1b}[32m {} \u{1b}[0m",
        ctx.get_or("cpucore", "arm64")
    );
    line();
    println!(" 1 \u{1b}[32m更新官方内核\u{1b}[0m\t> \u{1b}[32m{target_version}\u{1b}[0m");
    line();
    println!(" 0 返回上级菜单");
    let num = util::input("请输入对应数字 > ");
    match num.as_str() {
        "1" => {
            update::getcore(ctx);
        }
        "" | "0" => {}
        _ => {
            errornum();
            util::sleep_secs(1);
        }
    }
}

/// 数据库更新（setgeo）。
fn setgeo(ctx: &mut Ctx, geo_version: &str) {
    loop {
        ctx.reload();
        line();
        println!("\u{1b}[36m请选择需要更新的Geo数据库文件：\u{1b}[0m");
        println!(
            "在线数据库最新版本（本项目自托管，随仓库更新）：\u{1b}[32m{geo_version}\u{1b}[0m"
        );
        line();
        println!(
            " 1 CN-IP绕过文件(约0.1mb)\t\u{1b}[33m{}\u{1b}[0m",
            ctx.get_str("china_ip_list_v")
        );
        println!(
            " 2 CN-IPV6绕过文件(约30kb)\t\u{1b}[33m{}\u{1b}[0m",
            ctx.get_str("china_ipv6_list_v")
        );
        line();
        println!(" 3 \u{1b}[31m清理数据库文件\u{1b}[0m");
        println!(" 0 返回上级菜单");
        line();
        let num = util::input("请输入对应数字 > ");
        match num.as_str() {
            "" | "0" => return,
            "1" => {
                update::getgeo(ctx, "china_ip_list.txt", "cn_ip.txt", geo_version);
            }
            "2" => {
                update::getgeo(ctx, "china_ipv6_list.txt", "cn_ipv6.txt", geo_version);
            }
            "3" => update::clean_geo(ctx),
            _ => {
                errornum();
                util::sleep_secs(1);
                return;
            }
        }
    }
}
