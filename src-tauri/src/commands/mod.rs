//! Tauri command 按领域拆分，`lib.rs::run` 的 invoke_handler 按完整路径注册。

pub mod environments;
pub mod files;
pub mod gateway;
pub mod keys;
pub mod logs;
pub mod providers;
pub mod routes;
pub mod settings;
pub mod subscriptions;
pub mod usage;
pub mod util;
