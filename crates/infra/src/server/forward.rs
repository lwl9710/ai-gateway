//! 统一转发主流程：认证 → 解析 IR → resolve_candidates → 候选循环(故障转移) → 记录用量。
//!
//! Phase 4：每次请求记录用量（成功记真实 token + 费用）。
//! Phase 5：候选级记录——每个候选尝试（含跳过 / 网络错误 / 非 2xx）各落一行，
//! 最后一个候选的失败行即该请求的最终结果行（is_final=1），统计聚合只计 final 行。

use std::sync::Arc;
use std::time::{Duration, Instant};

use axum::body::Body;
use axum::extract::State;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::Response;
use bytes::Bytes;
use gateway_core::Protocol;
use serde_json::Value;

use crate::models::ProviderRow;
use crate::server::AppState;
use crate::store::{self, util::epoch_secs};

use super::headers::{build_upstream_headers, upstream_path};
use super::http_util::{error_response, extract_gateway_key};
use super::policy::{
    MAX_ATTEMPTS, COOLDOWN_SECS, backoff_ms, cooldown_until, retryable_status, should_cooldown_status,
};
use super::proto::{build_request_by, parse_request_by};
use super::record::{RecordCtx, record_one, request_tool_diag, snippet};
use super::streaming::commit_response;

pub(super) async fn forward(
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
    let started_ts = epoch_secs();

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

    // 2.5) 模型校验：未配置的模型直接拒绝（不回退到首个 provider，也不消耗上游配额）。
    // 拒绝同样入库（is_final=true）：日志页可见客户端打到了未配置别名，而不是无声消失。
    match store::model_is_configured(&state.db, &requested_model).await {
        Ok(true) => {}
        Ok(false) => {
            let msg = format!("模型未配置：{requested_model}（请在「路由」中添加该别名）");
            let rc = RecordCtx {
                db: state.db.clone(),
                gk_id: Some(gk.id.clone()),
                key_id: None,
                provider_id: None,
                provider_name: None,
                provider_protocol: None,
                requested_model: Some(requested_model.clone()),
                upstream_model: None,
                protocol: client_format,
                started,
                started_ts,
                cooldown_on: false,
                is_final: true,
            };
            record_one(&rc, false, 404, &gateway_core::Usage::default(), stream, Some(msg.clone())).await;
            return error_response(StatusCode::NOT_FOUND, "model_not_found", &msg);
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
        // 别名已配置但无可用上游（provider/密钥全禁用等）：入库留痕，便于与「模型未配置」区分
        let rc = RecordCtx {
            db: state.db.clone(),
            gk_id: Some(gk.id.clone()),
            key_id: None,
            provider_id: None,
            provider_name: None,
            provider_protocol: None,
            requested_model: Some(requested_model.clone()),
            upstream_model: None,
            protocol: client_format,
            started,
            started_ts,
            cooldown_on: false,
            is_final: true,
        };
        record_one(&rc, false, 503, &gateway_core::Usage::default(), stream, Some("无可用上游供应商/密钥".into())).await;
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
    let mut last_upstream_body: Option<Value> = None;
    // 最后一次「到达上游」的错误响应（状态码 / content-type / 截断体），
    // 全候选失败时原样透传给客户端，让客户端 SDK 解析到真实的上游错误格式。
    let mut last_upstream_error: Option<(StatusCode, Option<header::HeaderValue>, Bytes)> = None;

    // 构造候选级记录上下文：每个候选尝试（含跳过）各落一行。
    // is_final 仅当该候选是最后一次尝试时为 true——全失败时最后一行即请求最终结果行，
    // 统计按客户端请求口径只聚合 final 行；成功行恒为 final。
    let mk_rc = |key_id: Option<&str>,
                 provider: &ProviderRow,
                 upstream_protocol: Protocol,
                 upstream_model: &str,
                 started: Instant,
                 is_final: bool| RecordCtx {
        db: state.db.clone(),
        gk_id: Some(gk.id.clone()),
        key_id: key_id.map(|s| s.to_string()),
        provider_id: Some(provider.id.clone()),
        provider_name: Some(provider.name.clone()),
        provider_protocol: Some(upstream_protocol.as_str().to_string()),
        requested_model: Some(requested_model.clone()),
        upstream_model: Some(upstream_model.to_string()),
        protocol: client_format,
        started,
        started_ts,
        cooldown_on,
        is_final,
    };

    // 4) 候选循环 + 故障转移（候选内对 5xx/网络错有界重试 + 指数退避）
    for (i, (provider, upstream_model)) in candidates.iter().take(attempts).enumerate() {
        let upstream_protocol = Protocol::parse(&provider.protocol).unwrap_or(Protocol::Openai);
        // 候选自身耗时起点：候选级行的 latency 只计本候选（含其内部重试），不含此前故障转移耗时
        let cand_started = Instant::now();
        let is_final_attempt = i + 1 == attempts;

        let key = match store::pick_key_for_provider(&state.db, &provider.id).await {
            Ok(Some(k)) => k,
            Ok(None) => {
                tracing::warn!(attempt = i, provider = %provider.name, "无可用密钥，跳过");
                failures.push(format!("{}({}): 无可用密钥(冷却中或未配置)", provider.name, upstream_model));
                let rc = mk_rc(None, provider, upstream_protocol, upstream_model, cand_started, is_final_attempt);
                record_one(&rc, false, 0, &gateway_core::Usage::default(), stream, Some("无可用密钥（冷却中或未配置）".into())).await;
                continue;
            }
            Err(e) => {
                tracing::warn!(attempt = i, provider = %provider.name, error = %e, "选取密钥失败，跳过");
                failures.push(format!("{}({}): 选取密钥失败", provider.name, upstream_model));
                let rc = mk_rc(None, provider, upstream_protocol, upstream_model, cand_started, is_final_attempt);
                record_one(&rc, false, 0, &gateway_core::Usage::default(), stream, Some(format!("选取密钥失败: {e}"))).await;
                continue;
            }
        };
        let secret = match state.crypto.decrypt(&key.secret_cipher, &key.secret_nonce) {
            Ok(s) => String::from_utf8(s).unwrap_or_default(),
            Err(e) => {
                tracing::warn!(attempt = i, provider = %provider.name, error = %e, "密钥解密失败，跳过");
                failures.push(format!("{}({}): 密钥解密失败", provider.name, upstream_model));
                let rc = mk_rc(None, provider, upstream_protocol, upstream_model, cand_started, is_final_attempt);
                record_one(&rc, false, 0, &gateway_core::Usage::default(), stream, Some("密钥解密失败".into())).await;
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

        let url = upstream_path(provider, upstream_protocol);
        // 同协议原样透传：客户端 body 只改写 model 别名为上游模型名，其余字段（含
        // cache_control / metadata / user 等 IR 白名单之外的键）原样转发给上游，
        // 不做 IR 往返——保住 prompt caching 标记等能力字段。跨协议仍走 IR 重建。
        let upstream_req = if client_format == upstream_protocol {
            let mut raw = req_value.clone();
            if raw.is_object() {
                raw["model"] = Value::String(upstream_model.clone());
                // OpenAI→OpenAI 流式透传：客户端未带 stream_options 时上游按规范每个
                // chunk 回 usage:null，成功请求会记 0 token——与跨协议 build_request
                // 的注入对齐（openai.rs::build_request）。客户端已显式设置时尊重原值。
                if stream
                    && client_format == Protocol::Openai
                    && raw.get("stream_options").map(|o| !o.is_object()).unwrap_or(true)
                {
                    raw["stream_options"] = serde_json::json!({ "include_usage": true });
                }
            }
            raw
        } else {
            let mut ir2 = ir.clone();
            ir2.model = upstream_model.clone();
            build_request_by(upstream_protocol, &ir2)
        };
        last_upstream_body = Some(upstream_req.clone());

        // 出站请求头：同协议透传客户端头（剔除网关凭据/逐跳头），供应商密钥替换鉴权头，
        // 环境头最后覆盖。候选内所有重试固定复用（密钥/环境不随重试变化）。
        let out_headers = build_upstream_headers(
            &headers,
            client_format == upstream_protocol,
            upstream_protocol,
            &secret,
            environment.as_ref(),
        );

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
                .headers(out_headers.clone())
                .body(upstream_req.to_string());
            // timeout_ms = 0 表示不限超时（不设 per-request timeout，可无限等待，适合长流式）
            if provider.timeout_ms > 0 {
                builder = builder.timeout(Duration::from_millis(provider.timeout_ms.max(1000) as u64));
            }

            let resp = match builder.send().await {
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
                    let rc = mk_rc(Some(&key.id), provider, upstream_protocol, upstream_model, cand_started, is_final_attempt);
                    record_one(&rc, false, 0, &gateway_core::Usage::default(), stream, Some(format!("{kind}: {e}"))).await;
                    if cooldown_on { let _ = store::mark_key_cooldown(&state.db, &key.id, epoch_secs() + COOLDOWN_SECS).await; }
                    break 'retry;
                }
            };
            let status = resp.status();
            if status.is_success() {
                tracing::info!(attempt = i, provider = %provider.name, model = %upstream_model, stream, upstream = upstream_protocol.as_str(), "candidate ok");
                let rc = mk_rc(Some(&key.id), provider, upstream_protocol, upstream_model, cand_started, true);
                return commit_response(resp, upstream_protocol, client_format, stream, rc).await;
            }

            // 非 2xx：读上游错误响应体（截断）便于排查，再决定是否冷却密钥、尝试下一候选
            let code = status.as_u16();
            let cd_until = cooldown_until(&resp);
            let err_ct = resp.headers().get(header::CONTENT_TYPE).cloned();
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
            let rc = mk_rc(Some(&key.id), provider, upstream_protocol, upstream_model, cand_started, is_final_attempt);
            record_one(&rc, false, code as i64, &gateway_core::Usage::default(), stream, Some(format!("HTTP {code} {}", snippet(&body, 1000)))).await;
            if cool { let _ = store::mark_key_cooldown(&state.db, &key.id, cd_until).await; }
            // 留存最后到达上游的错误响应（64KB 截断防内存），全候选失败时原样透传
            let keep = body.len().min(64 * 1024);
            last_upstream_error = Some((status, err_ct, Bytes::from(body).slice(0..keep)));
            break 'retry;
        }
    }

    // 5) 全部失败：各候选的失败已在循环内逐条入库（最后一候选的行为 is_final=1，
    // 即该请求的最终结果行），此处只汇总原因返回客户端 + 写运行日志。
    let attempts_summary = failures.join(" | ");
    tracing::warn!(
        model = %requested_model, gateway_key = %gk.id,
        attempts = %attempts_summary,
        "所有候选均失败"
    );
    // 受 settings.log_body 控制：把客户端原始请求体写进运行日志，便于排查请求格式问题（如 tool_calls 缺 tool 响应）
    let log_body = store::get_settings(&state.db).await.map(|s| s.log_body).unwrap_or(false);
    if log_body {
        let (roles, dangling) = request_tool_diag(&req_value);
        let req_text = String::from_utf8_lossy(&body).into_owned();
        tracing::warn!(
            model = %requested_model, gateway_key = %gk.id,
            msg_roles = %roles, dangling_tool_calls = %dangling,
            request = %snippet(&req_text, 4000),
            "客户端请求体（log_body 已开启）"
        );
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
        }
    }
    // 有候选到达过上游：原样透传最后一次上游错误（状态码/头/体），客户端可解析真实错误格式；
    // 全部为网络错/无密钥等未达上游的失败：维持网关汇总错误。
    if let Some((status, ct, body)) = last_upstream_error {
        let mut out = Response::new(Body::from(body));
        *out.status_mut() = status;
        out.headers_mut().insert(
            header::CONTENT_TYPE,
            ct.unwrap_or_else(|| header::HeaderValue::from_static("application/json")),
        );
        return out;
    }
    error_response(
        StatusCode::BAD_GATEWAY,
        "all_candidates_failed",
        &format!("所有候选均失败｜{}", snippet(&attempts_summary, 300)),
    )
}
