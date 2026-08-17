//! 基础设施层：HTTP server（axum）、持久化（SQLite）、主密钥（本地文件）、HTTP client。

pub mod crypto;
pub mod db;
pub mod models;
pub mod oc_usage;
pub mod server;
pub mod store;

pub use server::{serve_gateway, AppState};
