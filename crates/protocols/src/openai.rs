//! OpenAI 协议适配器（非流式）。
//! ingress: OpenAI 请求 → IR；egress: IR → OpenAI 请求；
//! response decode/encode: OpenAI completion ⇄ ChatResponse。

use anyhow::Result;
use gateway_core::*;
use serde_json::{json, Map, Value};

use crate::stream::now_hex;

fn parse_stop(v: &Value) -> Vec<String> {
    match v.get("stop") {
        Some(Value::String(s)) => vec![s.clone()],
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|x| x.as_str().map(String::from))
            .collect(),
        _ => Vec::new(),
    }
}

fn parse_content_blocks(m: &Value) -> Vec<ContentBlock> {
    let mut blocks = Vec::new();
    if let Some(tcs) = m.get("tool_calls").and_then(|t| t.as_array()) {
        for tc in tcs {
            let id = tc["id"].as_str().unwrap_or("").to_string();
            let name = tc["function"]["name"].as_str().unwrap_or("").to_string();
            let input = tc["function"]["arguments"]
                .as_str()
                .and_then(|s| serde_json::from_str::<Value>(s).ok())
                .unwrap_or_else(|| Value::Object(Default::default()));
            blocks.push(ContentBlock::ToolUse { id, name, input });
        }
    }
    if let Some(content) = m.get("content") {
        match content {
            Value::String(s) => {
                if !s.is_empty() {
                    blocks.push(ContentBlock::Text(s.clone()));
                }
            }
            Value::Array(arr) => {
                let mut text = String::new();
                for part in arr {
                    if part.get("type").and_then(|t| t.as_str()) == Some("text") {
                        if let Some(t) = part["text"].as_str() {
                            text.push_str(t);
                        }
                    }
                    // image_url 多模态：Phase 2B+ 处理
                }
                if !text.is_empty() {
                    blocks.push(ContentBlock::Text(text));
                }
            }
            _ => {}
        }
    }
    blocks
}

/// OpenAI 请求 → IR。
pub fn parse_request(v: &Value) -> Result<ChatRequest> {
    let model = v["model"].as_str().unwrap_or("").to_string();
    let stream = v["stream"].as_bool().unwrap_or(false);

    let mut system: Option<String> = None;
    let mut messages = Vec::new();
    for m in v["messages"].as_array().into_iter().flatten() {
        let role = match m["role"].as_str() {
            Some("system") => Role::System,
            Some("assistant") => Role::Assistant,
            Some("tool") => Role::Tool,
            _ => Role::User,
        };
        if role == Role::Tool {
            let tool_use_id = m["tool_call_id"].as_str().unwrap_or("").to_string();
            let content = m["content"].as_str().unwrap_or("").to_string();
            messages.push(Message {
                role,
                content: vec![ContentBlock::ToolResult {
                    tool_use_id,
                    content,
                    is_error: false,
                }],
                reasoning: None,
                reasoning_signature: None,
            });
            continue;
        }
        let content = parse_content_blocks(m);
        if role == Role::System {
            let text: String = content.iter().filter_map(|b| b.text().map(String::from)).collect();
            if !text.is_empty() {
                system = Some(match system {
                    Some(s) => s + "\n" + &text,
                    None => text,
                });
            }
        } else {
            let reasoning = if role == Role::Assistant {
                m.get("reasoning_content").and_then(|r| r.as_str()).map(String::from)
            } else {
                None
            };
            messages.push(Message { role, content, reasoning, reasoning_signature: None });
        }
    }

    let tools = v
        .get("tools")
        .and_then(|t| t.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|t| {
                    let f = t.get("function")?;
                    Some(ToolDef {
                        name: f["name"].as_str().unwrap_or("").to_string(),
                        description: f["description"].as_str().map(String::from),
                        input_schema: f.get("parameters").cloned().unwrap_or(Value::Object(Default::default())),
                        kind: ToolKind::Function,
                        raw: None,
                    })
                })
                .collect()
        })
        .unwrap_or_default();

    let params = Params {
        temperature: v["temperature"].as_f64(),
        top_p: v["top_p"].as_f64(),
        max_tokens: v["max_tokens"].as_u64().map(|n| n as u32),
        stop: parse_stop(v),
        thinking: None,
    };

    Ok(ChatRequest { model, system, messages, tools, params, stream })
}

fn concat_text(blocks: &[ContentBlock]) -> String {
    blocks
        .iter()
        .filter_map(|b| b.text().map(String::from))
        .collect::<Vec<_>>()
        .join("")
}

/// IR → OpenAI 请求。
pub fn build_request(ir: &ChatRequest) -> Value {
    let mut messages = Vec::new();
    if let Some(sys) = &ir.system {
        messages.push(json!({"role":"system","content":sys}));
    }
    for m in &ir.messages {
        match m.role {
            Role::System => {}
            Role::User => {
                // Anthropic user 消息里的 tool_result → OpenAI role:tool
                // 注意：tool 消息须紧跟前一条 assistant.tool_calls（OpenAI 规范），
                // 所以先发 tool_result，再发 user 文本，避免 text 夹在中间导致上游 400。
                for b in &m.content {
                    if let ContentBlock::ToolResult { tool_use_id, content, .. } = b {
                        messages.push(json!({"role":"tool","tool_call_id":tool_use_id,"content":content}));
                    }
                }
                let text = concat_text(&m.content);
                if !text.is_empty() {
                    messages.push(json!({"role":"user","content":text}));
                }
            }
            Role::Assistant => {
                let text = concat_text(&m.content);
                let tool_calls: Vec<Value> = m
                    .content
                    .iter()
                    .filter_map(|b| match b {
                        ContentBlock::ToolUse { id, name, input } => Some(json!({
                            "id": id, "type":"function",
                            "function":{"name":name,"arguments": input.to_string()}
                        })),
                        _ => None,
                    })
                    .collect();
                let mut msg = Map::new();
                msg.insert("role".into(), json!("assistant"));
                if !text.is_empty() {
                    msg.insert("content".into(), Value::String(text));
                }
                if !tool_calls.is_empty() {
                    msg.insert("tool_calls".into(), Value::Array(tool_calls));
                }
                if let Some(r) = &m.reasoning {
                    if !r.is_empty() {
                        msg.insert("reasoning_content".into(), Value::String(r.clone()));
                    }
                }
                messages.push(Value::Object(msg));
            }
            Role::Tool => {
                for b in &m.content {
                    if let ContentBlock::ToolResult { tool_use_id, content, .. } = b {
                        messages.push(json!({"role":"tool","tool_call_id":tool_use_id,"content":content}));
                    }
                }
            }
        }
    }

    let mut body = Map::new();
    body.insert("model".into(), json!(ir.model));
    body.insert("messages".into(), Value::Array(messages));
    if let Some(t) = ir.params.temperature {
        body.insert("temperature".into(), json!(t));
    }
    if let Some(t) = ir.params.top_p {
        body.insert("top_p".into(), json!(t));
    }
    if let Some(m) = ir.params.max_tokens {
        body.insert("max_tokens".into(), json!(m));
    }
    if !ir.params.stop.is_empty() {
        body.insert("stop".into(), json!(ir.params.stop));
    }
    if !ir.tools.is_empty() {
        // Anthropic 服务端内置工具（web_search/computer/text_editor/bash/web_fetch…）
        // 由 Anthropic 后端执行，OpenAI 兼容上游无法理解：若原样转发，其无 input_schema
        // 的空 parameters 会被上游校验拒（DeepSeek 报 `type: null` → HTTP 400）。这里在
        // 跨协议转 OpenAI 出口剔除它们并记日志，仅保留普通 function；同协议 Anthropic
        // 出口由 anthropic::build_request 原样还原，能力不丢。
        let tools: Vec<Value> = ir
            .tools
            .iter()
            .filter_map(|t| {
                if t.kind == ToolKind::AnthropicBuiltin {
                    tracing::warn!(
                        tool = %t.name,
                        "剔除 Anthropic 内置工具：OpenAI 兼容上游不支持，已降级（搜索等能力不可用）"
                    );
                    return None;
                }
                // 归一化 parameters：保证顶层 type=object，避免缺 type 被上游校验拒（400）。
                let params = normalize_object_schema(&t.input_schema);
                Some(json!({
                    "type":"function",
                    "function":{
                        "name":t.name,
                        "description":t.description,
                        "parameters":params,
                    }
                }))
            })
            .collect();
        if !tools.is_empty() {
            body.insert("tools".into(), Value::Array(tools));
        }
    }
    if ir.stream {
        body.insert("stream".into(), json!(true));
        // OpenAI 规范下流式默认不返回 usage，必须显式请求末 chunk 携带，
        // 否则网关侧 token 统计为 0。兼容端点（DeepSeek/GLM 等）忽略此字段不受影响。
        body.insert("stream_options".into(), json!({ "include_usage": true }));
    }
    Value::Object(body)
}

/// OpenAI completion 响应 → IR。
pub fn parse_response(v: &Value) -> Result<ChatResponse> {
    let model = v["model"].as_str().unwrap_or("").to_string();
    let choice = v["choices"].get(0);
    let mut content = Vec::new();
    if let Some(m) = choice.and_then(|c| c.get("message")) {
        if let Some(t) = m["content"].as_str() {
            if !t.is_empty() {
                content.push(ContentBlock::Text(t.to_string()));
            }
        }
        if let Some(tcs) = m["tool_calls"].as_array() {
            for tc in tcs {
                let id = tc["id"].as_str().unwrap_or("").to_string();
                let name = tc["function"]["name"].as_str().unwrap_or("").to_string();
                let input = tc["function"]["arguments"]
                    .as_str()
                    .and_then(|s| serde_json::from_str::<Value>(s).ok())
                    .unwrap_or_else(|| Value::Object(Default::default()));
                content.push(ContentBlock::ToolUse { id, name, input });
            }
        }
    }
    let finish = match choice.and_then(|c| c["finish_reason"].as_str()) {
        Some("length") => StopReason::Length,
        Some("tool_calls") => StopReason::ToolUse,
        Some("content_filter") => StopReason::ContentFilter,
        _ => StopReason::Stop,
    };
    // OpenAI 惯例：prompt_tokens 为输入总量，prompt_tokens_details.cached_tokens 为其中缓存命中子集。
    // IR 按计费语义归一化：prompt_tokens 只留未缓存部分（按 input 单价），cache_read_tokens 放缓存命中（按 cache_read 单价），
    // 否则 compute_cost 会把缓存部分在 input 单价上重复计费。build_response 时再重组回 openai 总量语义。
    let total_prompt = v["usage"]["prompt_tokens"].as_u64().unwrap_or(0);
    let cached = v["usage"]["prompt_tokens_details"]["cached_tokens"].as_u64().unwrap_or(0);
    let usage = Usage {
        prompt_tokens: total_prompt.saturating_sub(cached),
        completion_tokens: v["usage"]["completion_tokens"].as_u64().unwrap_or(0),
        cache_read_tokens: cached,
        ..Default::default()
    };
    let reasoning = choice
        .and_then(|c| c.get("message"))
        .and_then(|m| m["reasoning_content"].as_str())
        .map(String::from);
    Ok(ChatResponse { model, content, finish_reason: finish, usage, reasoning, reasoning_signature: None })
}

/// IR → OpenAI completion 响应。
pub fn build_response(ir: &ChatResponse) -> Value {
    let text = concat_text(&ir.content);
    let tool_calls: Vec<Value> = ir
        .content
        .iter()
        .filter_map(|b| match b {
            ContentBlock::ToolUse { id, name, input } => Some(json!({
                "id": id, "type":"function",
                "function":{"name":name,"arguments": input.to_string()}
            })),
            _ => None,
        })
        .collect();

    let mut message = Map::new();
    message.insert("role".into(), json!("assistant"));
    if !text.is_empty() {
        message.insert("content".into(), Value::String(text));
    } else {
        message.insert("content".into(), Value::Null);
    }
    if !tool_calls.is_empty() {
        message.insert("tool_calls".into(), Value::Array(tool_calls));
    }
    if let Some(r) = &ir.reasoning {
        if !r.is_empty() {
            message.insert("reasoning_content".into(), Value::String(r.clone()));
        }
    }

    let finish = match ir.finish_reason {
        StopReason::Stop => "stop",
        StopReason::Length => "length",
        StopReason::ToolUse => "tool_calls",
        StopReason::ContentFilter => "content_filter",
        StopReason::StopSequence => "stop",
    };

    // 重组 openai 客户端语义：prompt_tokens 为输入总量（未缓存+缓存命中），cached_tokens 放 details。
    // IR 内部 prompt_tokens 只含未缓存部分，这里加回 cache 部分还原 openai 期望的总量。
    let total_prompt = ir.usage.prompt_tokens + ir.usage.cache_creation_tokens + ir.usage.cache_read_tokens;
    let total_tokens = total_prompt + ir.usage.completion_tokens;
    let mut usage = Map::new();
    usage.insert("prompt_tokens".into(), json!(total_prompt));
    usage.insert("completion_tokens".into(), json!(ir.usage.completion_tokens));
    usage.insert("total_tokens".into(), json!(total_tokens));
    if ir.usage.cache_read_tokens > 0 {
        usage.insert(
            "prompt_tokens_details".into(),
            json!({"cached_tokens": ir.usage.cache_read_tokens}),
        );
    }

    json!({
        "id": format!("chatcmpl-{}", now_hex()),
        "object": "chat.completion",
        "model": ir.model,
        "choices":[{"index":0,"message":Value::Object(message),"finish_reason":finish}],
        "usage": Value::Object(usage)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Anthropic 把 tool_result 放在 user 消息（还可能混文本）；转 OpenAI 时
    /// tool 消息必须紧跟前一条 assistant.tool_calls，不能被 user 文本夹断。
    #[test]
    fn user_tool_result_emits_tool_before_text() {
        let ir = ChatRequest {
            model: "m".into(),
            system: None,
            messages: vec![
                Message {
                    role: Role::Assistant,
                    content: vec![ContentBlock::ToolUse {
                        id: "call_1".into(),
                        name: "f".into(),
                        input: json!({}),
                    }],
                    reasoning: None,
                    reasoning_signature: None,
                },
                Message {
                    role: Role::User,
                    content: vec![
                        ContentBlock::ToolResult {
                            tool_use_id: "call_1".into(),
                            content: "result".into(),
                            is_error: false,
                        },
                        ContentBlock::Text("then ask".into()),
                    ],
                    reasoning: None,
                    reasoning_signature: None,
                },
            ],
            tools: vec![],
            params: Params::default(),
            stream: false,
        };
        let v = build_request(&ir);
        let msgs = v["messages"].as_array().unwrap();
        let roles: Vec<&str> = msgs.iter().map(|m| m["role"].as_str().unwrap()).collect();
        assert_eq!(roles, vec!["assistant", "tool", "user"], "tool 须紧跟 assistant.tool_calls");
        assert_eq!(msgs[0]["tool_calls"][0]["id"], "call_1");
        assert_eq!(msgs[1]["role"], "tool");
        assert_eq!(msgs[1]["tool_call_id"], "call_1");
        assert_eq!(msgs[2]["role"], "user");
        assert_eq!(msgs[2]["content"], "then ask");
    }

    /// reasoning_content 在 OpenAI 入口解析后，须能在出口 build 时原样回传（DeepSeek 思考模式要求）。
    #[test]
    fn reasoning_content_roundtrip() {
        let req = json!({
            "model": "m",
            "messages": [
                {"role":"user","content":"hi"},
                {"role":"assistant","content":"ok","reasoning_content":"thoughts"},
            ]
        });
        let ir = parse_request(&req).unwrap();
        assert_eq!(ir.messages[1].reasoning.as_deref(), Some("thoughts"));
        let out = build_request(&ir);
        let msgs = out["messages"].as_array().unwrap();
        assert_eq!(msgs[1]["reasoning_content"], "thoughts");
    }
}
