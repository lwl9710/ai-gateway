//! 抓取（fetcher）：手动重定向 + 请求级 Cookie 头。
//!
//! 不启用 reqwest cookie jar，每跳重设 `Cookie: auth=...; oc_locale=zh` 头，
//! 避免跨主机跳转丢凭据 / 响应 Set-Cookie 污染（等价 Python _FrozenCookies）。

use std::time::Duration;

/// 网络层重试退避（对齐 example fetcher `RETRY_BACKOFF`）。
const RETRY_BACKOFF: Duration = Duration::from_millis(500);
const MAX_REDIRECTS: usize = 10;
const FETCH_RETRIES: u32 = 1; // 对齐 FetchConfig 默认 retries=1
const FETCH_TIMEOUT: Duration = Duration::from_secs(10);
/// 工作区页面 HTML 上限（正常页面几百 KB，4MB 已极宽松）。
const BODY_LIMIT: usize = 4 * 1024 * 1024;

const OC_USER_AGENT: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 \
    (KHTML, like Gecko) Chrome/148.0.0.0 Safari/537.36";

/// 抓取阶段失败：凭据失效 / 上游非 200 / 网络异常。
#[derive(Debug)]
pub enum FetchError {
    /// 被重定向到登录页：auth cookie 失效或 workspace_id 错误/无权访问。重试无意义。
    AuthExpired(String),
    /// 上游明确失败（非 200 / 非法响应头）。重试无意义。
    Fetch(String),
    /// 网络层异常（超时 / 连接失败），可按 FETCH_RETRIES 重试。
    Network(String),
}

impl std::fmt::Display for FetchError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            FetchError::AuthExpired(s) => write!(f, "凭证失效：{s}"),
            FetchError::Fetch(s) => write!(f, "上游失败：{s}"),
            FetchError::Network(s) => write!(f, "网络异常：{s}"),
        }
    }
}

impl std::error::Error for FetchError {}

/// 通过手动重定向 + 每跳重设 Cookie 头抓取工作区页面 HTML。
///
/// `http` 必须用 `redirect(Policy::none())` 构建（由 AppState.oc_http 提供），
/// 否则 reqwest 自动跟随会在跨主机跳转时剥掉 Cookie 请求头、并污染 jar。
pub async fn fetch_html(
    http: &reqwest::Client,
    auth_cookie: &str,
    workspace_id: &str,
) -> Result<String, FetchError> {
    // workspace_id 字符集受限（建库时已校验 [A-Za-z0-9_-]），无需百分号编码。
    let url = format!("https://opencode.ai/workspace/{workspace_id}/go");
    let mut last_net: Option<String> = None;
    for attempt in 0..=FETCH_RETRIES {
        if attempt > 0 {
            tokio::time::sleep(RETRY_BACKOFF).await;
        }
        match request_with_redirects(http, &url, auth_cookie).await {
            Ok(html) => return Ok(html),
            // 凭据失效 / 明确失败：重试无意义，直接上报（对齐 fetcher.py 的 raise 语义）
            Err(e @ FetchError::AuthExpired(_)) => return Err(e),
            Err(e @ FetchError::Fetch(_)) => return Err(e),
            Err(FetchError::Network(e)) => last_net = Some(e),
        }
    }
    Err(FetchError::Network(format!(
        "无法连接 OpenCode（超时或上游异常）：{}",
        last_net.unwrap_or_default()
    )))
}

/// 单次抓取 + 手动跟随 3xx，每跳重设 `Cookie: auth=...; oc_locale=zh` 头。
/// `auth_cookie` 透传到每一跳，保证跨主机重定向后凭据仍有效（等价 Python _FrozenCookies）。
async fn request_with_redirects(
    http: &reqwest::Client,
    url: &str,
    auth_cookie: &str,
) -> Result<String, FetchError> {
    let cookie_hdr = format!("auth={auth_cookie}; oc_locale=zh");
    let mut current = url.to_string();
    for _hop in 0..=MAX_REDIRECTS {
        let resp = http
            .get(&current)
            .header(reqwest::header::USER_AGENT, OC_USER_AGENT)
            .header(reqwest::header::ACCEPT, "text/html")
            .header(reqwest::header::COOKIE, &cookie_hdr)
            .timeout(FETCH_TIMEOUT)
            .send()
            .await
            .map_err(|e| FetchError::Network(e.to_string()))?;

        // 1) 每跳先判登录落地 URL（对齐 _is_login_page：先判 host/path）
        if is_login_url(resp.url()) {
            return Err(FetchError::AuthExpired(
                "被重定向到登录页，登录凭证可能已失效，或 workspace_id 错误/无权访问".to_string(),
            ));
        }
        // 2) 3xx + Location → 手动跟随（相对 URL 用 resp.url().join 解析）
        if resp.status().is_redirection() {
            if let Some(loc) = resp.headers().get(reqwest::header::LOCATION) {
                let loc_str = loc
                    .to_str()
                    .map_err(|_| FetchError::Fetch("非法 Location 头".to_string()))?;
                let next = resp
                    .url()
                    .join(loc_str)
                    .map_err(|_| FetchError::Fetch("非法 Location 头".to_string()))?;
                current = next.to_string();
                continue;
            }
            // 3xx 但无 Location：视为失败
            return Err(FetchError::Fetch(format!("上游返回 HTTP {}", resp.status().as_u16())));
        }
        // 3) 读 body 判登录页 marker（marker 判定先于 HTTP 状态，对齐 fetcher.py 顺序）。
        // 先取 status：读 body 消费 resp，状态码需在读 body 前保存（非 redirect 分支才走到这）。
        let status = resp.status();
        let html = crate::usage::read_body_limited(resp, BODY_LIMIT)
            .await
            .map_err(FetchError::Fetch)?;
        if html.contains(super::LOGIN_PAGE_MARKER) {
            return Err(FetchError::AuthExpired(
                "被重定向到登录页，登录凭证可能已失效，或 workspace_id 错误/无权访问".to_string(),
            ));
        }
        // 4) 非 200
        if status != reqwest::StatusCode::OK {
            return Err(FetchError::Fetch(format!("上游返回 HTTP {}", status.as_u16())));
        }
        return Ok(html);
    }
    Err(FetchError::Fetch("重定向次数过多".to_string()))
}

fn is_login_url(url: &reqwest::Url) -> bool {
    match url.host_str() {
        Some("auth.opencode.ai") => true,
        Some("opencode.ai") => url.path().starts_with("/auth"),
        _ => false,
    }
}