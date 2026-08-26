//! OpenCode Go 适配器：抓取工作区页面 + 解析用量 + 格式化展示。
//!
//! 移植自 example/opencode-go-usage-api（Python），用纯 Rust 重写为三个子模块：
//! - `fetcher`：手动重定向 + 请求级 Cookie 头，避免跨主机跳转丢凭据 / 响应污染（等价 _FrozenCookies）。
//! - `parser`：内联 JSON 主用 + DOM 兜底（先三键 inline，缺项再走 data-slot DOM）。
//! - `formatter`：倒计时秒→"XdYh/XhYm/Xm"、模板渲染（未知占位符原样保留）。
//!
//! 查询入口 `query` 串联三者，输出统一的 SubscriptionUsageResult；
//! 共享的类型与常量留在本文件，供子模块经 `super::` 复用。

mod fetcher;
mod formatter;
mod parser;

pub use fetcher::{fetch_html, FetchError};
pub use formatter::{build_data, fmt_reset, validate_template};
pub use parser::{is_no_subscription, parse_dom, parse_inline, parse_usage};

use std::collections::HashMap;

use crate::models::{SubscriptionUsageResult, UsageGroup};

use super::fail;

// ===== 共享常量（对齐 example config.py 默认值 / fetcher.py 常量）=====

/// 登录页 body 标记（example fetcher `_LOGIN_PAGE_MARKER`）。
pub const LOGIN_PAGE_MARKER: &str = "<title>OpenAuth</title>";

pub const DEFAULT_DATA_TEMPLATE: &str = "滚动 {rolling_percent}% ({rolling_reset}) | \
    周 {weekly_percent}% ({weekly_reset}) | 月 {monthly_percent}% ({monthly_reset})";

/// 三段用量名称（rolling/weekly/monthly），parser 与 formatter 共用顺序。
pub(super) const SECTIONS: [&str; 3] = ["rolling", "weekly", "monthly"];

/// 三段用量的展示名（写进 UsageGroup.label，前端免映射）。
fn section_label(name: &str) -> &'static str {
    match name {
        "rolling" => "滚动用量",
        "weekly" => "每周用量",
        "monthly" => "每月用量",
        _ => "",
    }
}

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

fn ok(data: String, usages: &HashMap<String, Usage>) -> SubscriptionUsageResult {
    let groups = SECTIONS
        .iter()
        .filter_map(|name| {
            usages.get(*name).map(|u| UsageGroup {
                name: name.to_string(),
                label: section_label(name).to_string(),
                percent: u.percent,
                detail: None,
                reset_in_sec: u.reset_in_sec,
                reset_text: Some(fmt_reset(u)),
                status: u.status.clone(),
            })
        })
        .collect();
    SubscriptionUsageResult {
        success: true,
        reason: String::new(),
        data,
        groups,
        extra: Default::default(),
    }
}

/// 实时查询一个账号的用量。任何业务失败归一为 success:false。
pub(super) async fn query(
    http: &reqwest::Client,
    cookie: &str,
    workspace_id: &str,
) -> SubscriptionUsageResult {
    match fetch_html(http, cookie, workspace_id).await {
        Ok(html) => {
            let usages = parse_usage(&html);
            if usages.is_empty() {
                if is_no_subscription(&html) {
                    fail("当前账号无 OpenCode Go 订阅")
                } else {
                    fail("未能从页面解析出用量数据（页面结构可能已变更）")
                }
            } else {
                ok(build_data(&usages, DEFAULT_DATA_TEMPLATE), &usages)
            }
        }
        Err(FetchError::AuthExpired(_)) => fail(
            "登录凭证已失效，请重新获取 auth cookie；若 cookie 确认有效，请检查 workspace_id 是否正确",
        ),
        Err(FetchError::Fetch(e)) => fail(&format!("抓取失败：{e}")),
        Err(FetchError::Network(e)) => fail(&format!("抓取失败：{e}")),
    }
}
