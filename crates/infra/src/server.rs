//! HTTP server：axum 路由、候选循环 + 故障转移、用量记录。
//!
//! Phase 4：每次请求记录一条 usage（成功记真实 token + 费用；全失败记 failure）。

use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use axum::{
    body::Body,
    extract::State,
    http::{header, HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Router,
};
use bytes::Bytes;
use futures::StreamExt;
use gateway_core::Protocol;
use gateway_protocols::stream as ps;
use gateway_protocols::{anthropic, openai};
use serde_json::Value;
use sqlx::SqlitePool;
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio_stream::wrappers::ReceiverStream;

use crate::{
    crypto::Crypto,
    models::{ProviderRow, UsageRecord},
    store,
};

/// 共享应用状态。
pub struct AppState {
    pub db: SqlitePool,
    pub crypto: Crypto,
    pub http: reqwest::Client,
}

impl AppState {
    pub fn new(db: SqlitePool, crypto: Crypto) -> Self {
        let http = reqwest::Client::builder()
            .timeout(Duration::from_secs(300))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new());
        Self { db, crypto, http }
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

/// 启动内嵌网关，监听 `addr`（host:port）。
pub async fn run_gateway(state: Arc<AppState>, shutdown: watch::Receiver<bool>, addr: String) {
    let app = router(state);
    let listener = match TcpListener::bind(&addr).await {
        Ok(l) => l,
        Err(e) => {
            tracing::error!(error = %e, addr = %addr, "failed to bind");
            return;
        }
    };
    tracing::info!(addr = %addr, "gateway listening");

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

async fn models() -> impl IntoResponse {
    let body = serde_json::json!({
        "object": "list",
        "data": [
            { "id": "gpt-4o-mini", "object": "model", "owned_by": "openai" },
            { "id": "gpt-4o", "object": "model", "owned_by": "openai" },
        ]
    });
    ([(header::CONTENT_TYPE, "application/json")], body.to_string())
}

async fn chat_completions(state: State<Arc<AppState>>, headers: HeaderMap, body: Bytes) -> Response {
    forward(state, headers, body, Protocol::Openai).await
}

async fn messages(state: State<Arc<AppState>>, headers: HeaderMap, body: Bytes) -> Response {
    forward(state, headers, body, Protocol::Anthropic).await
}

const MAX_ATTEMPTS: usize = 4;
const ATTEMPT_TIMEOUT_SECS: u64 = 30;
const COOLDOWN_SECS: i64 = 30;

/// 统一转发：认证 → 解析 IR → resolve_candidates → 候选循环(故障转移) → 记录用量。
async fn forward(
    State(state): State<Arc<AppState>>,
    headers: HeaderMap,
    body: Bytes,
    client_format: Protocol,
) -> Response {
    // 1) 认证
    let gw_key = match extract_gateway_key(&headers) {
        Some(k) => k,
        None => {
            return error_response(
                StatusCode::UNAUTHORIZED,
                "missing_api_key",
                "缺少网关密钥（Authorization: Bearer gw-... 或 x-api-key）",
            )
        }
    };
    let gk = match store::verify_gateway_key(&state.db, &gw_key)
        .await
        .unwrap_or(None)
    {
        Some(g) => g,
        None => return error_response(StatusCode::UNAUTHORIZED, "invalid_api_key", "网关密钥无效"),
    };
    let started = Instant::now();

    // 2) 解析客户端请求 → IR
    let req_value: Value = match serde_json::from_slice(&body) {
        Ok(v) => v,
        Err(e) => return error_response(StatusCode::BAD_REQUEST, "invalid_request", &format!("请求体非合法 JSON: {e}")),
    };
    let ir = match parse_request_by(client_format, &req_value) {
        Ok(ir) => ir,
        Err(e) => return error_response(StatusCode::BAD_REQUEST, "invalid_request", &format!("解析请求失败: {e}")),
    };
    let stream = ir.stream;
    let requested_model = ir.model.clone();

    // 3) 解析候选
    let candidates = match store::resolve_candidates(&state.db, &requested_model).await {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(error = %e, "resolve candidates failed");
            return error_response(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", "内部错误");
        }
    };
    if candidates.is_empty() {
        return error_response(StatusCode::SERVICE_UNAVAILABLE, "no_provider", "无可用上游供应商/密钥");
    }
    let attempts = candidates.len().min(MAX_ATTEMPTS);

    // 4) 候选循环 + 故障转移
    for (i, (provider, upstream_model)) in candidates.iter().take(attempts).enumerate() {
        let upstream_protocol = Protocol::parse(&provider.protocol).unwrap_or(Protocol::Openai);

        let key = match store::pick_key_for_provider(&state.db, &provider.id).await {
            Ok(Some(k)) => k,
            Ok(None) => {
                tracing::warn!(attempt = i, provider = %provider.name, "no active key, skip");
                continue;
            }
            Err(_) => continue,
        };
        let secret = match state.crypto.decrypt(&key.secret_cipher, &key.secret_nonce) {
            Ok(s) => String::from_utf8(s).unwrap_or_default(),
            Err(_) => continue,
        };

        let mut ir2 = ir.clone();
        ir2.model = upstream_model.clone();
        let url = upstream_path(provider, upstream_protocol);
        let rb = apply_auth(
            state
                .http
                .post(&url)
                .header(header::CONTENT_TYPE, "application/json")
                .timeout(Duration::from_secs(ATTEMPT_TIMEOUT_SECS))
                .body(build_request_by(upstream_protocol, &ir2).to_string()),
            upstream_protocol,
            &secret,
        );

        let resp = match rb.send().await {
            Ok(r) => r,
            Err(e) => {
                tracing::warn!(attempt = i, provider = %provider.name, error = %e, "attempt failed (network/timeout)");
                let _ = store::mark_key_cooldown(&state.db, &key.id, epoch_secs() + COOLDOWN_SECS).await;
                continue;
            }
        };
        let status = resp.status();
        if status.is_success() {
            tracing::info!(attempt = i, provider = %provider.name, model = %upstream_model, stream, upstream = upstream_protocol.as_str(), "candidate ok");
            let rc = RecordCtx {
                db: state.db.clone(),
                gk_id: Some(gk.id.clone()),
                provider_id: Some(provider.id.clone()),
                provider_name: Some(provider.name.clone()),
                provider_protocol: Some(upstream_protocol.as_str().to_string()),
                model: Some(upstream_model.clone()),
                protocol: client_format,
                started,
            };
            return commit_response(resp, upstream_protocol, client_format, stream, rc).await;
        }

        // 失败：冷却该密钥（可恢复；冷却到期后 pick_key 自动重新启用）
        let code = status.as_u16();
        let _ = store::mark_key_cooldown(&state.db, &key.id, epoch_secs() + COOLDOWN_SECS).await;
        tracing::warn!(attempt = i, provider = %provider.name, status = code, "candidate failed, fallback");
    }

    // 5) 全部失败：记一条 failure
    let rc_fail = RecordCtx {
        db: state.db.clone(),
        gk_id: Some(gk.id.clone()),
        provider_id: None,
        provider_name: None,
        provider_protocol: None,
        model: Some(requested_model.clone()),
        protocol: client_format,
        started,
    };
    record_one(&rc_fail, false, 0, 0, 0, stream).await;
    error_response(StatusCode::BAD_GATEWAY, "all_candidates_failed", "所有候选均失败")
}

/// 候选成功后：按候选协议解码、客户端协议编码返回（流式 / 非流式），并记录用量。
async fn commit_response(
    resp: reqwest::Response,
    upstream: Protocol,
    client: Protocol,
    stream: bool,
    rc: RecordCtx,
) -> Response {
    if stream {
        return stream_convert(resp, upstream, client, rc);
    }
    let up_json: Value = match resp.json().await {
        Ok(v) => v,
        Err(e) => return error_response(StatusCode::BAD_GATEWAY, "upstream_error", &format!("解析上游响应失败: {e}")),
    };
    let cr = match parse_response_by(upstream, &up_json) {
        Ok(r) => r,
        Err(e) => return error_response(StatusCode::BAD_GATEWAY, "upstream_error", &format!("解析上游响应失败: {e}")),
    };
    record_one(&rc, true, 200, cr.usage.prompt_tokens, cr.usage.completion_tokens, false).await;
    json_response(StatusCode::OK, &build_response_by(client, &cr))
}

/// 流式转换 + 流末记录用量（收集 Usage 事件）。
fn stream_convert(resp: reqwest::Response, upstream: Protocol, client: Protocol, rc: RecordCtx) -> Response {
    let mut sse = ps::SseParser::new();
    let mut dec = ps::decoder(upstream);
    let mut enc = ps::encoder(client);
    let (tx, rx) = tokio::sync::mpsc::channel::<Result<Bytes, std::io::Error>>(32);
    tokio::spawn(async move {
        let mut prompt = 0u64;
        let mut completion = 0u64;
        let mut st = resp.bytes_stream();
        while let Some(chunk) = st.next().await {
            let bytes = match chunk {
                Ok(b) => b,
                Err(_) => break,
            };
            for ev in sse.push(&bytes) {
                for ce in dec.push(&ev) {
                    if let gateway_core::ChatEvent::Usage { prompt: p, completion: c } = &ce {
                        prompt = *p;
                        completion = *c;
                    }
                    for b in enc.push(ce) {
                        if tx.send(Ok(b)).await.is_err() {
                            return;
                        }
                    }
                }
            }
        }
        for b in enc.finish() {
            if tx.send(Ok(b)).await.is_err() {
                return;
            }
        }
        record_one(&rc, true, 200, prompt, completion, true).await;
    });
    let body = Body::from_stream(ReceiverStream::new(rx));
    let mut out = Response::new(body);
    *out.status_mut() = StatusCode::OK;
    out.headers_mut().insert(header::CONTENT_TYPE, "text/event-stream".parse().unwrap());
    out.headers_mut().insert(header::CACHE_CONTROL, "no-cache".parse().unwrap());
    out
}

/// 用量记录上下文。
struct RecordCtx {
    db: SqlitePool,
    gk_id: Option<String>,
    provider_id: Option<String>,
    provider_name: Option<String>,
    provider_protocol: Option<String>,
    model: Option<String>,
    protocol: Protocol,
    started: Instant,
}

/// 记录一条用量（查单价算费用）。
async fn record_one(rc: &RecordCtx, success: bool, status: i64, prompt: u64, completion: u64, stream: bool) {
    let model = rc.model.as_deref().unwrap_or("");
    let cost = store::get_pricing(&rc.db, model)
        .await
        .ok()
        .flatten()
        .map(|(i, o)| gateway_core::compute_cost(i, o, prompt, completion))
        .unwrap_or(0.0);
    let rec = UsageRecord {
        gateway_key_id: rc.gk_id.clone(),
        provider_id: rc.provider_id.clone(),
        provider_name: rc.provider_name.clone(),
        provider_protocol: rc.provider_protocol.clone(),
        model: rc.model.clone(),
        protocol: rc.protocol.as_str().to_string(),
        prompt_tokens: prompt,
        completion_tokens: completion,
        cost_usd: cost,
        latency_ms: rc.started.elapsed().as_millis() as i64,
        status,
        success,
        stream,
    };
    let _ = store::record_usage(&rc.db, &rec).await;
}

fn upstream_path(provider: &ProviderRow, protocol: Protocol) -> String {
    let base = provider.base_url.trim_end_matches('/');
    match protocol {
        Protocol::Anthropic => format!("{base}/v1/messages"),
        Protocol::Openai => format!("{base}/chat/completions"),
    }
}

fn apply_auth(rb: reqwest::RequestBuilder, protocol: Protocol, secret: &str) -> reqwest::RequestBuilder {
    match protocol {
        Protocol::Openai => rb.bearer_auth(secret),
        Protocol::Anthropic => rb.header("x-api-key", secret).header("anthropic-version", "2023-06-01"),
    }
}

fn parse_request_by(protocol: Protocol, v: &Value) -> anyhow::Result<gateway_core::ChatRequest> {
    match protocol {
        Protocol::Openai => openai::parse_request(v),
        Protocol::Anthropic => anthropic::parse_request(v),
    }
}
fn build_request_by(protocol: Protocol, ir: &gateway_core::ChatRequest) -> Value {
    match protocol {
        Protocol::Openai => openai::build_request(ir),
        Protocol::Anthropic => anthropic::build_request(ir),
    }
}
fn parse_response_by(protocol: Protocol, v: &Value) -> anyhow::Result<gateway_core::ChatResponse> {
    match protocol {
        Protocol::Openai => openai::parse_response(v),
        Protocol::Anthropic => anthropic::parse_response(v),
    }
}
fn build_response_by(protocol: Protocol, ir: &gateway_core::ChatResponse) -> Value {
    match protocol {
        Protocol::Openai => openai::build_response(ir),
        Protocol::Anthropic => anthropic::build_response(ir),
    }
}

fn json_response(status: StatusCode, v: &Value) -> Response {
    let mut r = Response::new(Body::from(v.to_string()));
    *r.status_mut() = status;
    r.headers_mut()
        .insert(header::CONTENT_TYPE, "application/json".parse().unwrap());
    r
}

fn extract_gateway_key(headers: &HeaderMap) -> Option<String> {
    if let Some(v) = headers.get(header::AUTHORIZATION) {
        if let Ok(s) = v.to_str() {
            if let Some(tok) = s.strip_prefix("Bearer ") {
                return Some(tok.trim().to_string());
            }
        }
    }
    if let Some(v) = headers.get("x-api-key") {
        if let Ok(s) = v.to_str() {
            return Some(s.trim().to_string());
        }
    }
    None
}

fn error_response(status: StatusCode, code: &str, message: &str) -> Response {
    let body = serde_json::json!({
        "error": { "message": message, "type": code, "code": code }
    });
    json_response(status, &body)
}

fn epoch_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}
