//! HTTP server：axum 路由、候选循环 + 故障转移、用量记录。
//!
//! Phase 4：每次请求记录一条 usage（成功记真实 token + 费用；全失败记 failure）。

use std::path::PathBuf;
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
    /// 订阅用量抓取专用 client：关闭自动重定向（Policy::none），手动跟随 3xx，
    /// 让每跳都能重设 Cookie 请求头、避免跨主机跳转丢凭据 / 响应污染 jar。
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
            .unwrap_or_else(|_| reqwest::Client::new());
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

async fn models(State(state): State<Arc<AppState>>) -> impl IntoResponse {
    // 外部工具（Cursor / Cline / ChatBox 等）拉取模型列表：返回网关实际可路由的别名，
    // 而非写死。模型 = 启用的路由规则别名（见 resolve_candidates 的匹配逻辑）。
    let entries = store::list_models(&state.db).await.unwrap_or_else(|e| {
        tracing::warn!(error = %e, "list models failed; 返回空列表");
        Vec::new()
    });
    let data: Vec<Value> = entries
        .into_iter()
        .map(|m| {
            serde_json::json!({
                "id": m.id,
                "object": "model",
                "created": m.created,
                "owned_by": m.owned_by.unwrap_or_else(|| "gateway".to_string()),
            })
        })
        .collect();
    let body = serde_json::json!({ "object": "list", "data": data });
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

/// 计算密钥冷却到期时间戳（Unix 秒）。
/// 优先取上游 429 的 `Retry-After` 头：支持秒数与 HTTP-date 两种形式，
/// 均上限 COOLDOWN_SECS 以免上游返回异常值导致密钥被过长冻结；
/// 无该头或解析失败则用固定 COOLDOWN_SECS。
fn cooldown_until(resp: &reqwest::Response) -> i64 {
    let now = epoch_secs();
    if let Some(ra) = resp.headers().get(reqwest::header::RETRY_AFTER) {
        if let Ok(s) = ra.to_str() {
            let trimmed = s.trim();
            // 秒数形式（最常见）
            if let Ok(secs) = trimmed.parse::<i64>() {
                return now + secs.clamp(1, COOLDOWN_SECS);
            }
            // HTTP-date 形式（RFC 7231）
            if let Ok(t) = httpdate::parse_http_date(trimmed) {
                if let Ok(dur) = t.duration_since(std::time::UNIX_EPOCH) {
                    return now + (dur.as_secs() as i64 - now).clamp(1, COOLDOWN_SECS);
                }
            }
        }
    }
    now + COOLDOWN_SECS
}

/// 判断该 HTTP 状态码是否应冷却密钥。
/// 仅在"密钥可能有问题 / 被限流"时冷却，避免请求格式等客户端错误（400/404 等）
/// 误冻密钥——这类错误换密钥重试结果相同，且非密钥责任，冷却会牵连正当请求。
/// - 401/403：鉴权失败（密钥失效/越权）→ 冷却
/// - 408：上游请求超时 → 冷却
/// - 429：限流 → 冷却（尊重 Retry-After）
/// - 5xx：上游/网关错误 → 冷却
/// - 其它（400/404/422 等）：客户端请求问题 → 不冷却
fn should_cooldown_status(code: u16) -> bool {
    matches!(code, 401 | 403 | 408 | 429) || (500..=599).contains(&code)
}

/// 判断该 HTTP 状态码是否值得**同候选重试**（区别于跨候选故障转移）。
/// - 5xx：上游/网关瞬时错误，换同 key 重试可能恢复 → 可重试
/// - 429：限流，需尊重 Retry-After 冷却而非立即重打 → 不重试（走冷却）
/// - 4xx 其它（400/404/401/403 等）：请求/密钥问题，重试结果相同 → 不重试
fn retryable_status(code: u16) -> bool {
    (500..=599).contains(&code)
}

/// 第 `attempt` 次重试（1-based）前的指数退避时长：`base * 2^(attempt-1)` 毫秒。
/// attempt=0 表示首次发送，不退避。u64 溢出时回退到 base（实际 config 不会触达）。
fn backoff_ms(base: u64, attempt: u32) -> u64 {
    if attempt == 0 || base == 0 {
        return 0;
    }
    base.saturating_mul(2u64.saturating_pow(attempt.saturating_sub(1)))
}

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

    // 2.5) 模型校验：未配置的模型直接拒绝（不回退到首个 provider，也不消耗上游配额）
    match store::model_is_configured(&state.db, &requested_model).await {
        Ok(true) => {}
        Ok(false) => {
            return error_response(
                StatusCode::NOT_FOUND,
                "model_not_found",
                &format!("模型未配置：{requested_model}（请在「路由」中添加该别名）"),
            );
        }
        Err(e) => tracing::warn!(error = %e, model = %requested_model, "model_is_configured 查询失败，跳过校验"),
    }

    // 3) 解析候选
    let (mut candidates, strategy) = match store::resolve_candidates(&state.db, &requested_model).await {
        Ok(c) => c,
        Err(e) => {
            tracing::error!(error = %e, "resolve candidates failed");
            return error_response(StatusCode::INTERNAL_SERVER_ERROR, "internal_error", "内部错误");
        }
    };
    if candidates.is_empty() {
        return error_response(StatusCode::SERVICE_UNAVAILABLE, "no_provider", "无可用上游供应商/密钥");
    }
    // round-robin：按内存计数器轮转起点（基序列为 position 升序，由 resolve_candidates 给出）。
    // 仅旋转起点，故障转移顺序仍为基序列顺序；单机自用，重启归零。
    if strategy.as_deref() == Some("round-robin") && candidates.len() > 1 {
        let len = candidates.len();
        let n = {
            let mut map = state.rr_index.lock().expect("rr_index poisoned");
            let e = map.entry(requested_model.clone()).or_insert(0);
            let cur = *e;
            *e = cur.wrapping_add(1);
            cur
        };
        candidates.rotate_left(n % len);
    }
    // 一次性取设置：密钥冷却开关 + 同候选重试退避参数。
    let settings = store::get_settings(&state.db).await.ok();
    let cooldown_on = settings.as_ref().map(|s| s.key_cooldown_enabled).unwrap_or(true);
    let retry_max = settings.as_ref().map(|s| s.retry_max).unwrap_or(2).max(0) as u32;
    let retry_base_ms = settings.as_ref().map(|s| s.retry_base_ms).unwrap_or(500).max(0) as u64;
    let attempts = candidates.len().min(MAX_ATTEMPTS);
    let mut failures: Vec<String> = Vec::with_capacity(attempts);
    let mut last_provider_id: Option<String> = None;
    let mut last_provider_name: Option<String> = None;
    let mut last_provider_protocol: Option<String> = None;
    let mut last_status: i64 = 0;
    let mut last_upstream_body: Option<Value> = None;

    // 4) 候选循环 + 故障转移（候选内对 5xx/网络错有界重试 + 指数退避）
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
        // 加载该 provider 绑定的出站环境（无绑定/查询失败不阻断转发，仅降级为无环境）
        let environment = match store::get_environment(&state.db, provider.environment_id.as_deref()).await {
            Ok(f) => f,
            Err(e) => {
                tracing::warn!(provider = %provider.name, error = %e, "读取环境失败，跳过");
                None
            }
        };
        // 记录“最后实际尝试的上游”，用于全失败日志的 provider 归属与状态
        last_provider_id = Some(provider.id.clone());
        last_provider_name = Some(provider.name.clone());
        last_provider_protocol = Some(upstream_protocol.as_str().to_string());

        let url = upstream_path(provider, upstream_protocol);
        // 同协议原样透传：客户端 body 只改写 model 别名为上游模型名，其余字段（含
        // cache_control / metadata / user 等 IR 白名单之外的键）原样转发给上游，
        // 不做 IR 往返——保住 prompt caching 标记等能力字段。跨协议仍走 IR 重建。
        let upstream_req = if client_format == upstream_protocol {
            let mut raw = req_value.clone();
            if raw.is_object() {
                raw["model"] = Value::String(upstream_model.clone());
            }
            raw
        } else {
            let mut ir2 = ir.clone();
            ir2.model = upstream_model.clone();
            build_request_by(upstream_protocol, &ir2)
        };
        last_upstream_body = Some(upstream_req.clone());

        // 同候选重试：attempt 0 为首次发送，1..=retry_max 为重试。
        // 仅对可重试错误（5xx / 网络错 / 超时）重试并指数退避；
        // 429 / 4xx / 2xx 各走既定路径（冷却或返回），不进重试。
        'retry: for attempt in 0..=retry_max {
            if attempt > 0 {
                let ms = backoff_ms(retry_base_ms, attempt);
                tracing::debug!(
                    attempt, provider = %provider.name, model = %upstream_model,
                    key_id = %key.id, backoff_ms = ms, "上游瞬时错误，指数退避后重试"
                );
                if ms > 0 {
                    tokio::time::sleep(Duration::from_millis(ms)).await;
                }
            }
            // 每次重试重建 RequestBuilder：send() 消费 builder，无法复用。
            let mut builder = state
                .http
                .post(&url)
                .header(header::CONTENT_TYPE, "application/json")
                .body(upstream_req.to_string());
            // timeout_ms = 0 表示不限超时（不设 per-request timeout，可无限等待，适合长流式）
            if provider.timeout_ms > 0 {
                builder = builder.timeout(Duration::from_millis(provider.timeout_ms.max(1000) as u64));
            }
            let rb = apply_auth(builder, upstream_protocol, &secret);
            let rb = apply_environment(rb, environment.as_ref(), &secret);

            let resp = match rb.send().await {
                Ok(r) => r,
                Err(e) => {
                    let kind = if e.is_timeout() { "请求超时" } else if e.is_connect() { "连接失败" } else { "网络错误" };
                    // 网络错可重试；若已达最后一次尝试则放弃此候选：冷却密钥并走下一候选
                    if attempt < retry_max {
                        tracing::warn!(
                            attempt, provider = %provider.name, model = %upstream_model,
                            key_id = %key.id, error = ?e, "上游{}，将退避重试", kind
                        );
                        continue 'retry;
                    }
                    tracing::warn!(
                        attempt = i, provider = %provider.name, model = %upstream_model,
                        key_id = %key.id, url = %url, timeout_ms = provider.timeout_ms, error = ?e,
                        "上游{}，冷却密钥并尝试下一候选", kind
                    );
                    failures.push(format!("{}({}): {} {}", provider.name, upstream_model, kind, e));
                    last_status = 0;
                    if cooldown_on { let _ = store::mark_key_cooldown(&state.db, &key.id, epoch_secs() + COOLDOWN_SECS).await; }
                    break 'retry;
                }
            };
            let status = resp.status();
            if status.is_success() {
                tracing::info!(attempt = i, provider = %provider.name, model = %upstream_model, stream, upstream = upstream_protocol.as_str(), "candidate ok");
                let rc = RecordCtx {
                    db: state.db.clone(),
                    gk_id: Some(gk.id.clone()),
                    key_id: Some(key.id.clone()),
                    provider_id: Some(provider.id.clone()),
                    provider_name: Some(provider.name.clone()),
                    provider_protocol: Some(upstream_protocol.as_str().to_string()),
                    model: Some(upstream_model.clone()),
                    protocol: client_format,
                    started,
                    started_ts: epoch_secs(),
                    cooldown_on,
                };
                return commit_response(resp, upstream_protocol, client_format, stream, rc).await;
            }

            // 非 2xx：读上游错误响应体（截断）便于排查，再决定是否冷却密钥、尝试下一候选
            let code = status.as_u16();
            let cd_until = cooldown_until(&resp);
            last_status = code as i64;
            let body = resp.text().await.unwrap_or_default();
            let body_snippet = snippet(&body, 2048);
            // 可重试的 5xx：未达上限则退避重试，不在此冷却（重试期间仍用同 key）。
            if retryable_status(code) && attempt < retry_max {
                tracing::warn!(
                    attempt, provider = %provider.name, model = %upstream_model,
                    key_id = %key.id, status = code, body = %body_snippet,
                    "上游 5xx，将退避重试"
                );
                continue 'retry;
            }
            // 已放弃重试（429/4xx 或 5xx 用尽）：按是否冷却决定，并尝试下一候选。
            // 仅在密钥/限流相关状态码上冷却（见 should_cooldown_status）；
            // 400/404 等客户端错误不冷却，但仍尝试下一候选（跨 provider 可能格式容忍不同）。
            let cool = cooldown_on && should_cooldown_status(code);
            tracing::warn!(
                attempt = i, provider = %provider.name, model = %upstream_model,
                key_id = %key.id, status = code, cool_down = cool, body = %body_snippet,
                "上游返回非 2xx，尝试下一候选"
            );
            failures.push(format!("{}({}): HTTP {} {}", provider.name, upstream_model, code, body_snippet));
            if cool { let _ = store::mark_key_cooldown(&state.db, &key.id, cd_until).await; }
            break 'retry;
        }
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
        key_id: None,
        provider_id: last_provider_id.clone(),
        provider_name: last_provider_name.clone(),
        provider_protocol: last_provider_protocol.clone(),
        model: Some(requested_model.clone()),
        protocol: client_format,
        started,
        started_ts: epoch_secs(),
        cooldown_on,
    };
    record_one(&rc_fail, false, last_status, &gateway_core::Usage::default(), stream, Some(err_msg)).await;
    error_response(
        StatusCode::BAD_GATEWAY,
        "all_candidates_failed",
        &format!("所有候选均失败｜{}", snippet(&attempts_summary, 300)),
    )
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
            record_one(&rc, false, 502, &gateway_core::Usage::default(), false, Some(format!("读取上游响应体失败: {e}"))).await;
            return error_response(StatusCode::BAD_GATEWAY, "upstream_error", &format!("读取上游响应失败: {e}"));
        }
    };
    let body_text = String::from_utf8_lossy(&body_bytes).into_owned();
    match serde_json::from_slice::<Value>(&body_bytes) {
        Ok(up_json) => match parse_response_by(upstream, &up_json) {
            Ok(cr) => {
                record_one(&rc, true, 200, &cr.usage, false, None).await;
                json_response(StatusCode::OK, &build_response_by(client, &cr))
            }
            Err(e) => {
                tracing::warn!(
                    provider = ?rc.provider_name, model = ?rc.model, gateway_key = ?rc.gk_id,
                    error = %e, body = %snippet(&up_json.to_string(), 2048),
                    "上游响应解析为 IR 失败（字段缺失/格式不符）"
                );
                record_one(&rc, false, 502, &gateway_core::Usage::default(), false, Some(format!("上游响应解析失败: {e}"))).await;
                error_response(StatusCode::BAD_GATEWAY, "upstream_error", &format!("解析上游响应失败: {e}"))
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
                    record_one(&rc, true, 200, &cr.usage, false, None).await;
                    return json_response(StatusCode::OK, &build_response_by(client, &cr));
                }
            }
            tracing::warn!(
                provider = ?rc.provider_name, model = ?rc.model, gateway_key = ?rc.gk_id,
                error = %json_err, body = %snippet(&body_text, 2048),
                "上游响应非合法 JSON（2xx 但解析失败）"
            );
            record_one(&rc, false, 502, &gateway_core::Usage::default(), false, Some(format!("上游响应非合法 JSON｜{}", snippet(&body_text, 200)))).await;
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
        let mut usage = gateway_core::Usage::default();
        let mut st = resp.bytes_stream();
        // 上游流是否中途出错（超时 / 连接断开）。出错时不能记成 200 成功。
        let mut upstream_err: Option<String> = None;
        while let Some(chunk) = st.next().await {
            let bytes = match chunk {
                Ok(b) => b,
                Err(e) => {
                    upstream_err = Some(format!("流式响应中断: {e}"));
                    break;
                }
            };
            for ev in sse.push(&bytes) {
                for ce in dec.push(&ev) {
                    if let gateway_core::ChatEvent::Usage(u) = &ce {
                        usage = u.clone();
                    }
                    for b in enc.push(ce) {
                        if tx.send(Ok(b)).await.is_err() {
                            return; // 客户端断开，不记录
                        }
                    }
                }
            }
        }
        if let Some(err) = upstream_err {
            tracing::warn!(
                provider = ?rc.provider_name, model = ?rc.model, gateway_key = ?rc.gk_id,
                error = %err, "上游流式响应中断，记为失败"
            );
            // 向调用方推送一条错误事件，避免客户端收到空流后误报「模型未返回任何内容」
            let _ = tx.send(Ok(stream_error_sse(client, "上游请求超时，响应中断"))).await;
            // 流中途失败（连接断开 / 超时）同样冷却密钥，与非流式网络错误分支保持一致。
            // 流式无 Retry-After，用固定 COOLDOWN_SECS。
            if rc.cooldown_on {
                if let Some(kid) = &rc.key_id {
                    let _ = store::mark_key_cooldown(&rc.db, kid, epoch_secs() + COOLDOWN_SECS).await;
                }
            }
            record_one(&rc, false, 0, &usage, true, Some(err)).await;
            return; // 流已断，不再发送 finish
        }
        for b in enc.finish() {
            if tx.send(Ok(b)).await.is_err() {
                return;
            }
        }
        record_one(&rc, true, 200, &usage, true, None).await;
    });
    let body = Body::from_stream(ReceiverStream::new(rx));
    let mut out = Response::new(body);
    *out.status_mut() = StatusCode::OK;
    out.headers_mut().insert(header::CONTENT_TYPE, "text/event-stream".parse().unwrap());
    out.headers_mut().insert(header::CACHE_CONTROL, "no-cache".parse().unwrap());
    out
}

/// 按客户端协议生成一条「错误」SSE 事件：流式响应中途失败时推给调用方，
/// 否则客户端只收到空/截断的流，会误报「模型未返回任何内容」。
fn stream_error_sse(client: Protocol, message: &str) -> Bytes {
    let safe = message.replace('\n', " ");
    let body = match client {
        Protocol::Openai => format!(
            "data: {}\n\ndata: [DONE]\n\n",
            serde_json::json!({ "error": { "message": safe, "type": "upstream_timeout", "code": "timeout" } })
        ),
        Protocol::Anthropic => format!(
            "event: error\ndata: {}\n\n",
            serde_json::json!({ "type": "error", "error": { "type": "timeout_error", "message": safe } })
        ),
    };
    body.into()
}

/// 用量记录上下文。
struct RecordCtx {
    db: SqlitePool,
    gk_id: Option<String>,
    key_id: Option<String>,
    provider_id: Option<String>,
    provider_name: Option<String>,
    provider_protocol: Option<String>,
    model: Option<String>,
    protocol: Protocol,
    started: Instant,
    // 请求到达时刻（Unix 秒）。落库 ts 用它而非 record_one 执行时刻，
    // 否则跨 UTC 午夜的长流式请求会算进第二天。
    started_ts: i64,
    // 是否启用密钥冷却（流式任务在中途失败时据此决定是否冷却，与非流式分支保持一致）
    cooldown_on: bool,
}

/// 记录一条用量（查单价算费用）。
async fn record_one(rc: &RecordCtx, success: bool, status: i64, usage: &gateway_core::Usage, stream: bool, error: Option<String>) {
    let model = rc.model.as_deref().unwrap_or("");
    let cost = store::get_pricing(&rc.db, model)
        .await
        .ok()
        .flatten()
        .map(|p| gateway_core::compute_cost(&p, usage))
        .unwrap_or(0.0);
    let rec = UsageRecord {
        // ts 用请求到达时刻（started_ts）：完成时刻会把跨 UTC 午夜的长流式请求记到第二天。
        ts: rc.started_ts,
        gateway_key_id: rc.gk_id.clone(),
        provider_id: rc.provider_id.clone(),
        provider_name: rc.provider_name.clone(),
        provider_protocol: rc.provider_protocol.clone(),
        model: rc.model.clone(),
        protocol: rc.protocol.as_str().to_string(),
        prompt_tokens: usage.prompt_tokens,
        completion_tokens: usage.completion_tokens,
        cache_creation_tokens: usage.cache_creation_tokens,
        cache_read_tokens: usage.cache_read_tokens,
        cost_usd: cost,
        latency_ms: rc.started.elapsed().as_millis() as i64,
        status,
        success,
        stream,
        error,
    };
    if let Err(e) = store::record_usage(&rc.db, &rec).await {
        // 不阻断主响应，但落日志便于排查（如 schema 列缺失、磁盘/锁问题）
        tracing::warn!(
            gateway_key = ?rc.gk_id, provider = ?rc.provider_name, model = ?rc.model,
            error = %e, "记录请求用量失败"
        );
    }
    // 成功完成才计入密钥使用次数（故障转移中被跳过的候选不计数）
    if success {
        if let Some(kid) = &rc.key_id {
            if let Err(e) = store::incr_key_usage(&rc.db, kid).await {
                tracing::warn!(key_id = %kid, error = %e, "递增密钥使用计数失败");
            }
        }
    }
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

/// 环境头保护名单：鉴权/传输层关键头，环境配置命中即跳过。
/// reqwest 0.12 的 RequestBuilder::header() 是 append 语义（HeaderMap::append），
/// 同名头会重复发送（如两个 x-api-key）直接损坏请求；若上游实现改为 insert
/// 语义则会覆盖真实密钥。两种情况都必须拦截，此处为权威过滤点（UI 校验仅是提示）。
const PROTECTED_HEADER_NAMES: &[&str] = &[
    "content-type",
    "content-length",
    "authorization",
    "x-api-key",
    "anthropic-version",
    "host",
    "cookie",
    "connection",
    "transfer-encoding",
    "accept-encoding",
];

/// 应用环境请求头。在 apply_auth 之后、send() 之前调用。
/// 保护名单（大小写不敏感）命中跳过并 warn；非法头名/值（DB 被手工改坏等）静默跳过。
/// 头值中的 `{key}` 占位符替换为当次选中的供应商密钥（密钥池轮换时每次尝试各自代入）。
fn apply_environment(
    rb: reqwest::RequestBuilder,
    env: Option<&crate::models::EnvironmentRow>,
    secret: &str,
) -> reqwest::RequestBuilder {
    use std::collections::BTreeMap;
    let Some(env) = env else { return rb };
    let Ok(map) = serde_json::from_str::<BTreeMap<String, String>>(&env.headers) else {
        tracing::warn!(environment = %env.name, "环境 headers 非合法 JSON，跳过");
        return rb;
    };
    let mut rb = rb;
    for (name, value) in map {
        if PROTECTED_HEADER_NAMES.iter().any(|p| p.eq_ignore_ascii_case(name.trim())) {
            tracing::warn!(environment = %env.name, header = %name, "环境头命中保护名单，跳过");
            continue;
        }
        let value = value.replace("{key}", secret);
        if let (Ok(hn), Ok(hv)) = (
            reqwest::header::HeaderName::from_bytes(name.trim().as_bytes()),
            reqwest::header::HeaderValue::from_str(&value),
        ) {
            rb = rb.header(hn, hv);
        } else {
            tracing::warn!(environment = %env.name, header = %name, "环境头名/值非法，跳过");
        }
    }
    rb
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

#[cfg(test)]
mod tests {
    use super::{backoff_ms, retryable_status, should_cooldown_status};

    #[test]
    fn backoff_progression_is_exponential() {
        // 首次发送不退避；重试按 base * 2^(attempt-1) 翻倍
        assert_eq!(backoff_ms(500, 0), 0);
        assert_eq!(backoff_ms(500, 1), 500);
        assert_eq!(backoff_ms(500, 2), 1000);
        assert_eq!(backoff_ms(500, 3), 2000);
        assert_eq!(backoff_ms(0, 3), 0);
        // 防溢出：saturating_mul 在极大 attempt 下封顶为 u64::MAX 而不回绕成小值
        assert_eq!(backoff_ms(1_000_000, 30), 1_000_000u64.saturating_mul(1 << 29));
    }

    #[test]
    fn retryable_only_5xx() {
        // 5xx 可重试
        assert!(retryable_status(500));
        assert!(retryable_status(502));
        assert!(retryable_status(599));
        // 429 走冷却不重试（尊重 Retry-After）
        assert!(!retryable_status(429));
        // 4xx 客户端错误不重试
        assert!(!retryable_status(400));
        assert!(!retryable_status(404));
        assert!(!retryable_status(401));
    }

    #[test]
    fn cooldown_vs_retryable_orthogonal() {
        // 5xx：既冷却又可重试（先重试，用尽后再冷却）
        assert!(should_cooldown_status(503) && retryable_status(503));
        // 429：冷却但不重试（直接冷却切下一候选）
        assert!(should_cooldown_status(429) && !retryable_status(429));
        // 400：既不冷却也不重试（仅切下一候选）
        assert!(!should_cooldown_status(400) && !retryable_status(400));
    }
}
