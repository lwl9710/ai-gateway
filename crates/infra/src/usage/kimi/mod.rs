//! Kimi 适配器：JSON API 直查订阅用量。
//!
//! 接口：`GET {base}/coding/v1/usages`，头 `Authorization: Bearer {token}`（见 required.md）。
//! 与 opencode 的 HTML 抓取不同，这里是纯 JSON 解析，无需禁重定向的专用 client。
//! base 固定为 https://api.kimi.com，可用 KIMI_BASE_URL 环境变量覆盖（联调 mock 用）。
//!
//! - `fetch`：网络层（重试 / 超时 / 状态码归一 / 响应体限流读取）
//! - `parse`：响应结构体与结果构建（纯函数，便于单测）

mod fetch;
mod parse;

use crate::models::SubscriptionUsageResult;
use crate::store::util::epoch_secs;

use super::fail;

pub(super) async fn query(http: &reqwest::Client, token: &str) -> SubscriptionUsageResult {
    if token.trim().is_empty() {
        return fail("未配置令牌，请编辑账号补全 Bearer Token");
    }
    let body = match fetch::fetch_json(http, token).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let parsed: parse::KimiResponse = match serde_json::from_str(&body) {
        Ok(p) => p,
        Err(e) => return fail(&format!("解析响应失败：{e}")),
    };
    parse::build_result(&parsed, epoch_secs()).unwrap_or_else(|r| r)
}

/// 真实接口联调（默认跳过）：
/// `KIMI_LIVE_TOKEN=sk-kimi-xxx cargo test -p gateway-infra kimi_live -- --ignored --nocapture`
#[cfg(test)]
#[tokio::test]
#[ignore = "真实接口联调，需 KIMI_LIVE_TOKEN 环境变量"]
async fn kimi_live_query_with_real_token() {
    let token = std::env::var("KIMI_LIVE_TOKEN").expect("需设置 KIMI_LIVE_TOKEN");
    let http = reqwest::Client::new();
    let r = query(&http, &token).await;
    assert!(r.success, "真实查询应成功：{}", r.reason);
    assert!(!r.groups.is_empty());
    println!("data: {}", r.data);
    for g in &r.groups {
        println!("group: {} | {} | {}% | {:?}", g.name, g.label, g.percent, g.detail);
    }
    println!("extra: {:?}", r.extra);

    // 错误令牌应归一为「令牌无效或已过期」失败
    let bad = query(&http, "sk-kimi-invalid").await;
    assert!(!bad.success);
    assert!(bad.reason.contains("令牌无效"), "实际：{}", bad.reason);
}
