//! 火山方舟适配器：控制台 JSON API 直查 CodingPlan 用量。
//!
//! 接口：`GET https://console.volcengine.com/api/top/ark/cn-beijing/2024-01-01/GetCodingPlanUsage`
//! （实测为 GET，POST 会触发 InvalidCSRFToken；GET 豁免 CSRF，无需 X-CSRF-Token 头）。
//! 鉴权为控制台 Cookie 原文（F12 复制整段 Cookie 头），非 Bearer。
//! 返回 Result.QuotaUsage 数组：Level=session（5 小时）/ weekly / monthly 三档，Percent 已是百分数。
//! session 档无活跃窗口时 ResetTimestamp=-1（视为「当前时段暂无调用」），weekly/monthly 正常倒计时。
//! base 可用 VOLCENGINE_BASE_URL 环境变量覆盖（联调 mock 用）。
//!
//! 响应结构体与结果构建（纯函数）在 `parse`。

mod parse;

use std::time::Duration;

use crate::models::SubscriptionUsageResult;
use crate::store::util::epoch_secs;

use crate::usage::{fail, read_body_limited};

use parse::VolcResponse;

const VOLCENGINE_BASE_URL: &str = "https://console.volcengine.com";
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);
/// JSON API 响应体上限（正常响应 KB 级，1MB 已极宽松）。
const BODY_LIMIT: usize = 1024 * 1024;
/// 网络层异常重试次数（对齐 kimi 适配器的 FETCH_RETRIES）。
const FETCH_RETRIES: u32 = 1;

pub(super) async fn query(http: &reqwest::Client, cookie: &str) -> SubscriptionUsageResult {
    if cookie.trim().is_empty() {
        return fail("未配置凭据，请编辑账号补全控制台 Cookie");
    }
    let base = std::env::var("VOLCENGINE_BASE_URL")
        .unwrap_or_else(|_| VOLCENGINE_BASE_URL.to_string());
    let url = format!(
        "{}/api/top/ark/cn-beijing/2024-01-01/GetCodingPlanUsage",
        base.trim_end_matches('/')
    );

    // 仅网络层异常重试（4xx/5xx 属明确失败，重试无意义）
    let mut attempt = 0;
    let resp = loop {
        let r = http
            .get(&url)
            .header("Cookie", cookie.trim())
            .header("Accept", "application/json")
            .timeout(FETCH_TIMEOUT)
            .send()
            .await;
        match r {
            Ok(resp) => break resp,
            Err(e) => {
                attempt += 1;
                if attempt > FETCH_RETRIES {
                    return fail(&format!("请求失败：{e}"));
                }
                tokio::time::sleep(Duration::from_millis(500)).await;
            }
        }
    };

    let status = resp.status();
    if status == reqwest::StatusCode::UNAUTHORIZED || status == reqwest::StatusCode::FORBIDDEN {
        return fail("Cookie 无效或已过期，请重新获取控制台 Cookie");
    }
    // 会话过期的另一典型行为是 302 跳 SSO/登录页：共享 http client 会自动跟随重定向，
    // 最终拿到 200 的登录页 HTML。比对最终 URL 与请求 URL 的漂移，把它归一为凭据失效，
    // 而不是漏到下面的 JSON 解析报"解析响应失败"（会把用户引向"接口结构变更"的错误排查方向）。
    if resp.url().as_str() != url {
        return fail("Cookie 无效或已过期（请求被重定向到登录页），请重新获取控制台 Cookie");
    }
    if !status.is_success() {
        return fail(&format!("上游返回 HTTP {status}"));
    }
    let body = match read_body_limited(resp, BODY_LIMIT).await {
        Ok(t) => t,
        Err(e) => return fail(&e),
    };
    let parsed: VolcResponse = match serde_json::from_str(&body) {
        Ok(p) => p,
        Err(e) => return fail(&format!("解析响应失败：{e}")),
    };

    parse::build_result(parsed.result.as_ref(), epoch_secs()).unwrap_or_else(|r| r)
}

/// 真实接口联调（默认跳过）：
/// `VOLCENGINE_LIVE_COOKIE='...' cargo test -p gateway-infra volcengine_live -- --ignored --nocapture`
#[cfg(test)]
#[tokio::test]
#[ignore = "真实接口联调，需 VOLCENGINE_LIVE_COOKIE 环境变量"]
async fn volcengine_live_query_with_real_cookie() {
    let cookie = std::env::var("VOLCENGINE_LIVE_COOKIE").expect("需设置 VOLCENGINE_LIVE_COOKIE");
    let http = reqwest::Client::new();
    let r = query(&http, &cookie).await;
    assert!(r.success, "真实查询应成功：{}", r.reason);
    assert!(!r.groups.is_empty());
    println!("data: {}", r.data);
    for g in &r.groups {
        println!("group: {} | {} | {}% | {:?}", g.name, g.label, g.percent, g.reset_in_sec);
    }
    println!("extra: {:?}", r.extra);

    // 错误 Cookie：控制台接口通常 302/401/403，均应归一为明确失败
    let bad = query(&http, "invalid=1").await;
    assert!(!bad.success);
}
