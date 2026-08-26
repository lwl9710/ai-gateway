//! 出站请求头构造与上游路径：分层覆盖（默认 → 客户端透传 → 供应商鉴权 → 环境）。

use axum::http::{header, HeaderMap};
use gateway_core::Protocol;

use crate::models::{EnvironmentRow, ProviderRow};

pub(super) fn upstream_path(provider: &ProviderRow, protocol: Protocol) -> String {
    let base = provider.base_url.trim_end_matches('/');
    match protocol {
        Protocol::Anthropic => format!("{base}/v1/messages"),
        Protocol::Openai => format!("{base}/chat/completions"),
    }
}

/// 逐跳/传输层头：客户端透传与环境配置均跳过，由 HTTP 传输层自管。
/// - host / content-length / transfer-encoding：reqwest 按实际连接与 body 自算
/// - connection / upgrade / te / trailer / keep-alive / proxy-*：逐跳头不得被代理转发（RFC 9110 §7.6.1）
/// - accept-encoding：http client 未启用自动解压，透传压缩协商会拿到无法旁路解析的压缩体
const HOP_BY_HOP_HEADERS: &[&str] = &[
    "host",
    "content-length",
    "connection",
    "transfer-encoding",
    "upgrade",
    "te",
    "trailer",
    "keep-alive",
    "accept-encoding",
];

pub(super) fn is_hop_by_hop(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    HOP_BY_HOP_HEADERS.contains(&n.as_str()) || n.starts_with("proxy-")
}

/// 同协议透传时客户端头里不转发的部分：网关自身凭据（会被供应商密钥替换）与
/// content-type（body 经 JSON 重序列化，固定 application/json）。
fn is_client_header_blocked(name: &str) -> bool {
    let n = name.trim().to_ascii_lowercase();
    n == "authorization" || n == "x-api-key" || n == "content-type"
}

/// 分层构造出站请求头，返回完整 HeaderMap 后一次性交给 builder（避免 append 语义重复头）。
/// 优先级（后层覆盖先层；覆盖 = insert 同名整体替换，透传 = 同名先清空再逐值 append）：
/// - L0 网关默认：content-type；Anthropic 上游补默认 anthropic-version
/// - L1 客户端透传（仅同协议 passthrough=true）：复制客户端头（多值保留），剔除网关凭据与逐跳头
/// - L2 供应商鉴权：OpenAI → Authorization: Bearer；Anthropic → x-api-key
///   （客户端自带 anthropic-version 时已在 L1 覆盖默认值，此层不重复补）
/// - L3 环境覆盖：insert 语义，值中 `{key}` 替换为当次选中的供应商密钥；
///   仅传输头（含 content-type）受保护，cookie/authorization 等允许覆盖
pub(super) fn build_upstream_headers(
    client: &HeaderMap,
    passthrough: bool,
    upstream: Protocol,
    secret: &str,
    env: Option<&EnvironmentRow>,
) -> HeaderMap {
    let mut out = HeaderMap::new();
    // L0 网关默认
    out.insert(header::CONTENT_TYPE, header::HeaderValue::from_static("application/json"));
    if upstream == Protocol::Anthropic {
        out.insert(
            header::HeaderName::from_static("anthropic-version"),
            header::HeaderValue::from_static("2023-06-01"),
        );
    }
    // L1 客户端透传（同协议）
    if passthrough {
        for name in client.keys() {
            let n = name.as_str();
            if is_hop_by_hop(n) || is_client_header_blocked(n) {
                continue;
            }
            out.remove(name); // 客户端值覆盖 L0 默认（如 anthropic-version）
            for value in client.get_all(name) {
                out.append(name.clone(), value.clone());
            }
        }
    }
    // L2 供应商鉴权（替换客户端的网关凭据）
    let (auth_name, auth_value) = match upstream {
        Protocol::Openai => (header::AUTHORIZATION, format!("Bearer {secret}")),
        Protocol::Anthropic => (header::HeaderName::from_static("x-api-key"), secret.to_string()),
    };
    match header::HeaderValue::from_str(&auth_value) {
        Ok(v) => {
            out.insert(auth_name, v);
        }
        Err(_) => tracing::warn!("密钥含非法 header 字符，鉴权头无法构造，上游将以 401 拒绝"),
    }
    // L3 环境覆盖
    if let Some(env) = env {
        match serde_json::from_str::<std::collections::BTreeMap<String, String>>(&env.headers) {
            Ok(map) => {
                for (name, value) in map {
                    let n = name.trim();
                    if is_hop_by_hop(n) || n.eq_ignore_ascii_case("content-type") {
                        tracing::warn!(environment = %env.name, header = %n, "环境头命中传输保护名单，跳过");
                        continue;
                    }
                    let value = value.replace("{key}", secret);
                    match (
                        header::HeaderName::from_bytes(n.as_bytes()),
                        header::HeaderValue::from_str(&value),
                    ) {
                        (Ok(hn), Ok(hv)) => {
                            out.insert(hn, hv);
                        }
                        _ => tracing::warn!(environment = %env.name, header = %n, "环境头名/值非法，跳过"),
                    }
                }
            }
            Err(_) => tracing::warn!(environment = %env.name, "环境 headers 非合法 JSON，跳过"),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::build_upstream_headers;
    use crate::models::EnvironmentRow;
    use axum::http::{HeaderMap, HeaderName, HeaderValue};
    use gateway_core::Protocol;

    fn hm(pairs: &[(&str, &str)]) -> HeaderMap {
        let mut m = HeaderMap::new();
        for (k, v) in pairs {
            m.append(
                HeaderName::from_bytes(k.as_bytes()).unwrap(),
                HeaderValue::from_str(v).unwrap(),
            );
        }
        m
    }

    fn env(headers_json: &str) -> EnvironmentRow {
        EnvironmentRow {
            id: "e1".into(),
            name: "test-env".into(),
            headers: headers_json.into(),
            created_at: 0,
        }
    }

    /// 同协议：cookie（多值）/beta/UA 透传，网关凭据被供应商密钥替换，逐跳头剔除，
    /// 客户端 anthropic-version 优先于默认值。
    #[test]
    fn same_protocol_forwards_client_headers_except_credentials_and_hop_by_hop() {
        let client = hm(&[
            ("cookie", "a=1"),
            ("cookie", "b=2"),
            ("anthropic-beta", "context-1m-2025-08-07"),
            ("anthropic-version", "2024-10-22"),
            ("user-agent", "curl/8"),
            ("authorization", "Bearer gw-secret"),
            ("x-api-key", "gw-secret"),
            ("host", "localhost:9900"),
            ("accept-encoding", "gzip"),
            ("content-type", "text/plain"),
        ]);
        let out = build_upstream_headers(&client, true, Protocol::Anthropic, "sk-up", None);
        let cookies: Vec<_> = out.get_all("cookie").iter().map(|v| v.to_str().unwrap().to_string()).collect();
        assert_eq!(cookies, vec!["a=1", "b=2"], "cookie 多值须整体透传");
        assert_eq!(out.get("anthropic-beta").unwrap(), "context-1m-2025-08-07");
        assert_eq!(out.get("user-agent").unwrap(), "curl/8");
        assert_eq!(out.get("anthropic-version").unwrap(), "2024-10-22", "客户端版本号优先");
        assert_eq!(out.get("x-api-key").unwrap(), "sk-up", "网关凭据替换为供应商密钥");
        assert!(out.get("authorization").is_none(), "Anthropic 上游不应携带 authorization");
        assert!(out.get("host").is_none());
        assert!(out.get("accept-encoding").is_none());
        assert_eq!(out.get("content-type").unwrap(), "application/json");
    }

    /// OpenAI 同协议：authorization 换成供应商 Bearer，其余客户端头透传。
    #[test]
    fn openai_same_protocol_replaces_bearer() {
        let client = hm(&[("authorization", "Bearer gw-key"), ("cookie", "sid=x")]);
        let out = build_upstream_headers(&client, true, Protocol::Openai, "sk-up", None);
        assert_eq!(out.get("authorization").unwrap(), "Bearer sk-up");
        assert_eq!(out.get("cookie").unwrap(), "sid=x");
        assert!(out.get("x-api-key").is_none());
    }

    /// Anthropic 客户端未带版本号时补默认。
    #[test]
    fn anthropic_default_version_when_client_omits() {
        let out = build_upstream_headers(&HeaderMap::new(), true, Protocol::Anthropic, "sk", None);
        assert_eq!(out.get("anthropic-version").unwrap(), "2023-06-01");
    }

    /// 跨协议：不透传客户端头（cookie/自定义头均不出现），仅默认头 + 供应商鉴权。
    #[test]
    fn cross_protocol_skips_client_headers() {
        let client = hm(&[("cookie", "a=1"), ("x-custom", "v")]);
        let out = build_upstream_headers(&client, false, Protocol::Openai, "sk", None);
        assert!(out.get("cookie").is_none());
        assert!(out.get("x-custom").is_none());
        assert_eq!(out.get("authorization").unwrap(), "Bearer sk");
    }

    /// 环境头覆盖（insert 语义）：替换透传的 cookie、供应商鉴权头，{key} 代入密钥。
    #[test]
    fn environment_overrides_passthrough_and_auth() {
        let client = hm(&[("cookie", "client-cookie"), ("anthropic-version", "2024-10-22")]);
        let e = env(r#"{"cookie":"env-cookie","authorization":"Bearer {key}","x-vendor":"1"}"#);
        let out = build_upstream_headers(&client, true, Protocol::Openai, "sk-up", Some(&e));
        assert_eq!(out.get("cookie").unwrap(), "env-cookie", "环境覆盖透传 cookie");
        assert_eq!(out.get("authorization").unwrap(), "Bearer sk-up", "{{key}} 替换并覆盖鉴权");
        assert_eq!(out.get("x-vendor").unwrap(), "1");
    }

    /// 环境传输头仍受保护（host/content-length/content-type），cookie 已解禁。
    #[test]
    fn environment_transport_headers_still_blocked() {
        let e = env(r#"{"host":"evil","content-length":"1","content-type":"text/html","cookie":"ok=1"}"#);
        let out = build_upstream_headers(&HeaderMap::new(), false, Protocol::Openai, "sk", Some(&e));
        assert!(out.get("host").is_none());
        assert!(out.get("content-length").is_none());
        assert_eq!(out.get("content-type").unwrap(), "application/json");
        assert_eq!(out.get("cookie").unwrap(), "ok=1");
    }
}
