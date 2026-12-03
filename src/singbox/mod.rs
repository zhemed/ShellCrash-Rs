//! sing-box 相关逻辑：配置装配、启动前检查、配置文件下载。

pub mod dns;
pub mod modify;

pub use modify::{get_core_config, modify_json, singbox_check};
