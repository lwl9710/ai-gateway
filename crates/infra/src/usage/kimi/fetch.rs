//! Kimi 网络层：GET /coding/v1/usages，仅网络层异常重试，状态码归一为明确失败。

use std::time::Duration;

use crate::models::SubscriptionUsageResult;

use crate::usage::{fail, read_body_limited};

const KIMI_BASE_URL: &str = "https://api.kimi.com";
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);
/// JSON API 响应体上限（正常响应 KB 级，1MB 已极宽松）。
const BODY_LIMIT: usize = 1024 * 1024;
/// 网络层异常重试次数（对齐 opencode fetcher 的 FETCH_RETRIES）。
const FETCH_RETRIES: u32 = 1;

/// 拉取响应体文本；业务失败（鉴权失效 / 非 2xx / 响应体异常）归一为失败结果。
pub(super) async fn fetch_json(
    http: &reqwest::Client,
    token: &str,
) -> Result<String, SubscriptionUsageResult> {
    let base = std::env::var("KIMI_BASE_URL").unwrap_or_else(|_| KIMI_BASE_URL.to_string());
    let url = format!("{}/coding/v1/usages", base.trim_end_matches('/'));

    // 仅网络层异常重试（4xx/5xx 属明确失败，重试无意义）
    let mut attempt = 0;
    let resp = loop {
        let r = http
            .get(&url)
            .bearer_auth(token)
            .header("Accept", "application/json")
            .timeout(FETCH_TIMEOUT)
            .send()
            .await;
        match r {
            Ok(resp) => break resp,
            Err(e) => {
                attempt += 1;
                if attempt > FETCH_RETRIES {
                    return Err(fail(&format!("抓取失败：{e}")));
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }
    };

    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return Err(fail("令牌无效或已过期，请重新获取 Bearer Token"));
    }
    if !status.is_success() {
        return Err(fail(&format!("上游返回 HTTP {status}")));
    }
    match read_body_limited(resp, BODY_LIMIT).await {
        Ok(t) => Ok(t),
        Err(e) => Err(fail(&e)),
    }
}
