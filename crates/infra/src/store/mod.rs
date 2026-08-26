//! 数据访问层：按领域拆分为子模块，此处统一 re-export。
//! 外部调用路径 `store::xxx` 与拆分前保持一致。

mod environments;
mod gateway_keys;
mod logs;
mod maintenance;
mod provider_keys;
mod providers;
mod routing;
mod settings;
mod snapshot;
mod subscriptions;
mod usage_records;
/// store 内部共享工具；`epoch_secs` 供 server 侧复用（去重收敛点）。
pub(crate) mod util;

#[cfg(test)]
mod test_support;

pub use environments::{
    create_environment, delete_environment, get_environment, list_environments,
    update_environment,
};
pub use gateway_keys::{
    create_gateway_key, delete_gateway_key, list_gateway_keys, set_gateway_key_enabled,
    verify_gateway_key,
};
pub use logs::{clear_expired_logs, list_logs_paged};
pub use maintenance::{backup_db, clear_logs, reset_all_data, vacuum_db};
pub use provider_keys::{
    add_provider_key, delete_provider_key, incr_key_usage, list_provider_keys, mark_key_active,
    mark_key_cooldown, mark_key_disabled, pick_key_for_provider, reactivate_provider_keys,
};
pub use providers::{
    create_provider, delete_provider, get_provider, list_providers, set_provider_enabled,
    update_provider,
};
pub use routing::{
    create_route, delete_route, list_models, list_routes, model_is_configured, resolve_candidates,
    update_route,
};
pub use settings::{get_settings, update_settings};
pub use snapshot::{export_config, import_config};
pub use subscriptions::{
    add_subscription_account, delete_subscription_account, get_subscription_account_row,
    list_subscription_accounts, set_default_subscription_account, update_subscription_account,
    update_subscription_last_query,
};
pub use usage_records::{
    get_pricing, record_usage, usage_by_model, usage_by_provider, usage_daily, usage_models,
    usage_totals,
};
