//! 端到端：GET /v1/models 返回由路由别名动态生成的模型列表（而非写死）。
//! 复用 init_db 的默认 seed（含 gpt-4o-mini 别名）+ 真实 axum 监听 + 真实 HTTP 请求。

use std::sync::Arc;

use gateway_infra::crypto::Crypto;
use gateway_infra::{db, AppState};

#[tokio::test]
async fn v1_models_returns_dynamic_alias_list() {
    // 本进程唯一的临时路径，避免历史/并发残留影响 is_new 判定
    let pid = std::process::id();
    let db_path = std::env::temp_dir().join(format!("agw-models-test-{pid}.db"));
    let key_path = std::env::temp_dir().join(format!("agw-models-test-{pid}.key"));
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(&key_path);

    let crypto = Crypto::init(&key_path).unwrap();
    let pool = db::init_db(db_path.to_str().unwrap(), &crypto).await.unwrap();
    let state = Arc::new(AppState::new(pool, crypto, std::env::temp_dir()));

    // 随机端口内嵌启动，发真实 HTTP 请求验证外部工具所见响应
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let app = gateway_infra::server::router(state);
    tokio::spawn(async move {
        axum::serve(listener, app).await.ok();
    });

    let resp = reqwest::get(format!("http://{addr}/v1/models")).await.unwrap();
    assert_eq!(resp.status(), 200);
    let ct = resp
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(ct.starts_with("application/json"), "content-type={ct}");

    let body: serde_json::Value = resp.json().await.unwrap();
    assert_eq!(body["object"], "list", "顶层 object 应为 list");
    let data = body["data"].as_array().expect("data 应为数组");

    // 默认 seed 含 gpt-4o-mini 别名 → 必须出现在动态列表里（而非旧的写死 gpt-4o）
    let ids: Vec<&str> = data.iter().map(|m| m["id"].as_str().unwrap_or("")).collect();
    assert!(ids.contains(&"gpt-4o-mini"), "应返回 seed 别名 gpt-4o-mini，实际: {ids:?}");
    assert!(!ids.contains(&"gpt-4o"), "不应再返回未配置的写死 gpt-4o");

    let entry = data.iter().find(|m| m["id"] == "gpt-4o-mini").unwrap();
    assert_eq!(entry["object"], "model");
    assert_eq!(entry["owned_by"], "OpenAI", "owned_by 应取首候选 provider 名");

    // 清理临时文件
    let _ = std::fs::remove_file(&db_path);
    let _ = std::fs::remove_file(&key_path);
}
