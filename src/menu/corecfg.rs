//! 配置文件管理（对应 menus/6_core_config.sh）：在线获取、本地导入、自定义覆写、更新、还原、UA。

use crate::ctx::Ctx;
use crate::menu::{errornum, line, start};
use crate::procx;
use crate::service;
use crate::singbox;
use crate::util;

fn jsons_dir(ctx: &Ctx) -> std::path::PathBuf {
    ctx.jsons_dir()
}

/// 配置文件管理主菜单。
pub fn set_core_config(ctx: &mut Ctx) {
    loop {
        if ctx.get_str("rule_link").is_empty() {
            ctx.set("rule_link", "1");
        }
        if ctx.get_str("server_link").is_empty() {
            ctx.set("server_link", "1");
        }
        let config_path = ctx.core_config();
        line();
        println!("\u{1b}[30;47m ShellCrash配置文件管理\u{1b}[0m");
        line();
        println!(" 1 在线\u{1b}[33m获取配置文件\u{1b}[0m(完整配置直链)");
        println!(" 2 本地\u{1b}[33m上传完整配置文件\u{1b}[0m");
        println!(" 3 \u{1b}[32m自定义\u{1b}[0m配置文件");
        println!(" 4 \u{1b}[33m更新\u{1b}[0m配置文件");
        println!(" 5 \u{1b}[36m还原\u{1b}[0m配置文件");
        println!(
            " 6 自定义浏览器UA  \u{1b}[32m{}\u{1b}[0m",
            ctx.get_str("user_agent")
        );
        line();
        println!(" 0 返回上级菜单");
        let num = util::input("请输入对应数字 > ");
        match num.as_str() {
            "0" => return,
            "1" => {
                set_core_config_link(ctx);
            }
            "2" => {
                line();
                println!("\u{1b}[33m请将本地配置文件上传到/tmp目录并重命名为config.json\u{1b}[0m");
                println!("\u{1b}[32m之后重新运行本脚本即可自动弹出导入提示！\u{1b}[0m");
                return;
            }
            "3" => {
                let before = util::read(&ctx.cfg_path());
                override_menu(ctx);
                if procx::core_running() && util::read(&ctx.cfg_path()) != before {
                    service::restart_notice(ctx);
                }
            }
            "4" => {
                if ctx.get_str("Url").is_empty() && ctx.get_str("Https").is_empty() {
                    line();
                    println!("\u{1b}[31m没有找到你的配置文件/订阅链接！请先输入链接！\u{1b}[0m");
                    util::sleep_secs(1);
                } else {
                    line();
                    println!("\u{1b}[33m当前系统记录的链接为：\u{1b}[0m");
                    println!(
                        "\u{1b}[4;32m{}{}\u{1b}[0m",
                        ctx.get_str("Url"),
                        ctx.get_str("Https")
                    );
                    line();
                    let res = util::input("确认更新配置文件？[1/0] > ");
                    if res == "1" {
                        jump_core_config(ctx);
                        return;
                    }
                }
            }
            "5" => {
                let bak = config_path.with_extension("json.bak");
                if !bak.exists() {
                    line();
                    println!("\u{1b}[31m没有找到配置文件的备份！\u{1b}[0m");
                    continue;
                }
                line();
                let bak_lines = util::read(&bak).map(|t| t.lines().count()).unwrap_or(0);
                let cur_lines = util::read(&config_path)
                    .map(|t| t.lines().count())
                    .unwrap_or(0);
                println!(
                    "备份文件共有\u{1b}[32m{bak_lines}\u{1b}[0m行内容，当前文件共有\u{1b}[32m{cur_lines}\u{1b}[0m行内容"
                );
                let res = util::input("确认还原配置文件？此操作不可逆！[1/0] > ");
                if res == "1" {
                    let _ = util::rename(&bak, &config_path);
                    println!("----------------------------------------------");
                    println!("\u{1b}[32m配置文件已还原！请手动重启服务！\u{1b}[0m");
                    util::sleep_secs(1);
                    return;
                }
                println!("\u{1b}[31m操作已取消！返回上级菜单！\u{1b}[0m");
            }
            "6" => set_user_agent(ctx),
            _ => errornum(),
        }
    }
}

/// 自定义浏览器 UA。
fn set_user_agent(ctx: &mut Ctx) {
    line();
    println!("\u{1b}[36m如果无法正确获取配置文件时可以尝试使用\u{1b}[0m");
    println!(" 1 使用自动UA");
    println!(" 2 不使用UA");
    println!(
        " 3 使用自定义UA：\u{1b}[32m{}\u{1b}[0m",
        ctx.get_str("user_agent")
    );
    line();
    let num = util::input("请输入对应数字 > ");
    let mut changed = true;
    match num.as_str() {
        "0" => ctx.set("user_agent", ""),
        "1" => ctx.set("user_agent", "auto"),
        "2" => ctx.set("user_agent", "none"),
        "3" => {
            let text = util::input("请输入自定义UA(不要包含空格和特殊符号！) > ");
            if !text.trim().is_empty() {
                ctx.set("user_agent", text.trim());
            }
        }
        _ => {
            errornum();
            changed = false;
        }
    }
    let _ = changed;
}

/// 在线导入完整配置文件直链。
fn set_core_config_link(ctx: &mut Ctx) {
    loop {
        line();
        println!("\u{1b}[32m仅限导入完整的配置文件链接！！！\u{1b}[0m");
        line();
        println!(
            "注意：\u{1b}[31m此功能不兼容“跳过证书验证”功能，部分老旧\n设备可能出现x509报错导致节点不通\u{1b}[0m"
        );
        println!("仅支持完整配置直链，不提供订阅转换服务");
        line();
        println!("\u{1b}[33m0 返回上级菜单\u{1b}[0m");
        line();
        let raw = util::input("请输入完整链接 > ");
        // 删除恶心的超链接内容：`url (text)` -> `url`
        let link = match raw.find(" (") {
            Some(idx) => raw[..idx].to_string(),
            None => raw.clone(),
        };
        let link = link.replace('&', "\\&");
        if link == "0" {
            return;
        }
        let valid = raw.to_ascii_lowercase().contains("tp") && raw.contains("://");
        if !link.is_empty() && valid {
            line();
            println!("请检查输入的链接是否正确：");
            println!("\u{1b}[4;32m{}\u{1b}[0m", link.replace("\\&", "&"));
            let res = util::input("确认导入配置文件？原配置文件将被备份![1/0] > ");
            if res == "1" {
                ctx.set("Https", &link.replace("\\&", "&"));
                ctx.set("Url", "");
                jump_core_config(ctx);
                return;
            }
        } else {
            line();
            println!("\u{1b}[31m请输入正确的配置文件链接地址！！！\u{1b}[0m");
            println!("\u{1b}[33m仅支持http、https、ftp以及ftps链接！\u{1b}[0m");
            util::sleep_secs(1);
        }
    }
}

/// 下载配置并询问是否启动。
fn jump_core_config(ctx: &mut Ctx) {
    if !singbox::get_core_config(ctx) {
        return;
    }
    let res = util::input("是否启动服务以使配置文件生效？(1/0) > ");
    if res == "1" {
        start::start_core(ctx);
    }
}

/// 自定义配置文件覆写（override）。
fn override_menu(ctx: &mut Ctx) {
    loop {
        if ctx.get_str("rule_link").is_empty() {
            ctx.set("rule_link", "1");
        }
        if ctx.get_str("server_link").is_empty() {
            ctx.set("server_link", "1");
        }
        line();
        println!("\u{1b}[30;47m 欢迎使用配置文件覆写功能！\u{1b}[0m");
        line();
        println!(" 1 自定义\u{1b}[32m端口及秘钥\u{1b}[0m");
        println!(" 5 \u{1b}[32m自定义\u{1b}[0m高级功能");
        if ctx.get_str("disoverride") != "1" {
            println!(" 9 \u{1b}[33m禁用\u{1b}[0m配置文件覆写");
        }
        line();
        println!(" 0 返回上级菜单");
        let num = util::input("请输入对应数字 > ");
        match num.as_str() {
            "0" => return,
            "1" => {
                if procx::core_running() {
                    line();
                    println!("\u{1b}[33m检测到服务正在运行，需要先停止服务！\u{1b}[0m");
                    let res = util::input("是否停止服务？(1/0) > ");
                    if res == "1" {
                        service::stop(ctx);
                        crate::menu::settings::set_adv_config(ctx);
                    }
                } else {
                    crate::menu::settings::set_adv_config(ctx);
                }
            }
            "5" => {
                set_singbox_adv(ctx);
                util::sleep_secs(3);
            }
            "9" => {
                line();
                println!(
                    "\u{1b}[33m此功能可能会导致严重问题！启用后脚本中大部分功能都将禁用！！！\u{1b}[0m"
                );
                println!(
                    "如果你不是非常了解{}的运行机制，切勿开启！\u{1b}[0m",
                    ctx.crashcore()
                );
                println!(
                    "\u{1b}[33m继续后如出现任何问题，请务必自行解决，一切提问恕不受理！\u{1b}[0m"
                );
                line();
                util::sleep_secs(2);
                let res = util::input("我确认遇到问题可以自行解决[1/0] > ");
                if res == "1" {
                    ctx.set("disoverride", "1");
                    line();
                    println!("\u{1b}[32m设置成功！\u{1b}[0m");
                }
            }
            _ => errornum(),
        }
    }
}

/// 高级自定义配置说明（set_singbox_adv）。
fn set_singbox_adv(ctx: &Ctx) {
    println!("-----------------------------------------------");
    println!("支持覆盖脚本设置的模块有：\u{1b}[0m");
    println!("\u{1b}[36mlog dns ntp certificate experimental\u{1b}[0m");
    println!("支持与内置功能合并(但不可冲突)的模块有：\u{1b}[0m");
    println!("\u{1b}[36mendpoints inbounds outbounds providers route services\u{1b}[0m");
    println!(
        "将相应json文件放入\u{1b}[33m{}\u{1b}[0m目录后即可在启动时自动加载",
        jsons_dir(ctx).display()
    );
    println!("-----------------------------------------------");
}

#[cfg(test)]
mod tests {
    #[test]
    fn module_compiles() {
        assert_eq!("jsons", "jsons");
    }
}
