//! HTTP server：axum 路由装配、应用状态与生命周期。
//!
//! 转发主流程见 `forward.rs`；响应提交/流式管线见 `streaming.rs`；
//! 重试与冷却策略见 `policy.rs`；用量记录见 `record.rs`。

mod forward;
mod handlers;
mod headers;
mod http_util;
mod policy;
mod proto;
mod record;
mod streaming;

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use axum::routing::{get, post};
use axum::Router;
use sqlx::SqlitePool;
use tokio::net::TcpListener;
use tokio::sync::watch;

use crate::crypto::Crypto;
use crate::models::ProviderRow;

use handlers::{chat_completions, messages, models};

/// 共享应用状态。
pub struct AppState {
    pub db: SqlitePool,
    pub crypto: Crypto,
    pub http: reqwest::Client,
    /// OpenCode 订阅抓取专用 client：关闭自动重定向（Policy::none），手动跟随 3xx，
    /// 让每跳都能重设 Cookie 请求头、避免跨主机跳转丢凭据 / 响应污染 jar。
    /// （Kimi 等 JSON API 平台用 `http` 即可。）
    pub oc_http: reqwest::Client,
    pub log_dir: PathBuf,
    /// round-robin 路由策略的轮转指针：key=路由别名(alias)，value=已轮转次数。
    /// 进程内本地状态，重启归零；单机自用场景足够，避免每请求一次 DB 写。
    pub rr_index: std::sync::Mutex<std::collections::HashMap<String, usize>>,
}

impl AppState {
    pub fn new(db: SqlitePool, crypto: Crypto, log_dir: PathBuf) -> Self {
        // 不设全局超时：完全由各 provider 的 timeout_ms 控制（0 = 不限超时）。
        let http = reqwest::Client::builder()
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        let oc_http = reqwest::Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()
            .unwrap_or_else(|e| {
                // 回退 client 自动跟随重定向，会破坏 opencode fetcher 的手动逐跳 + Cookie
                // 重设逻辑；实际几乎不可触发，但必须留下可排查的线索。
                tracing::warn!(error = %e, "构建禁重定向 client 失败，回退默认 client（自动重定向）");
                reqwest::Client::new()
            });
        Self {
            db,
            crypto,
            http,
            oc_http,
            log_dir,
            rr_index: std::sync::Mutex::new(std::collections::HashMap::new()),
        }
    }
}

pub fn router(state: Arc<AppState>) -> Router {
    Router::new()
        .route("/health", get(|| async { "ok" }))
        .route("/v1/models", get(models))
        .route("/v1/chat/completions", post(chat_completions))
        .route("/v1/messages", post(messages))
        .with_state(state)
}

/// 探活网关 /health：供 Tauri command 在 Rust 侧调用，绕开 webview 的 CORS 限制。
/// addr 为 GatewaySupervisor 持有的实际监听地址（host:port）；2s 内拿到 2xx 即视为在线。
pub async fn probe_health(http: &reqwest::Client, addr: &str) -> bool {
    let url = format!("http://{addr}/health");
    match http.get(&url).timeout(Duration::from_millis(2000)).send().await {
        Ok(r) => r.status().is_success(),
        Err(_) => false,
    }
}

/// 上游模型列表端点：base 约定与 `headers.rs::upstream_path` 一致
/// （OpenAI base_url 已含 /v1，Anthropic 不含、由网关补）。
fn models_url(base_url: &str, protocol: gateway_core::Protocol) -> String {
    let base = base_url.trim_end_matches('/');
    match protocol {
        gateway_core::Protocol::Anthropic => format!("{base}/v1/models"),
        gateway_core::Protocol::Openai => format!("{base}/models"),
    }
}

/// 解析 OpenAI / Anthropic 共有的 `{"data":[{"id":...}]}` 模型列表响应：
/// 提取 id 去重升序；个别条目缺 id 时跳过而非整体报错。
fn parse_models_response(body: &str) -> anyhow::Result<Vec<String>> {
    let v: serde_json::Value =
        serde_json::from_str(body).map_err(|e| anyhow::anyhow!("响应不是合法 JSON：{e}"))?;
    let data = v
        .get("data")
        .and_then(|d| d.as_array())
        .ok_or_else(|| anyhow::anyhow!("响应缺少 data 数组"))?;
    let mut ids: Vec<String> = data
        .iter()
        .filter_map(|m| m.get("id").and_then(|i| i.as_str()).map(str::to_string))
        .collect();
    ids.sort();
    ids.dedup();
    Ok(ids)
}

/// 用供应商 base_url + 密钥拉取上游模型列表。供 Tauri command 在 Rust 侧调用，
/// 绕开 webview 的 CORS 限制。超时沿用 timeout_ms 语义（>0 取 max(1000)），
/// 但 0（不限超时，供长流式用）在此兜底为 5s，避免 UI 拉取按钮无限等待。
pub async fn fetch_upstream_models(
    http: &reqwest::Client,
    provider: &ProviderRow,
    secret: &str,
) -> anyhow::Result<Vec<String>> {
    use gateway_core::Protocol;

    let protocol = Protocol::parse(&provider.protocol)
        .ok_or_else(|| anyhow::anyhow!("未知协议：{}", provider.protocol))?;
    let req = match protocol {
        Protocol::Openai => http.get(models_url(&provider.base_url, protocol)).bearer_auth(secret),
        Protocol::Anthropic => http
            .get(models_url(&provider.base_url, protocol))
            .header("x-api-key", secret)
            .header("anthropic-version", "2023-06-01"),
    };
    let timeout_ms = if provider.timeout_ms > 0 { provider.timeout_ms.max(1000) } else { 5000 };
    let resp = req.timeout(Duration::from_millis(timeout_ms as u64)).send().await?;
    let status = resp.status();
    let body = resp.text().await?;
    if !status.is_success() {
        anyhow::bail!("上游返回 {status}：{}", body.chars().take(200).collect::<String>());
    }
    parse_models_response(&body)
}

/// 在已绑定的 listener 上 serve 网关；收到 shutdown 信号后优雅停机。
/// bind 由调用方（GatewaySupervisor）完成，便于捕获绑定失败并回退旧地址。
pub async fn serve_gateway(state: Arc<AppState>, shutdown: watch::Receiver<bool>, listener: TcpListener) {
    let app = router(state);
    let mut rx = shutdown;
    axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            while !*rx.borrow() {
                if rx.changed().await.is_err() {
                    break;
                }
            }
            tracing::info!("gateway draining for shutdown");
        })
        .await
        .ok();
}

#[cfg(test)]
mod tests {
    use super::{models_url, parse_models_response};
    use gateway_core::Protocol;

    /// base 约定与 upstream_path 一致：OpenAI 已含 /v1 直接拼 /models，Anthropic 由网关补 /v1；
    /// 尾部斜杠统一去除。
    #[test]
    fn models_url_follows_base_url_convention() {
        assert_eq!(models_url("https://api.openai.com/v1", Protocol::Openai), "https://api.openai.com/v1/models");
        assert_eq!(models_url("https://api.openai.com/v1/", Protocol::Openai), "https://api.openai.com/v1/models");
        assert_eq!(models_url("https://api.anthropic.com", Protocol::Anthropic), "https://api.anthropic.com/v1/models");
        assert_eq!(models_url("https://api.anthropic.com/", Protocol::Anthropic), "https://api.anthropic.com/v1/models");
    }

    /// data[].id 提取：去重升序、跳过缺 id 条目；响应含分页等无关字段不受影响。
    #[test]
    fn parse_models_response_extracts_sorted_unique_ids() {
        let body = r#"{
            "object": "list",
            "data": [
                {"id": "gpt-4o", "object": "model", "owned_by": "openai"},
                {"id": "claude-3-5-haiku", "display_name": "Haiku"},
                {"id": "gpt-4o"},
                {"object": "model"}
            ],
            "has_more": false
        }"#;
        let ids = parse_models_response(body).unwrap();
        assert_eq!(ids, vec!["claude-3-5-haiku".to_string(), "gpt-4o".to_string()]);
    }

    #[test]
    fn parse_models_response_rejects_invalid_shapes() {
        assert!(parse_models_response("not json").is_err(), "非 JSON 应报错");
        assert!(parse_models_response(r#"{"error": {"message": "no key"}}"#).is_err(), "缺 data 数组应报错");
        let empty = parse_models_response(r#"{"data": []}"#).unwrap();
        assert!(empty.is_empty(), "空列表是合法响应");
    }
}
