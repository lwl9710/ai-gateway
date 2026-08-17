//! OpenCode Go 订阅用量：抓取工作区页面 + 解析用量 + 格式化展示。
//!
//! 移植自 example/opencode-go-usage-api（Python），用纯 Rust 重写为三个子模块：
//! - `fetcher`：手动重定向 + 请求级 Cookie 头，避免跨主机跳转丢凭据 / 响应污染（等价 _FrozenCookies）。
//! - `parser`：内联 JSON 主用 + DOM 兜底（先三键 inline，缺项再走 data-slot DOM）。
//! - `formatter`：倒计时秒→"XdYh/XhYm/Xm"、模板渲染（未知占位符原样保留）。
//!
//! 查询入口 `query_oc_usage` 串联三者并落库缓存上次结果；
//! 共享的类型与常量留在本文件，供子模块经 `super::` 复用。

mod fetcher;
mod formatter;
mod parser;

pub use fetcher::{fetch_html, FetchError};
pub use formatter::{build_data, fmt_reset, validate_template};
pub use parser::{is_no_subscription, parse_dom, parse_inline, parse_usage};

use std::collections::HashMap;

use sqlx::SqlitePool;

use crate::crypto::Crypto;
use crate::models::{OcUsageGroup, OcUsageResult};
use crate::store;

// ===== 共享常量（对齐 example config.py 默认值 / fetcher.py 常量）=====

/// 登录页 body 标记（example fetcher `_LOGIN_PAGE_MARKER`）。
pub const LOGIN_PAGE_MARKER: &str = "<title>OpenAuth</title>";

pub const DEFAULT_DATA_TEMPLATE: &str = "滚动 {rolling_percent}% ({rolling_reset}) | \
    周 {weekly_percent}% ({weekly_reset}) | 月 {monthly_percent}% ({monthly_reset})";

/// 三段用量名称（rolling/weekly/monthly），parser 与 formatter 共用顺序。
pub(super) const SECTIONS: [&str; 3] = ["rolling", "weekly", "monthly"];

// ===== 共享数据结构 =====

/// 单组用量（对齐 example models.Usage）。
/// `reset_in_sec` 来自内联 JSON（精确秒）；`reset_text` 来自 DOM 兜底原文。
#[derive(Debug, Clone, Default)]
pub struct Usage {
    pub percent: i64,
    pub reset_in_sec: Option<i64>,
    pub status: Option<String>,
    pub reset_text: Option<String>,
}

// ===== 查询入口 =====

impl OcUsageResult {
    pub(super) fn ok(data: String, usages: &HashMap<String, Usage>) -> Self {
        let groups = SECTIONS
            .iter()
            .filter_map(|name| usages.get(*name).map(|u| OcUsageGroup {
                name: name.to_string(),
                percent: u.percent,
                reset_in_sec: u.reset_in_sec,
                reset_text: Some(fmt_reset(u)),
                status: u.status.clone(),
            }))
            .collect();
        OcUsageResult {
            success: true,
            reason: String::new(),
            data,
            groups,
        }
    }

    pub(super) fn fail(reason: &str) -> Self {
        OcUsageResult {
            success: false,
            reason: reason.to_string(),
            data: String::new(),
            groups: vec![],
        }
    }
}

/// 实时查询一个账号并落库缓存上次结果。任何业务失败归一为 success:false。
pub async fn query_oc_usage(
    db: &SqlitePool,
    crypto: &Crypto,
    http: &reqwest::Client,
    account_id: &str,
) -> anyhow::Result<OcUsageResult> {
    let row = store::get_oc_account_row(db, account_id)
        .await?
        .ok_or_else(|| anyhow::anyhow!("账号不存在"))?;
    let cookie = String::from_utf8(
        crypto
            .decrypt(&row.auth_cookie_cipher, &row.auth_cookie_nonce)
            .unwrap_or_default(),
    )
    .unwrap_or_default();

    let result = match fetch_html(http, &cookie, &row.workspace_id).await {
        Ok(html) => {
            let usages = parse_usage(&html);
            if usages.is_empty() {
                if is_no_subscription(&html) {
                    OcUsageResult::fail("当前账号无 OpenCode Go 订阅")
                } else {
                    OcUsageResult::fail("未能从页面解析出用量数据（页面结构可能已变更）")
                }
            } else {
                OcUsageResult::ok(build_data(&usages, DEFAULT_DATA_TEMPLATE), &usages)
            }
        }
        Err(FetchError::AuthExpired(_)) => OcUsageResult::fail(
            "登录凭证已失效，请重新获取 auth cookie；若 cookie 确认有效，请检查 workspace_id 是否正确",
        ),
        Err(FetchError::Fetch(e)) => OcUsageResult::fail(&format!("抓取失败：{e}")),
        Err(FetchError::Network(e)) => OcUsageResult::fail(&format!("抓取失败：{e}")),
    };

    // 落缓存：不阻断响应，失败仅告警
    let groups_json = serde_json::to_string(&result.groups).unwrap_or_default();
    let res_for_cache = &result;
    let _ = store::update_oc_last_query(
        db,
        account_id,
        result.success,
        if res_for_cache.success { None } else { Some(&res_for_cache.reason) },
        if res_for_cache.success { Some(&res_for_cache.data) } else { None },
        Some(&groups_json),
    )
    .await;

    Ok(result)
}