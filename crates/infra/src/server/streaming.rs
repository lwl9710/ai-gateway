//! 响应提交与流式管线：候选成功后按「流式/非流式 × 同协议透传/跨协议转换」四象限分派。

use axum::body::Body;
use axum::http::{header, StatusCode};
use axum::response::Response;
use bytes::Bytes;
use futures::StreamExt;
use gateway_core::Protocol;
use gateway_protocols::stream as ps;
use serde_json::Value;
use tokio_stream::wrappers::ReceiverStream;

use crate::store::{self, util::epoch_secs};

use super::headers::is_hop_by_hop;
use super::http_util::{error_response, json_response};
use super::policy::COOLDOWN_SECS;
use super::proto::{build_response_by, parse_response_by};
use super::record::{RecordCtx, record_one};
use super::record::snippet;

/// 候选成功后：按候选协议解码、客户端协议编码返回（流式 / 非流式），并记录用量。
/// 同协议（upstream == client）走透传路径：响应原样返回，旁路解析仅提取 usage。
pub(super) async fn commit_response(
    resp: reqwest::Response,
    upstream: Protocol,
    client: Protocol,
    stream: bool,
    rc: RecordCtx,
) -> Response {
    if stream {
        if upstream == client {
            return stream_passthrough(resp, upstream, rc);
        }
        return stream_convert(resp, upstream, client, rc);
    }
    if upstream == client {
        return passthrough_response(resp, upstream, rc).await;
    }
    // 先读原始 body 再解析：解析失败时才能记录上游实际返回（否则 resp 被 json() 消费、body 丢失，无法排查）
    let body_bytes = match resp.bytes().await {
        Ok(b) => b,
        Err(e) => {
            tracing::warn!(
                provider = ?rc.provider_name, model = ?rc.upstream_model, gateway_key = ?rc.gk_id,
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
                    provider = ?rc.provider_name, model = ?rc.upstream_model, gateway_key = ?rc.gk_id,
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
                        provider = ?rc.provider_name, model = ?rc.upstream_model,
                        "上游以 SSE 响应非流式请求，已聚合为非流式返回"
                    );
                    record_one(&rc, true, 200, &cr.usage, false, None).await;
                    return json_response(StatusCode::OK, &build_response_by(client, &cr));
                }
            }
            tracing::warn!(
                provider = ?rc.provider_name, model = ?rc.upstream_model, gateway_key = ?rc.gk_id,
                error = %json_err, body = %snippet(&body_text, 2048),
                "上游响应非合法 JSON（2xx 但解析失败）"
            );
            record_one(&rc, false, 502, &gateway_core::Usage::default(), false, Some(format!("上游响应非合法 JSON｜{}", snippet(&body_text, 200)))).await;
            error_response(StatusCode::BAD_GATEWAY, "upstream_error", "解析上游响应失败")
        }
    }
}

/// 同协议非流式透传：上游响应（状态码/头/体）原样返回，旁路解析仅提取 usage 记账。
/// 解析失败不阻断转发——透传语义下客户端拿到的就是上游原样，网关只旁观记账。
async fn passthrough_response(resp: reqwest::Response, upstream: Protocol, rc: RecordCtx) -> Response {
    let status = resp.status();
    let upstream_headers = resp.headers().clone();
    let body_bytes = match resp.bytes().await {
        Ok(b) => b,
        Err(e) => {
            tracing::warn!(
                provider = ?rc.provider_name, model = ?rc.upstream_model, gateway_key = ?rc.gk_id,
                error = %e, "读取上游响应体失败"
            );
            record_one(&rc, false, 502, &gateway_core::Usage::default(), false, Some(format!("读取上游响应体失败: {e}"))).await;
            return error_response(StatusCode::BAD_GATEWAY, "upstream_error", &format!("读取上游响应失败: {e}"));
        }
    };
    let mut usage = gateway_core::Usage::default();
    match serde_json::from_slice::<Value>(&body_bytes).ok().and_then(|v| parse_response_by(upstream, &v).ok()) {
        Some(cr) => usage = cr.usage,
        None => tracing::warn!(
            provider = ?rc.provider_name, model = ?rc.upstream_model, gateway_key = ?rc.gk_id,
            "同协议透传：上游响应解析 usage 失败，按 0 token 记账（响应仍原样返回客户端）"
        ),
    }
    record_one(&rc, true, status.as_u16() as i64, &usage, false, None).await;
    let mut out = Response::new(Body::from(body_bytes));
    *out.status_mut() = status;
    for (name, value) in upstream_headers.iter() {
        if is_hop_by_hop(name.as_str()) {
            continue;
        }
        out.headers_mut().append(name.clone(), value.clone());
    }
    out
}

/// 同协议流式透传：上游 SSE 字节原样转发，旁路 SseParser+decoder 仅收集 usage。
/// 上游中断时仍按客户端协议追加错误事件并冷却密钥（与转换路径语义一致）。
fn stream_passthrough(resp: reqwest::Response, upstream: Protocol, rc: RecordCtx) -> Response {
    let status = resp.status();
    let upstream_headers = resp.headers().clone();
    let mut sse = ps::SseParser::new();
    let mut dec = ps::decoder(upstream);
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
            // 先转发原始字节再旁路解析：解析仅供记账，不影响客户端拿到的上游原样内容
            if tx.send(Ok(bytes.clone())).await.is_err() {
                return; // 客户端断开，不记录
            }
            for ev in sse.push(&bytes) {
                for ce in dec.push(&ev) {
                    if let gateway_core::ChatEvent::Usage(u) = &ce {
                        usage = u.clone();
                    }
                }
            }
        }
        if let Some(err) = upstream_err {
            tracing::warn!(
                provider = ?rc.provider_name, model = ?rc.upstream_model, gateway_key = ?rc.gk_id,
                error = %err, "上游流式响应中断，记为失败"
            );
            let _ = tx.send(Ok(stream_error_sse(upstream, "上游请求超时，响应中断"))).await;
            if rc.cooldown_on {
                if let Some(kid) = &rc.key_id {
                    let _ = store::mark_key_cooldown(&rc.db, kid, epoch_secs() + COOLDOWN_SECS).await;
                }
            }
            record_one(&rc, false, 0, &usage, true, Some(err)).await;
            return; // 流已断，不再发送 finish
        }
        record_one(&rc, true, status.as_u16() as i64, &usage, true, None).await;
    });
    let body = Body::from_stream(ReceiverStream::new(rx));
    let mut out = Response::new(body);
    *out.status_mut() = status;
    for (name, value) in upstream_headers.iter() {
        if is_hop_by_hop(name.as_str()) {
            continue;
        }
        out.headers_mut().append(name.clone(), value.clone());
    }
    let hs = out.headers_mut();
    if !hs.contains_key(header::CONTENT_TYPE) {
        hs.insert(header::CONTENT_TYPE, "text/event-stream".parse().unwrap());
    }
    if !hs.contains_key(header::CACHE_CONTROL) {
        hs.insert(header::CACHE_CONTROL, "no-cache".parse().unwrap());
    }
    out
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
                provider = ?rc.provider_name, model = ?rc.upstream_model, gateway_key = ?rc.gk_id,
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
