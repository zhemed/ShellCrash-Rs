//! 日志：控制台彩色输出 + 写入 `$TMPDIR/ShellCrash.log`（超过 199 行时裁掉最早 20 行）。

use crate::ctx::Ctx;
use crate::util;

/// 输出日志（颜色参数等价原脚本的 ANSI 颜色号，如 31=红、32=绿、33=黄、36=青）。
pub fn log(ctx: &Ctx, msg: &str, color: Option<u8>) {
    match color {
        Some(c) => println!("\x1b[{c}m{msg}\x1b[0m"),
        None => println!("{msg}"),
    }
    write_log(ctx, msg, false);
}

/// 覆盖同内容的旧日志行（对应原脚本 `logger ... on`）。
pub fn log_replace(ctx: &Ctx, msg: &str, color: Option<u8>) {
    match color {
        Some(c) => println!("\x1b[{c}m{msg}\x1b[0m"),
        None => println!("{msg}"),
    }
    write_log(ctx, msg, true);
}

fn write_log(ctx: &Ctx, msg: &str, replace: bool) {
    let path = ctx.log_file();
    let _ = util::mkdir_p(&ctx.tmpdir);
    let mut lines: Vec<String> = util::read(&path)
        .map(|s| s.lines().map(|l| l.to_string()).collect())
        .unwrap_or_default();
    if replace {
        lines.retain(|l| !l.contains(msg));
    }
    lines.push(format!("{}~{}", util::now_stamp(), msg));
    if lines.len() > 199 {
        lines.drain(0..20);
    }
    let mut text = lines.join("\n");
    text.push('\n');
    let _ = util::write(&path, &text);
}

/// 仅写日志文件，不打印（脚本内部后台流程使用）。
pub fn file_only(ctx: &Ctx, msg: &str) {
    write_log(ctx, msg, false);
}
