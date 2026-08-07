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
    let mut failures: Vec<String> = Vec::with_capacity(attempts);
    let mut last_provider_id: Option<String> = None;
    let mut last_provider_name: Option<String> = None;
    let mut last_provider_protocol: Option<String> = None;
    let mut last_status: i64 = 0;
    let mut last_upstream_body: Option<Value> = None;

    // 4) 候选循环 + 故障转移
    for (i, (provider, upstream_model)) in candidates.iter().take(attempts).enumerate() {
        let upstream_protocol = Protocol::parse(&provider.protocol).unwrap_or(Protocol::Openai);

        let key = match store::pick_key_for_provider(&state.db, &provider.id).await {
            Ok(Some(k)) => k,
            Ok(None) => {
                tracing::warn!(attempt = i, provider = %provider.name, "无可用密钥，跳过");
                failures.push(format!("{}({}): 无可用密钥(冷却中或未配置)", provider.name, upstream_model));
                continue;
            }
            Err(e) => {
                tracing::warn!(attempt = i, provider = %provider.name, error = %e, "选取密钥失败，跳过");
                failures.push(format!("{}({}): 选取密钥失败", provider.name, upstream_model));
                continue;
            }
        };
        let secret = match state.crypto.decrypt(&key.secret_cipher, &key.secret_nonce) {
            Ok(s) => String::from_utf8(s).unwrap_or_default(),
            Err(e) => {
                tracing::warn!(attempt = i, provider = %provider.name, error = %e, "密钥解密失败，跳过");
                failures.push(format!("{}({}): 密钥解密失败", provider.name, upstream_model));
                continue;
            }
        };
        // 记录“最后实际尝试的上游”，用于全失败日志的 provider 归属与状态
        last_provider_id = Some(provider.id.clone());
        last_provider_name = Some(provider.name.clone());
        last_provider_protocol = Some(upstream_protocol.as_str().to_string());

        let mut ir2 = ir.clone();
        ir2.model = upstream_model.clone();
        let url = upstream_path(provider, upstream_protocol);
        let upstream_req = build_request_by(upstream_protocol, &ir2);
        last_upstream_body = Some(upstream_req.clone());
        let rb = apply_auth(
            state
                .http
                .post(&url)
                .header(header::CONTENT_TYPE, "application/json")
                .timeout(Duration::from_millis(provider.timeout_ms.max(1000) as u64))
                .body(upstream_req.to_string()),
            upstream_protocol,
            &secret,
        );

        let resp = match rb.send().await {
            Ok(r) => r,
            Err(e) => {
                let kind = if e.is_timeout() { "请求超时" } else if e.is_connect() { "连接失败" } else { "网络错误" };
                tracing::warn!(
                    attempt = i, provider = %provider.name, model = %upstream_model,
                    key_id = %key.id, url = %url, timeout_ms = provider.timeout_ms, error = ?e,
                    "上游{}，冷却密钥并尝试下一候选", kind
                );
                failures.push(format!("{}({}): {} {}", provider.name, upstream_model, kind, e));
                last_status = 0;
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

        // 失败：读上游错误响应体（截断）便于排查，再冷却密钥、尝试下一候选（冷却到期后 pick_key 自动恢复）
        let code = status.as_u16();
        last_status = code as i64;
        let body = resp.text().await.unwrap_or_default();
        let body_snippet = snippet(&body, 2048);
        tracing::warn!(
            attempt = i, provider = %provider.name, model = %upstream_model,
            key_id = %key.id, status = code, body = %body_snippet,
            "上游返回非 2xx，冷却密钥并尝试下一候选"
        );
        failures.push(format!("{}({}): HTTP {} {}", provider.name, upstream_model, code, body_snippet));
        let _ = store::mark_key_cooldown(&state.db, &key.id, epoch_secs() + COOLDOWN_SECS).await;
    }

    // 5) 全部失败：汇总各候选失败原因 + 记一条 failure
    let attempts_summary = failures.join(" | ");
    tracing::warn!(
        model = %requested_model, gateway_key = %gk.id,
        attempts = %attempts_summary,
        "所有候选均失败"
    );
    // 受 settings.log_body 控制：记录客户端原始请求体，便于排查请求格式问题（如 tool_calls 缺 tool 响应）
    let log_body = store::get_settings(&state.db).await.map(|s| s.log_body).unwrap_or(false);
    let mut err_msg = snippet(&attempts_summary, 1000);
    if log_body {
        let (roles, dangling) = request_tool_diag(&req_value);
        let req_text = String::from_utf8_lossy(&body).into_owned();
        tracing::warn!(
            model = %requested_model, gateway_key = %gk.id,
            msg_roles = %roles, dangling_tool_calls = %dangling,
            request = %snippet(&req_text, 4000),
            "客户端请求体（log_body 已开启）"
        );
        err_msg.push_str(&format!("｜请求诊断: roles={roles}, 悬空tool_calls={dangling}"));
        // 出口请求（转换后发给上游的），排查协议转换是否引入 tool_calls
        if let Some(up) = &last_upstream_body {
            let (out_roles, out_dangling) = request_tool_diag(up);
            let has_tc = up["messages"]
                .as_array()
                .map(|ms| ms.iter().any(|m| m.get("tool_calls").is_some()))
                .unwrap_or(false);
            tracing::warn!(
                model = %requested_model,
                out_roles = %out_roles, out_has_tool_calls = %has_tc, out_dangling = %out_dangling,
                "转换后发给上游的请求体"
            );
            err_msg.push_str(&format!("｜出口: roles={out_roles}, 含tool_calls={has_tc}"));
        }
    }
    let rc_fail = RecordCtx {
        db: state.db.clone(),
        gk_id: Some(gk.id.clone()),
        provider_id: last_provider_id.clone(),
        provider_name: last_provider_name.clone(),
        provider_protocol: last_provider_protocol.clone(),
        model: Some(requested_model.clone()),
        protocol: client_format,
        started,
    };
    record_one(&rc_fail, false, last_status, 0, 0, stream, Some(err_msg)).await;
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
    // 先读原始 body 再解析：解析失败时才能记录上游实际返回（否则 resp 被 json() 消费、body 丢失，无法排查）
    let body_bytes = match resp.bytes().await {
        Ok(b) => b,
        Err(e) => {
            tracing::warn!(
                provider = ?rc.provider_name, model = ?rc.model, gateway_key = ?rc.gk_id,
                error = %e, "读取上游响应体失败"
            );
            record_one(&rc, false, 502, 0, 0, false, Some(format!("读取上游响应体失败: {e}"))).await;
            return error_response(StatusCode::BAD_GATEWAY, "upstream_error", &format!("读取上游响应失败: {e}"));
        }
    };
    let body_text = String::from_utf8_lossy(&body_bytes).into_owned();
    match serde_json::from_slice::<Value>(&body_bytes) {
        Ok(up_json) => match parse_response_by(upstream, &up_json) {
            Ok(cr) => {
                record_one(&rc, true, 200, cr.usage.prompt_tokens, cr.usage.completion_tokens, false, None).await;
                return json_response(StatusCode::OK, &build_response_by(client, &cr));
            }
            Err(e) => {
                tracing::warn!(
                    provider = ?rc.provider_name, model = ?rc.model, gateway_key = ?rc.gk_id,
                    error = %e, body = %snippet(&up_json.to_string(), 2048),
                    "上游响应解析为 IR 失败（字段缺失/格式不符）"
                );
                record_one(&rc, false, 502, 0, 0, false, Some(format!("上游响应解析失败: {e}"))).await;
                return error_response(StatusCode::BAD_GATEWAY, "upstream_error", &format!("解析上游响应失败: {e}"));
            }
        },
        Err(json_err) => {
            // 非 JSON：兼容上游对非流式请求误返回 SSE，聚合事件流为非流式响应
            if body_text.contains("data:") {
                let mut sse = ps::SseParser::new();
                let mut dec = ps::decoder(upstream);
                let mut col = ps::StreamCollector::new();
                for ev in sse.push(&body_bytes) {
                    for ce in dec.push(&ev) {
                        col.push(ce);
                    }
                }
                let cr = col.finish();
                if !cr.content.is_empty() || cr.usage.completion_tokens > 0 {
                    tracing::info!(
                        provider = ?rc.provider_name, model = ?rc.model,
                        "上游以 SSE 响应非流式请求，已聚合为非流式返回"
                    );
                    record_one(&rc, true, 200, cr.usage.prompt_tokens, cr.usage.completion_tokens, false, None).await;
                    return json_response(StatusCode::OK, &build_response_by(client, &cr));
                }
            }
            tracing::warn!(
                provider = ?rc.provider_name, model = ?rc.model, gateway_key = ?rc.gk_id,
                error = %json_err, body = %snippet(&body_text, 2048),
                "上游响应非合法 JSON（2xx 但解析失败）"
            );
            record_one(&rc, false, 502, 0, 0, false, Some(format!("上游响应非合法 JSON｜{}", snippet(&body_text, 200)))).await;
            error_response(StatusCode::BAD_GATEWAY, "upstream_error", "解析上游响应失败")
        }
    }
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
        record_one(&rc, true, 200, prompt, completion, true, None).await;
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
async fn record_one(rc: &RecordCtx, success: bool, status: i64, prompt: u64, completion: u64, stream: bool, error: Option<String>) {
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
        error,
    };
    let _ = store::record_usage(&rc.db, &rec).await;
}

/// 截断字符串用于日志（避免超大响应体刷屏），UTF-8 安全。
fn snippet(s: &str, max: usize) -> String {
    let mut t: String = s.chars().take(max).collect();
    if s.chars().count() > max {
        t.push_str("...(truncated)");
    }
    t
}

/// 诊断客户端请求的 tool_calls 配对（兼容 OpenAI tool_calls 与 Anthropic content 块两种格式）。
/// 返回 (消息角色序列, 无响应的 tool_call_id 列表)。
fn request_tool_diag(v: &Value) -> (String, String) {
    let mut roles = Vec::new();
    let mut called: Vec<String> = Vec::new();
    let mut answered = std::collections::HashSet::new();
    if let Some(msgs) = v["messages"].as_array() {
        for m in msgs {
            let role = m["role"].as_str().unwrap_or("?");
            if role == "assistant" {
                // OpenAI: assistant.tool_calls[].id
                if let Some(tcs) = m["tool_calls"].as_array() {
                    for tc in tcs {
                        if let Some(id) = tc["id"].as_str() {
                            called.push(id.to_string());
                        }
                    }
                }
                // Anthropic: assistant.content[].tool_use.id
                if let Some(arr) = m["content"].as_array() {
                    for b in arr {
                        if b.get("type").and_then(|t| t.as_str()) == Some("tool_use") {
                            if let Some(id) = b["id"].as_str() {
                                called.push(id.to_string());
                            }
                        }
                    }
                }
            }
            roles.push(role.to_string());
            // OpenAI: role=tool 的 tool_call_id
            if role == "tool" {
                if let Some(id) = m["tool_call_id"].as_str() {
                    answered.insert(id.to_string());
                }
            }
            // Anthropic: 任意消息 content[].tool_result.tool_use_id
            if let Some(arr) = m["content"].as_array() {
                for b in arr {
                    if b.get("type").and_then(|t| t.as_str()) == Some("tool_result") {
                        if let Some(id) = b["tool_use_id"].as_str() {
                            answered.insert(id.to_string());
                        }
                    }
                }
            }
        }
    }
    let dangling: Vec<&str> = called
        .iter()
        .filter(|id| !answered.contains(id.as_str()))
        .map(|s| s.as_str())
        .collect();
    let dang = if dangling.is_empty() {
        "无".to_string()
    } else {
        format!("{} 个：{}", dangling.len(), dangling.join(","))
    };
    (format!("[{}]", roles.join(",")), dang)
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
