//! 网关核心：IR、Pipeline、路由、认证、费用、错误（纯逻辑，零 I/O）。

pub mod auth;
pub mod cost;
pub mod ir;
pub mod routing;

pub use auth::hash_gateway_key;
pub use cost::{compute_cost, Pricing};
pub use ir::*;
pub use routing::{order_targets, order_targets_with_rng, primary_target_index, RouteTargetRef};
