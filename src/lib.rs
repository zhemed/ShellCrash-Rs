//! ShellCrash-Rs：ShellCrash 的 Rust 重写版。
//!
//! 业务逻辑全部在本 crate；`shim/start.sh`、`shim/menu.sh` 只是兼容转发壳。

pub mod conf;
pub mod core;
pub mod ctx;
pub mod firewall;
pub mod geo;
pub mod logx;
pub mod net;
pub mod platform;
pub mod procx;
pub mod util;
pub mod version;

mod install;
mod menu;
mod service;
mod singbox;
mod status;
mod update;

pub use ctx::Ctx;

use crate::install::init_ctx;

/// 进程入口：分发命令行参数。
pub fn main_entry() -> i32 {
    let args: Vec<String> = std::env::args().collect();
    let argv0 = std::path::Path::new(args.first().map(String::as_str).unwrap_or("crash"))
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("crash")
        .to_string();
    let rest: Vec<String> = args.iter().skip(1).cloned().collect();

    // 兼容壳直连：start.sh / menu.sh
    if argv0 == "start.sh" {
        return service::dispatch(&rest);
    }
    if argv0 == "menu.sh" {
        return menu::dispatch(&rest);
    }

    match rest.first().map(String::as_str) {
        None => {
            let mut ctx = init_ctx();
            menu::main_menu(&mut ctx);
            0
        }
        Some("-s") => service::dispatch(&rest[1..]),
        Some("-i") => {
            let mut ctx = Ctx::bootstrap();
            install::init(&mut ctx);
            0
        }
        Some("-u") => {
            let ctx = init_ctx();
            install::uninstall_now(&ctx);
            0
        }
        Some("-h") | Some("--help") | Some("help") => {
            print_help();
            0
        }
        Some("-v") | Some("--version") | Some("version") => {
            println!("ShellCrash-Rs {}", env!("CARGO_PKG_VERSION"));
            0
        }
        Some("__svc-start-worker") => {
            let mut ctx = Ctx::bootstrap();
            service::start_worker(&mut ctx)
        }
        Some("__svc-afstart") => {
            let mut ctx = Ctx::bootstrap();
            service::afstart(&mut ctx)
        }
        Some("__svc-notify") => {
            let ctx = Ctx::bootstrap();
            service::notify_started(&ctx)
        }
        // 调试用：只做一次远端版本检查（验证更新源/网络，不进入菜单）
        Some("__update-check") => {
            let ctx = init_ctx();
            match update::checkupdate(&ctx) {
                Some(v) => {
                    println!(
                        "kernel_v={} versionsh={} geoip_v={}",
                        v.kernel_v, v.versionsh, v.geoip_v
                    );
                    0
                }
                None => 1,
            }
        }
        // 调试用：只打印防火墙命令计划，不执行
        Some("__fw-plan") => {
            let ctx = Ctx::bootstrap();
            let host = firewall::getlanip(&ctx);
            let mut probe = firewall::RealProbe;
            let plan = if rest.get(1).map(String::as_str) == Some("stop") {
                firewall::plan_stop(&ctx, &host, &mut probe)
            } else {
                firewall::plan_start(&ctx, &host, &mut probe)
            };
            for cmd in &plan.commands {
                println!("{cmd}");
            }
            for (msg, _) in &plan.warnings {
                eprintln!("WARN: {msg}");
            }
            0
        }
        // 调试/测试用：只重新生成启动配置片段，不检查内核、不联网
        Some("__modify") => {
            let mut ctx = init_ctx();
            let _ = crate::util::mkdir_p(&ctx.tmp_jsons_dir());
            if singbox::modify_json(&mut ctx) {
                0
            } else {
                1
            }
        }
        Some(other) => {
            println!("-----------------------------------------");
            println!("欢迎使用ShellCrash-Rs");
            println!("-----------------------------------------");
            println!(" -h 帮助列表");
            println!(" -u 卸载脚本（不询问，配置/订阅一并删除）");
            println!(" -i 初始化脚本");
            println!("-----------------------------------------");
            println!(" crash -s start\t启动服务");
            println!(" crash -s stop\t停止服务");
            println!("-----------------------------------------");
            println!("未知参数：{other}");
            println!("项目主页：github.com/zhemed/ShellCrash-Rs");
            println!("-----------------------------------------");
            1
        }
    }
}

fn print_help() {
    println!("ShellCrash-Rs {}", env!("CARGO_PKG_VERSION"));
    println!("用法：crash [参数]");
    println!();
    println!("  （无参数）        进入交互菜单");
    println!("  -s start|stop|restart  服务启停");
    println!("  -i               初始化安装目录与配置");
    println!("  -u               卸载 ShellCrash-Rs（不询问，配置/订阅一并删除）");
    println!("  -h, --help       显示帮助");
    println!("  -v, --version    显示版本");
    println!();
    println!("兼容入口：start.sh <start|stop|restart>、menu.sh");
    println!("项目主页：https://github.com/zhemed/ShellCrash-Rs");
}
