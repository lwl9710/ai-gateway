//! 端到端：跨协议（客户端协议 ≠ 上游协议）链路完整性。覆盖：
//! 1. Anthropic 客户端（非流式）→ OpenAI 上游：请求 IR 重建为 OpenAI 格式、
//!    响应 IR 重建回 Anthropic 格式、usage 正确换算、客户端头不透传
//! 2. OpenAI 客户端（流式）→ Anthropic 上游：请求重建（max_tokens 默认注入）、
//!    SSE 事件逐个转换（message_start/delta → chat.completion.chunk）、usage 传递、
//!    Anthropic 鉴权头与默认版本号
//!
//! 与 passthrough.rs（同协议）互补，共同锁定两条链路的行为。

use std::sync::Arc;

use axum::http::HeaderMap;
use axum::{routing::post, Router};
use gateway_infra::crypto::Crypto;
use gateway_infra::{db, store, AppState};
use serde_json::{json, Value};

#[tokio::test]
async fn anthropic_client_nonstream_to_openai_upstream() {
    let pid = std::process::id();
    let db_path = std::env::temp_dir().join(format!("agw-xproto-a2o-{pid}.db"));
    let key_path = std::env::temp_dir().join(format!("agw-xproto-a2o-{pid}.key"));
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(&key_path);
    let crypto = Crypto::init(&key_path).unwrap();
    let pool = db::init_db(db_path.to_str().unwrap(), &crypto).await.unwrap();

    // mock OpenAI 上游：记录 headers + body，回 OpenAI completion
    let captured: Arc<tokio::sync::Mutex<Option<(HeaderMap, Value)>>> =
        Arc::new(tokio::sync::Mutex::new(None));
    let captured_up = captured.clone();
    let app = Router::new().route(
        "/v1/chat/completions",
        post(move |headers: HeaderMap, body: String| {
            let captured = captured_up.clone();
            async move {
                *captured.lock().await =
                    Some((headers, serde_json::from_str(&body).unwrap_or(Value::Null)));
                axum::Json(json!({
                    "id": "chatcmpl-x", "object": "chat.completion", "created": 0u64,
                    "model": "upstream-model-x",
                    "choices": [{"index": 0, "message": {"role": "assistant", "content": "ok"}, "finish_reason": "stop"}],
                    "usage": {"prompt_tokens": 5, "completion_tokens": 2, "total_tokens": 7}
                }))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.ok(); });

    let provider_id = store::create_provider(&pool, "mock", "openai", &format!("http://{addr}/v1"), None)
        .await
        .unwrap();
    store::add_provider_key(&pool, &crypto, &provider_id, "test", "sk-oai")
        .await
        .unwrap();
    store::create_route(
        &pool,
        "xproto-a2o",
        "priority",
        &[(provider_id, "upstream-model-x".to_string(), 1)],
    )
    .await
    .unwrap();
    let gw_key = store::create_gateway_key(&pool, "test").await.unwrap();

    let state = Arc::new(AppState::new(pool.clone(), crypto, std::env::temp_dir()));
    let gw_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gw_addr = gw_listener.local_addr().unwrap();
    let gw_app = gateway_infra::server::router(state);
    tokio::spawn(async move { axum::serve(gw_listener, gw_app).await.ok(); });

    // Anthropic 客户端请求（带 cookie，跨协议下不得透传到上游）
    let resp = reqwest::Client::new()
        .post(format!("http://{gw_addr}/v1/messages"))
        .bearer_auth(&gw_key)
        .header("cookie", "sid=leak-check")
        .header("anthropic-version", "2024-10-22")
        .json(&json!({
            "model": "xproto-a2o",
            "max_tokens": 64,
            "stream": false,
            "messages": [{"role": "user", "content": "hello"}]
        }))
        .send()
        .await
        .unwrap();

    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or(Value::Null);
    assert_eq!(status, 200, "跨协议转发应成功，resp={body}");
    // 响应重建为 Anthropic 格式
    assert_eq!(body["type"], "message", "应返回 Anthropic message 结构");
    assert_eq!(body["role"], "assistant");
    assert_eq!(body["content"][0]["type"], "text");
    assert_eq!(body["content"][0]["text"], "ok");
    assert_eq!(body["stop_reason"], "end_turn", "OpenAI stop → Anthropic end_turn");
    assert_eq!(body["usage"]["input_tokens"], 5, "usage 应换算为 Anthropic 字段");
    assert_eq!(body["usage"]["output_tokens"], 2);

    let (up_headers, up_body) = captured.lock().await.clone().expect("上游应收到请求");
    // 请求重建为 OpenAI 格式
    assert_eq!(up_body["model"], "upstream-model-x");
    assert_eq!(up_body["messages"][0]["role"], "user");
    assert_eq!(up_body["messages"][0]["content"], "hello");
    assert_eq!(up_body["max_tokens"], 64);
    assert!(up_body.get("stream").is_none(), "非流式不应带 stream 字段");
    // 跨协议：客户端头不透传（cookie/anthropic-version 均不出现）
    assert!(up_headers.get("cookie").is_none(), "跨协议客户端 cookie 不得透传");
    assert!(up_headers.get("anthropic-version").is_none(), "OpenAI 上游不应带 anthropic-version");
    assert_eq!(
        up_headers.get("authorization").and_then(|v| v.to_str().ok()),
        Some("Bearer sk-oai"),
        "OpenAI 上游鉴权头应为供应商密钥"
    );

    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(&key_path);
}

#[tokio::test]
async fn openai_client_stream_to_anthropic_upstream() {
    let pid = std::process::id();
    let db_path = std::env::temp_dir().join(format!("agw-xproto-o2a-{pid}.db"));
    let key_path = std::env::temp_dir().join(format!("agw-xproto-o2a-{pid}.key"));
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(&key_path);
    let crypto = Crypto::init(&key_path).unwrap();
    let pool = db::init_db(db_path.to_str().unwrap(), &crypto).await.unwrap();

    // mock Anthropic 上游：记录 headers + body，回 Anthropic SSE 事件流
    let captured: Arc<tokio::sync::Mutex<Option<(HeaderMap, Value)>>> =
        Arc::new(tokio::sync::Mutex::new(None));
    let captured_up = captured.clone();
    let sse = concat!(
        "event: message_start\n",
        "data: {\"type\":\"message_start\",\"message\":{\"id\":\"msg_x\",\"type\":\"message\",\"role\":\"assistant\",\"model\":\"upstream-model-x\",\"content\":[],\"usage\":{\"input_tokens\":9,\"output_tokens\":1}}}\n\n",
        "event: content_block_start\n",
        "data: {\"type\":\"content_block_start\",\"index\":0,\"content_block\":{\"type\":\"text\",\"text\":\"\"}}\n\n",
        "event: content_block_delta\n",
        "data: {\"type\":\"content_block_delta\",\"index\":0,\"delta\":{\"type\":\"text_delta\",\"text\":\"hi\"}}\n\n",
        "event: content_block_stop\n",
        "data: {\"type\":\"content_block_stop\",\"index\":0}\n\n",
        "event: message_delta\n",
        "data: {\"type\":\"message_delta\",\"delta\":{\"stop_reason\":\"end_turn\"},\"usage\":{\"output_tokens\":3}}\n\n",
        "event: message_stop\n",
        "data: {\"type\":\"message_stop\"}\n\n",
    );
    let app = Router::new().route(
        "/v1/messages",
        post(move |headers: HeaderMap, body: String| {
            let captured = captured_up.clone();
            let sse = sse.to_string();
            async move {
                *captured.lock().await =
                    Some((headers, serde_json::from_str(&body).unwrap_or(Value::Null)));
                (
                    [(axum::http::header::CONTENT_TYPE, "text/event-stream")],
                    sse,
                )
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.ok(); });

    let provider_id = store::create_provider(&pool, "mock", "anthropic", &format!("http://{addr}"), None)
        .await
        .unwrap();
    store::add_provider_key(&pool, &crypto, &provider_id, "test", "sk-ant")
        .await
        .unwrap();
    store::create_route(
        &pool,
        "xproto-o2a",
        "priority",
        &[(provider_id, "upstream-model-x".to_string(), 1)],
    )
    .await
    .unwrap();
    let gw_key = store::create_gateway_key(&pool, "test").await.unwrap();

    let state = Arc::new(AppState::new(pool, crypto, std::env::temp_dir()));
    let gw_listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let gw_addr = gw_listener.local_addr().unwrap();
    let gw_app = gateway_infra::server::router(state);
    tokio::spawn(async move { axum::serve(gw_listener, gw_app).await.ok(); });

    // OpenAI 客户端流式请求（不带 max_tokens，验证 Anthropic 默认注入）
    let resp = reqwest::Client::new()
        .post(format!("http://{gw_addr}/v1/chat/completions"))
        .bearer_auth(&gw_key)
        .header("cookie", "sid=leak-check")
        .json(&json!({
            "model": "xproto-o2a",
            "stream": true,
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .send()
        .await
        .unwrap();

    assert_eq!(resp.status(), 200);
    assert!(resp
        .headers()
        .get("content-type")
        .and_then(|v| v.to_str().ok())
        .unwrap_or("")
        .starts_with("text/event-stream"));
    let body = resp.text().await.unwrap();
    // 事件转换为 OpenAI chunk 格式
    assert!(body.contains("\"object\":\"chat.completion.chunk\""), "应转为 OpenAI chunk：{body}");
    assert!(body.contains("\"content\":\"hi\""), "文本增量应转换：{body}");
    assert!(body.contains("\"prompt_tokens\":9"), "message_start input_tokens 应传递：{body}");
    assert!(body.contains("\"completion_tokens\":3"), "message_delta output_tokens 应传递：{body}");
    assert!(body.trim_end().ends_with("data: [DONE]"), "应以 [DONE] 结束：{body}");

    let (up_headers, up_body) = captured.lock().await.clone().expect("上游应收到请求");
    // 请求重建为 Anthropic 格式：max_tokens 默认注入、stream=true
    assert_eq!(up_body["max_tokens"], 4096, "客户端未带 max_tokens 时应注入默认 4096");
    assert_eq!(up_body["stream"], true);
    assert_eq!(up_body["model"], "upstream-model-x");
    assert_eq!(up_body["messages"][0]["content"][0]["type"], "text");
    // Anthropic 上游鉴权：x-api-key + 默认版本号；跨协议客户端 cookie 不透传
    assert_eq!(
        up_headers.get("x-api-key").and_then(|v| v.to_str().ok()),
        Some("sk-ant"),
        "Anthropic 上游应为 x-api-key 鉴权"
    );
    assert_eq!(
        up_headers.get("anthropic-version").and_then(|v| v.to_str().ok()),
        Some("2023-06-01"),
        "客户端（OpenAI 协议）未带版本号时应补默认"
    );
    assert!(up_headers.get("cookie").is_none(), "跨协议客户端 cookie 不得透传");
    assert!(up_headers.get("authorization").is_none(), "Anthropic 上游不应带 authorization");

    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(&key_path);
}
