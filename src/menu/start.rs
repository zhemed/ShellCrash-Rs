//! 启动相关菜单动作（对应 menus/1_start.sh）。

use crate::ctx::Ctx;
use crate::menu::{corecfg, line};
use crate::procx;
use crate::service;
use crate::util;

fn startover() {
    println!("\u{1b}[32m服务已启动！\u{1b}[0m");
}

/// 启动服务（必要时引导导入配置）。
pub fn start_service(ctx: &mut Ctx) {
    start_core(ctx);
}

pub fn start_core(ctx: &mut Ctx) {
    let core_config = ctx.core_config();
    line();
    let has_config = util::file_size(&core_config) > 0
        || !ctx.get_str("Url").is_empty()
        || !ctx.get_str("Https").is_empty();
    if has_config {
        service::start(ctx);
        // 等待服务启动（最多15秒）
        let mut i = 1;
        while !procx::core_running() && i < 15 {
            util::sleep_secs(1);
            i += 1;
        }
        if procx::core_running() {
            startover();
        }
    } else {
        println!(
            "\u{1b}[31m没有找到{}配置文件，请先导入配置文件！\u{1b}[0m",
            ctx.crashcore()
        );
        corecfg::set_core_config(ctx);
    }
}
