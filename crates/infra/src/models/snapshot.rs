//! 配置快照（导入/导出；不含任何密钥）。

use serde::{Deserialize, Serialize};

use super::environment::EnvironmentExport;
use super::provider::ProviderExport;
use super::route::RouteRuleDto;
use super::settings::SettingsRow;
use super::subscription::{OcAccountExport, SubscriptionAccountExport};
use super::usage::ModelPricingRow;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConfigSnapshot {
    pub version: u32,
    pub providers: Vec<ProviderExport>,
    pub routes: Vec<RouteRuleDto>,
    pub settings: SettingsRow,
    pub pricing: Vec<ModelPricingRow>,
    /// 订阅账号导出项（剥离凭据；旧导出文件无此字段时取空，向后兼容）。
    #[serde(default)]
    pub subscription_accounts: Vec<SubscriptionAccountExport>,
    /// 旧版导出文件的 OpenCode 账号：导入时转换为 platform='opencode' 的订阅账号（向后兼容）。
    #[serde(default)]
    pub oc_accounts: Vec<OcAccountExport>,
    /// 环境导出项（导出文件无此字段时取空）。
    #[serde(default)]
    pub environments: Vec<EnvironmentExport>,
}
