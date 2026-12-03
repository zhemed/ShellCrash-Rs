//! 启动设置（对应 menus/4_setboot.sh）：开机自启、自启延时、平台启动钩子。

use std::path::Path;

use crate::ctx::Ctx;
use crate::menu::{errornum, line};
use crate::platform;
use crate::util;

/// 启动设置菜单。
pub fn setboot(ctx: &mut Ctx) {
    loop {
        let delay = match ctx.start_delay() {
            0 => "未设置".to_string(),
            n => format!("{n}秒"),
        };
        let auto_set = if platform::autostart_enabled(ctx) {
            "\u{1b}[33m禁止"
        } else {
            "\u{1b}[32m允许"
        };
        let bh_file = platform::boot_hook_get(ctx)
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "未检测到".to_string());
        line();
        println!("\u{1b}[30;47m欢迎使用启动设置菜单：\u{1b}[0m");
        line();
        println!(" 1 {auto_set}\u{1b}[0mShellCrash开机启动");
        println!(" 2 设置自启延时:\t\u{1b}[36m{delay}\u{1b}[0m\t————用于解决自启后服务受限");
        println!(" 3 平台启动钩子:\t\u{1b}[36m{bh_file}\u{1b}[0m\t————通用init平台可指定启动脚本");
        line();
        println!(" 0 \u{1b}[0m返回上级菜单\u{1b}[0m");
        let num = util::input("请输入对应数字 > ");
        line();
        match num.as_str() {
            "" | "0" => return,
            "1" => {
                if platform::autostart_enabled(ctx) {
                    disable_autostart(ctx);
                    println!("\u{1b}[33m已禁止ShellCrash开机启动！\u{1b}[0m");
                } else if allow_autostart(ctx) {
                    println!("\u{1b}[32m已设置ShellCrash开机启动！\u{1b}[0m");
                } else {
                    println!(
                        "\u{1b}[31m未能自动设置开机启动：未检测到 ShellCrash 启动钩子。\u{1b}[0m"
                    );
                    println!(
                        "\u{1b}[33m请让平台 init 调用 {}/start.sh start，或在本菜单第 3 项指定 boot_hook 文件。\u{1b}[0m",
                        ctx.crashdir.display()
                    );
                }
                util::sleep_secs(1);
            }
            "2" => {
                println!("\u{1b}[33m如果你的设备启动后可以正常使用，则无需设置！！\u{1b}[0m");
                println!("\u{1b}[36m推荐设置为30~120秒之间，请根据设备问题自行试验\u{1b}[0m");
                let sec = util::input("请输入启动延迟时间(0~300秒) > ");
                match sec.trim().parse::<u32>() {
                    Ok(n) if n <= 300 => {
                        ctx.set("start_delay", &n.to_string());
                        println!("\u{1b}[32m设置成功！\u{1b}[0m");
                    }
                    _ => {
                        println!("\u{1b}[31m输入有误，或超过300秒，请重新输入！\u{1b}[0m");
                    }
                }
                util::sleep_secs(1);
            }
            "3" => {
                println!("\u{1b}[36m当前启动钩子：{bh_file}\u{1b}[0m");
                println!(
                    "\u{1b}[33mShellCrash 会在该文件末尾维护受管启动块，平台 init 需执行到该文件。\u{1b}[0m"
                );
                let bh = util::input("输入 boot_hook 文件路径（0 清除，直接回车取消）> ");
                match bh.trim() {
                    "" => {}
                    "0" => {
                        ctx.unset("boot_hook");
                        println!("\u{1b}[32m已清除启动钩子配置！\u{1b}[0m");
                    }
                    path => {
                        let p = Path::new(path);
                        let parent_ok = p.parent().map(|d| d.exists()).unwrap_or(false);
                        if parent_ok {
                            ctx.set("boot_hook", path);
                            let writable = p.exists()
                                && p.metadata()
                                    .map(|m| !m.permissions().readonly())
                                    .unwrap_or(false);
                            if writable {
                                println!("\u{1b}[32m已设置启动钩子：{path}\u{1b}[0m");
                            } else {
                                println!(
                                    "\u{1b}[33m已设置，但文件不可写，只能检测不能写入！\u{1b}[0m"
                                );
                            }
                        } else {
                            println!("\u{1b}[31m目录不存在：{path}\u{1b}[0m");
                        }
                    }
                }
                util::sleep_secs(1);
            }
            _ => {
                errornum();
                util::sleep_secs(1);
                return;
            }
        }
    }
}

fn allow_autostart(ctx: &mut Ctx) -> bool {
    let ok = platform::boot_hook_detected(ctx) || platform::boot_hook_add(ctx);
    if ok {
        util::remove_dir_all(&ctx.dis_startup_file());
    }
    ok
}

fn disable_autostart(ctx: &mut Ctx) {
    platform::boot_hook_del(ctx);
    util::touch(&ctx.dis_startup_file());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn setboot_prompt_texts_exist() {
        // 仅确认模块可编译并引用平台函数
        let _ = platform::BOOT_HOOK_BEGIN;
    }
}
