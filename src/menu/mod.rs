//! 交互菜单：主菜单、状态展示、/tmp 内核与配置导入提示。

pub mod boot;
pub mod corecfg;
pub mod settings;
pub mod start;
pub mod upgrade;

pub use crate::install::uninstall;

use std::path::Path;

use crate::core;
use crate::ctx::Ctx;
use crate::install::init_ctx;
use crate::platform;
use crate::procx;
use crate::service;
use crate::status;
use crate::util;

/// 分隔线。
pub fn line() {
    println!("-----------------------------------------------");
}

/// 输入错误提示。
pub fn errornum() {
    line();
    println!("\u{1b}[31m请输入正确的字母或数字！\u{1b}[0m");
}

/// `menu.sh` 兼容入口分发。
pub fn dispatch(args: &[String]) -> i32 {
    match args.first().map(String::as_str) {
        None | Some("") => {
            let mut ctx = init_ctx();
            main_menu(&mut ctx);
            0
        }
        Some("-s") => service::dispatch(&args[1..]),
        Some("-i") => {
            let mut ctx = Ctx::bootstrap();
            crate::install::init(&mut ctx);
            0
        }
        Some("-u") => {
            let ctx = init_ctx();
            uninstall(&ctx);
            0
        }
        Some(_) => {
            println!("-----------------------------------------");
            println!("欢迎使用ShellCrash-Rs");
            println!("-----------------------------------------");
            println!(" -h 帮助列表");
            println!(" -u 卸载脚本");
            println!(" -i 初始化脚本");
            println!("-----------------------------------------");
            println!(" crash -s start\t启动服务");
            println!(" crash -s stop\t停止服务");
            println!("-----------------------------------------");
            println!("项目主页：github.com/zhemed/ShellCrash-Rs");
            println!("-----------------------------------------");
            0
        }
    }
}

/// 主菜单。
pub fn main_menu(ctx: &mut Ctx) {
    loop {
        ckstatus(ctx);
        line();
        println!(" 1 \u{1b}[32m启动/重启服务\u{1b}[0m");
        println!(" 2 \u{1b}[36m功能设置\u{1b}[0m");
        println!(" 3 \u{1b}[31m停止服务\u{1b}[0m");
        println!(" 4 \u{1b}[33m启动设置\u{1b}[0m");
        println!(" 5 管理\u{1b}[36m配置文件\u{1b}[0m");
        println!(" 6 \u{1b}[32m更新与支持\u{1b}[0m");
        line();
        println!(" 0 \u{1b}[0m退出脚本\u{1b}[0m");
        let num = util::input("请输入对应数字 > ");
        match num.as_str() {
            "0" => return,
            "1" => {
                start::start_service(ctx);
                return;
            }
            "2" => {
                let before = util::read(&ctx.cfg_path());
                settings::settings(ctx);
                if procx::core_running() && util::read(&ctx.cfg_path()) != before {
                    service::restart_notice(ctx);
                }
            }
            "3" => {
                service::stop(ctx);
                util::sleep_secs(1);
                line();
                println!("\u{1b}[31mSingBox服务已停止！\u{1b}[0m");
            }
            "4" => boot::setboot(ctx),
            "5" => corecfg::set_core_config(ctx),
            "6" => {
                let before = util::read(&ctx.cfg_path());
                upgrade::upgrade_menu(ctx);
                if procx::core_running() && util::read(&ctx.cfg_path()) != before {
                    service::restart_notice(ctx);
                }
            }
            _ => {
                errornum();
                return;
            }
        }
    }
}

/// 启动前状态检查与展示（对应 menu.sh 的 ckstatus）。
fn ckstatus(ctx: &mut Ctx) {
    let versionsh = ctx.version_sh();
    let redir_mod = ctx.redir_mod();
    let _host = status::detect_host(ctx);

    let auto = if platform::autostart_enabled(ctx) {
        "\u{1b}[32m已设置开机启动！\u{1b}[0m".to_string()
    } else {
        "\u{1b}[31m未设置开机启动！\u{1b}[0m".to_string()
    };

    let pid = procx::core_last_pid();
    let mut run_status = None;
    let run = if pid.is_some() {
        run_status = Some(status::running_status(ctx));
        format!("\u{1b}[32m正在运行（{redir_mod}）\u{1b}[0m")
    } else {
        check_port_conflicts(ctx);
        format!("\u{1b}[31m没有运行（{redir_mod}）\u{1b}[0m")
    };
    let corename = "SingBox";

    line();
    println!("\u{1b}[30;46m欢迎使用ShellCrash！\u{1b}[0m\t\t版本：{versionsh}");
    println!("{corename}服务{run}，{auto}");
    if let Some(st) = &run_status {
        println!(
            "当前内存占用：\u{1b}[44m{}\u{1b}[0m，已运行：\u{1b}[46;30m{}\u{1b}[44;37m{}\u{1b}[0m",
            st.mem_rss, st.days, st.time
        );
    }
    println!("项目主页：\u{1b}[36;4mhttps://github.com/zhemed/ShellCrash-Rs\u{1b}[0m");
    line();

    // 检查执行权限
    for name in ["crash", "start.sh", "menu.sh"] {
        let p = ctx.crashdir.join(name);
        if p.exists() && !util::is_executable(&p) {
            util::chmod_x(&p);
        }
    }

    check_tmp_files(ctx);
}

/// 端口冲突检查（对应 menu.sh 的 checkport：冲突时引导修改端口）。
fn check_port_conflicts(ctx: &mut Ctx) {
    for _ in 0..8 {
        let conflicts = status::detect_port_conflicts(ctx);
        if conflicts.is_empty() {
            return;
        }
        for port in &conflicts {
            line();
            println!("检测到端口【{port}】被以下进程占用！内核可能无法正常启动！\u{1b}[33m");
            if let Some(text) = util::stdout(&util::Cmd::new("netstat", &["-ntul"])) {
                if let Some(row) = text.lines().find(|l| l.contains(&format!(":{port} "))) {
                    println!("{row}");
                }
            }
            println!("\u{1b}[0m-----------------------------------------------");
            println!("\u{1b}[36m请修改默认端口配置！\u{1b}[0m");
        }
        settings::set_adv_config(ctx);
        ctx.reload();
    }
}

/// 扫描 /tmp 里的内核与配置文件，提示导入。
fn check_tmp_files(ctx: &mut Ctx) {
    // 内核文件
    let mut core_files: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/tmp") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.contains(' ') || name.contains('$') {
                continue;
            }
            if name.ends_with("zip") || name.ends_with("7z") || name.ends_with("tar") {
                continue;
            }
            let lower = name.to_ascii_lowercase();
            let core_like =
                lower.contains("crashcore") || (lower.starts_with("sing") && lower.contains("box"));
            if core_like {
                core_files.push(name);
            }
        }
    }
    core_files.sort();
    for name in core_files {
        let path = Path::new("/tmp").join(&name);
        println!(
            "发现可用的内核文件： \u{1b}[36m{}\u{1b}[0m ",
            path.display()
        );
        let res = util::input("是否加载(会停止当前服务)？(1/0) > ");
        if res == "1" {
            let zip_type = if name.ends_with("tar.gz") {
                Some("tar.gz")
            } else if name.ends_with("gz") {
                Some("gz")
            } else {
                None
            };
            match core::core_check(ctx, &path, zip_type) {
                core::CoreCheck::Ok => println!("\u{1b}[32m内核加载完成！\u{1b}[0m "),
                _ => {
                    println!(
                        "\u{1b}[33m检测到不可用的内核文件！可能是文件受损或CPU架构不匹配！\u{1b}[0m"
                    );
                    util::remove_file(&path);
                    println!("\u{1b}[33m内核文件已移除，请认真检查后重新上传！\u{1b}[0m");
                }
            }
            util::sleep_secs(1);
        }
        line();
    }

    // 配置文件
    let mut config_files: Vec<String> = Vec::new();
    if let Ok(entries) = std::fs::read_dir("/tmp") {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().to_string();
            if name.contains(' ') || !name.to_ascii_lowercase().ends_with("config.json") {
                continue;
            }
            config_files.push(name);
        }
    }
    config_files.sort();
    for name in config_files {
        let path = Path::new("/tmp").join(&name);
        println!("发现内核配置文件： \u{1b}[36m{}\u{1b}[0m ", path.display());
        let res = util::input(&format!(
            "是否加载为{}的配置文件？(1/0) > ",
            ctx.crashcore()
        ));
        if res == "1" {
            let target = ctx.jsons_dir().join("config.json");
            let _ = util::mkdir_p(&ctx.jsons_dir());
            let _ = util::rename(&path, &target);
            println!("\u{1b}[32m配置文件加载完成！\u{1b}[0m ");
            util::sleep_secs(1);
        }
    }

    // 禁用配置覆写提示
    if ctx.get_str("disoverride") == "1" {
        println!(
            "\u{1b}[33m你已经禁用了配置文件覆写功能，这会导致大量脚本功能无法使用！\u{1b}[0m "
        );
        let res = util::input("是否取消禁用？(1/0) > ");
        if res == "1" {
            ctx.unset("disoverride");
        }
        line();
    }
}
