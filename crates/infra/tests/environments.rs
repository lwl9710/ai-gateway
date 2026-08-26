//! 端到端：环境请求头套用 + 同协议透传。mock 上游捕获收到的 HeaderMap + body，验证：
//! 1. 环境头（User-Agent / x-stainless-* / anthropic-beta）到达上游
//! 2. 传输保护头（content-type）不被环境覆盖；鉴权头（authorization / x-api-key）
//!    为覆盖语义——环境显式设置即覆盖（支持反代 Cookie/Token 鉴权等场景）
//! 3. 未绑定环境的供应商不带环境头（阴性对照，防泄漏）
//! 4. 同协议时客户端头（cookie / 自定义头）透传上游、网关凭据不泄漏、响应体原样返回

use std::collections::BTreeMap;
use std::sync::Arc;

use axum::http::HeaderMap;
use axum::{routing::post, Router};
use gateway_infra::crypto::Crypto;
use gateway_infra::{db, store, AppState};
use serde_json::{json, Value};

/// 捕获的上游请求（headers + body），供测试断言。
#[derive(Clone, Default, Debug)]
struct Captured {
    headers: Option<HeaderMap>,
}

/// 起 mock OpenAI 上游（记录 headers），返回 (base_url, 捕获句柄)。
async fn spawn_mock_upstream() -> (String, Arc<tokio::sync::Mutex<Captured>>) {
    let captured: Arc<tokio::sync::Mutex<Captured>> = Arc::new(tokio::sync::Mutex::new(Captured::default()));
    let captured_up = captured.clone();
    let app = Router::new().route(
        "/v1/chat/completions",
        post(move |headers: HeaderMap, _body: String| {
            let captured = captured_up.clone();
            async move {
                captured.lock().await.headers = Some(headers);
                axum::Json(json!({
                    "id": "chatcmpl-mock", "object": "chat.completion", "created": 0u64,
                    "model": "upstream-model-x",
                    "choices": [{"index": 0, "message": {"role": "assistant", "content": "ok"}, "finish_reason": "stop"}],
                    "usage": {"prompt_tokens": 1, "completion_tokens": 1, "total_tokens": 2}
                }))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.ok(); });
    (format!("http://{addr}/v1"), captured)
}

/// 起真实网关，返回地址。provider/key/route/gw_key 由调用方先行配置进 pool。
async fn spawn_gateway(pool: sqlx::SqlitePool, crypto: Crypto) -> String {
    let state = Arc::new(AppState::new(pool, crypto, std::env::temp_dir()));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = gateway_infra::server::router(state);
    tokio::spawn(async move { axum::serve(listener, app).await.ok(); });
    format!("http://{addr}")
}

async fn fresh_db(tag: &str) -> (sqlx::SqlitePool, Crypto, std::path::PathBuf, std::path::PathBuf) {
    let pid = std::process::id();
    let db_path = std::env::temp_dir().join(format!("agw-env-{tag}-{pid}.db"));
    let key_path = std::env::temp_dir().join(format!("agw-env-{tag}-{pid}.key"));
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(&key_path);
    let crypto = Crypto::init(&key_path).unwrap();
    let pool = db::init_db(db_path.to_str().unwrap(), &crypto).await.unwrap();
    (pool, crypto, db_path, key_path)
}

fn cleanup(db_path: &std::path::PathBuf, key_path: &std::path::PathBuf) {
    let _ = std::fs::remove_file(db_path);
    let _ = std::fs::remove_file(key_path);
}

/// 混入传输保护头与鉴权覆盖头的环境：content-type 被跳过，鉴权头按覆盖语义生效。
fn mixed_environment() -> BTreeMap<String, String> {
    BTreeMap::from([
        ("User-Agent".to_string(), "ai-gateway-cli/1.0 (test)".to_string()),
        ("x-stainless-lang".to_string(), "rust".to_string()),
        // {key} 占位符：转发时应替换为当次选中的真实密钥
        ("x-custom-auth".to_string(), "token-{key}-suffix".to_string()),
        // 传输保护：不得覆盖网关设置的 JSON 类型
        ("content-type".to_string(), "text/plain".to_string()),
        // 覆盖语义：环境显式设置的鉴权头覆盖供应商密钥（反代 Token/Cookie 鉴权场景）
        ("x-api-key".to_string(), "env-key".to_string()),
        ("Authorization".to_string(), "Bearer env-bearer".to_string()),
    ])
}

#[tokio::test]
async fn environment_headers_applied_transport_protected_auth_overridable() {
    let (pool, crypto, db_path, key_path) = fresh_db("apply").await;
    let (base_url, captured) = spawn_mock_upstream().await;

    let env_id = store::create_environment(&pool, "cli 环境", &mixed_environment())
        .await
        .unwrap();
    let provider_id = store::create_provider(&pool, "mock", "openai", &base_url, None)
        .await
        .unwrap();
    store::add_provider_key(&pool, &crypto, &provider_id, "test", "sk-mock")
        .await
        .unwrap();
    store::update_provider(&pool, &provider_id, "mock", "openai", &base_url, 1, 0, Some(&env_id))
        .await
        .unwrap();
    store::create_route(
        &pool,
        "env-alias",
        "priority",
        &[(provider_id, "upstream-model-x".to_string(), 1)],
    )
    .await
    .unwrap();
    let gw_key = store::create_gateway_key(&pool, "test").await.unwrap();
    let gw = spawn_gateway(pool, crypto).await;

    let resp = reqwest::Client::new()
        .post(format!("{gw}/v1/chat/completions"))
        .bearer_auth(&gw_key)
        .json(&json!({"model": "env-alias", "messages": [{"role": "user", "content": "hi"}]}))
        .send()
        .await
        .unwrap();

    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or(Value::Null);
    assert_eq!(status, 200, "网关应转发成功，resp={body}");

    let headers = captured.lock().await.headers.clone().expect("mock 上游应收到请求");
    // 环境头到达
    assert_eq!(
        headers.get("user-agent").and_then(|v| v.to_str().ok()),
        Some("ai-gateway-cli/1.0 (test)"),
        "环境 User-Agent 应到达上游"
    );
    assert_eq!(
        headers.get("x-stainless-lang").and_then(|v| v.to_str().ok()),
        Some("rust"),
        "环境 x-stainless-lang 应到达上游"
    );
    // {key} 占位符替换为真实密钥
    assert_eq!(
        headers.get("x-custom-auth").and_then(|v| v.to_str().ok()),
        Some("token-sk-mock-suffix"),
        "环境头 {{key}} 占位符应替换为真实密钥"
    );
    // 传输保护：content-type 保持 application/json
    assert_eq!(
        headers.get("content-type").and_then(|v| v.to_str().ok()),
        Some("application/json"),
        "环境 content-type 应被跳过，保持 application/json"
    );
    // 覆盖语义：环境显式设置的鉴权头按环境值发送（覆盖供应商密钥）
    let auth = headers.get("authorization").and_then(|v| v.to_str().ok()).unwrap_or("");
    assert_eq!(auth, "Bearer env-bearer", "环境 authorization 应覆盖供应商密钥（覆盖语义）");
    assert_eq!(
        headers.get("x-api-key").and_then(|v| v.to_str().ok()),
        Some("env-key"),
        "环境 x-api-key 应到达上游（覆盖语义，OpenAI 上游可同时携带）"
    );

    cleanup(&db_path, &key_path);
}

/// 起 mock Anthropic 上游（/v1/messages，记录 headers），返回 (base_url, 捕获句柄)。
async fn spawn_mock_anthropic_upstream() -> (String, Arc<tokio::sync::Mutex<Captured>>) {
    let captured: Arc<tokio::sync::Mutex<Captured>> = Arc::new(tokio::sync::Mutex::new(Captured::default()));
    let captured_up = captured.clone();
    let app = Router::new().route(
        "/v1/messages",
        post(move |headers: HeaderMap, _body: String| {
            let captured = captured_up.clone();
            async move {
                captured.lock().await.headers = Some(headers);
                axum::Json(json!({
                    "id": "msg-mock", "type": "message", "role": "assistant", "model": "upstream-model-x",
                    "content": [{"type": "text", "text": "ok"}],
                    "stop_reason": "end_turn",
                    "usage": {"input_tokens": 1, "output_tokens": 1}
                }))
            }
        }),
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move { axum::serve(listener, app).await.ok(); });
    // upstream_path 对 anthropic 拼 {base}/v1/messages，base 不带 /v1
    (format!("http://{addr}"), captured)
}

#[tokio::test]
async fn anthropic_environment_beta_header_reaches_upstream() {
    let (pool, crypto, db_path, key_path) = fresh_db("claude").await;
    let (base_url, captured) = spawn_mock_anthropic_upstream().await;

    let mut headers = BTreeMap::new();
    headers.insert("anthropic-beta".to_string(), "prompt-caching-2024-07-31".to_string());
    headers.insert("User-Agent".to_string(), "claude-cli/2.0 (test)".to_string());
    // 覆盖语义：环境显式设置 x-api-key 即覆盖供应商密钥（也可用 {key} 代入真实密钥）
    headers.insert("x-api-key".to_string(), "env-ant-key".to_string());

    let env_id = store::create_environment(&pool, "claude 环境", &headers)
        .await
        .unwrap();
    let provider_id = store::create_provider(&pool, "mock", "anthropic", &base_url, None)
        .await
        .unwrap();
    store::add_provider_key(&pool, &crypto, &provider_id, "test", "sk-ant-mock")
        .await
        .unwrap();
    store::update_provider(&pool, &provider_id, "mock", "anthropic", &base_url, 1, 0, Some(&env_id))
        .await
        .unwrap();
    store::create_route(
        &pool,
        "env-claude",
        "priority",
        &[(provider_id, "upstream-model-x".to_string(), 1)],
    )
    .await
    .unwrap();
    let gw_key = store::create_gateway_key(&pool, "test").await.unwrap();
    let gw = spawn_gateway(pool, crypto).await;

    let resp = reqwest::Client::new()
        .post(format!("{gw}/v1/messages"))
        .bearer_auth(&gw_key)
        .json(&json!({
            "model": "env-claude", "max_tokens": 64,
            "messages": [{"role": "user", "content": "hi"}]
        }))
        .send()
        .await
        .unwrap();

    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or(Value::Null);
    assert_eq!(status, 200, "网关应转发成功，resp={body}");

    let headers = captured.lock().await.headers.clone().expect("mock 上游应收到请求");
    // 环境头到达
    assert_eq!(
        headers.get("anthropic-beta").and_then(|v| v.to_str().ok()),
        Some("prompt-caching-2024-07-31"),
        "环境 anthropic-beta 应到达上游"
    );
    assert_eq!(
        headers.get("user-agent").and_then(|v| v.to_str().ok()),
        Some("claude-cli/2.0 (test)"),
        "环境 User-Agent 应到达上游"
    );
    // 鉴权头按覆盖语义取环境值；anthropic-version 客户端未带时保持网关默认
    assert_eq!(
        headers.get("x-api-key").and_then(|v| v.to_str().ok()),
        Some("env-ant-key"),
        "x-api-key 应按环境覆盖语义发送"
    );
    assert_eq!(
        headers.get("anthropic-version").and_then(|v| v.to_str().ok()),
        Some("2023-06-01"),
        "anthropic-version 应保持网关设置"
    );

    cleanup(&db_path, &key_path);
}

#[tokio::test]
async fn provider_without_environment_sends_no_environment_headers() {
    let (pool, crypto, db_path, key_path) = fresh_db("none").await;
    let (base_url, captured) = spawn_mock_upstream().await;

    // 建环境但不挂载到 provider
    store::create_environment(&pool, "未挂载", &mixed_environment())
        .await
        .unwrap();
    let provider_id = store::create_provider(&pool, "mock", "openai", &base_url, None)
        .await
        .unwrap();
    store::add_provider_key(&pool, &crypto, &provider_id, "test", "sk-mock")
        .await
        .unwrap();
    store::create_route(
        &pool,
        "noenv-alias",
        "priority",
        &[(provider_id, "upstream-model-x".to_string(), 1)],
    )
    .await
    .unwrap();
    let gw_key = store::create_gateway_key(&pool, "test").await.unwrap();
    let gw = spawn_gateway(pool, crypto).await;

    let resp = reqwest::Client::new()
        .post(format!("{gw}/v1/chat/completions"))
        .bearer_auth(&gw_key)
        .json(&json!({"model": "noenv-alias", "messages": [{"role": "user", "content": "hi"}]}))
        .send()
        .await
        .unwrap();
    assert_eq!(resp.status(), 200);

    let headers = captured.lock().await.headers.clone().expect("mock 上游应收到请求");
    assert!(
        headers.get("x-stainless-lang").is_none(),
        "未绑定环境的供应商不应收到环境头"
    );
    assert_eq!(
        headers.get("authorization").and_then(|v| v.to_str().ok()),
        Some("Bearer sk-mock"),
        "鉴权头正常"
    );

    cleanup(&db_path, &key_path);
}

/// 同协议透传：客户端 cookie / 自定义头到达上游；网关凭据不泄漏；
/// 响应体原样返回（上游 id / system_fingerprint 等字段不被 IR 重建丢失或重造）。
#[tokio::test]
async fn same_protocol_passes_client_headers_and_response_verbatim() {
    let (pool, crypto, db_path, key_path) = fresh_db("passthrough").await;
    let (base_url, captured) = spawn_mock_upstream().await;

    let provider_id = store::create_provider(&pool, "mock", "openai", &base_url, None)
        .await
        .unwrap();
    store::add_provider_key(&pool, &crypto, &provider_id, "test", "sk-mock")
        .await
        .unwrap();
    store::create_route(
        &pool,
        "pt-alias",
        "priority",
        &[(provider_id, "upstream-model-x".to_string(), 1)],
    )
    .await
    .unwrap();
    let gw_key = store::create_gateway_key(&pool, "test").await.unwrap();
    let gw = spawn_gateway(pool, crypto).await;

    let resp = reqwest::Client::new()
        .post(format!("{gw}/v1/chat/completions"))
        .bearer_auth(&gw_key)
        .header("cookie", "sid=abc; theme=dark")
        .header("x-custom", "v1")
        .json(&json!({"model": "pt-alias", "messages": [{"role": "user", "content": "hi"}]}))
        .send()
        .await
        .unwrap();

    let status = resp.status();
    let body: Value = resp.json().await.unwrap_or(Value::Null);
    assert_eq!(status, 200, "网关应转发成功，resp={body}");

    let headers = captured.lock().await.headers.clone().expect("mock 上游应收到请求");
    assert_eq!(
        headers.get("cookie").and_then(|v| v.to_str().ok()),
        Some("sid=abc; theme=dark"),
        "同协议下客户端 cookie 应透传上游"
    );
    assert_eq!(
        headers.get("x-custom").and_then(|v| v.to_str().ok()),
        Some("v1"),
        "同协议下客户端自定义头应透传上游"
    );
    assert_eq!(
        headers.get("authorization").and_then(|v| v.to_str().ok()),
        Some("Bearer sk-mock"),
        "出站鉴权头应为供应商密钥，客户端的网关凭据不得泄漏"
    );
    assert!(
        !headers
            .get("authorization")
            .and_then(|v| v.to_str().ok())
            .unwrap_or("")
            .contains(&gw_key),
        "网关密钥不得出现在出站请求头"
    );

    // 响应原样：上游 id 保留（旧 IR 重建路径会重造 chatcmpl-<hex>）
    assert_eq!(body["id"], "chatcmpl-mock", "同协议响应体应原样透传，id 不重造");
    assert_eq!(body["model"], "upstream-model-x");
    assert_eq!(body["usage"]["prompt_tokens"], 1);

    cleanup(&db_path, &key_path);
}
