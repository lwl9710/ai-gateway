//! Anthropic 协议适配器（非流式）。

use anyhow::Result;
use gateway_core::*;
use serde_json::{json, Map, Value};

/// Anthropic 请求 → IR。
pub fn parse_request(v: &Value) -> Result<ChatRequest> {
    let model = v["model"].as_str().unwrap_or("").to_string();
    let stream = v["stream"].as_bool().unwrap_or(false);

    // system：可为字符串或 [{type:text,text}]
    let system = match v.get("system") {
        Some(Value::String(s)) => Some(s.clone()),
        Some(Value::Array(a)) => {
            let text: String = a
                .iter()
                .filter(|b| b.get("type").and_then(|t| t.as_str()) == Some("text"))
                .filter_map(|b| b["text"].as_str().map(String::from))
                .collect::<Vec<_>>()
                .join("");
            if text.is_empty() { None } else { Some(text) }
        }
        _ => None,
    };

    let mut messages = Vec::new();
    for m in v["messages"].as_array().into_iter().flatten() {
        let role = match m["role"].as_str() {
            Some("assistant") => Role::Assistant,
            _ => Role::User,
        };
        let content = parse_content_blocks(m);
        // Anthropic 的 thinking 块 → reasoning（回传给 DeepSeek 思考模式时作为 reasoning_content）
        let reasoning = m.get("content").and_then(|c| c.as_array()).and_then(|arr| {
            let mut s = String::new();
            for b in arr {
                if b.get("type").and_then(|t| t.as_str()) == Some("thinking") {
                    if let Some(t) = b["thinking"].as_str() {
                        s.push_str(t);
                    }
                }
            }
            if s.is_empty() { None } else { Some(s) }
        });
        if !content.is_empty() || reasoning.is_some() {
            messages.push(Message { role, content, reasoning });
        }
    }

    let tools = v
        .get("tools")
        .and_then(|t| t.as_array())
        .map(|arr| {
            arr.iter()
                .map(|t| {
                    // Anthropic 内置工具带顶层 `type`（如 web_search_20250305）且无
                    // input_schema；普通 function 无 type。据此区分，内置工具保留 raw
                    // 供同协议出口原样还原，跨协议转 OpenAI 时剔除。
                    let builtin = t
                        .get("type")
                        .and_then(|x| x.as_str())
                        .map(is_anthropic_builtin_tool_type)
                        .unwrap_or(false);
                    let name = t["name"].as_str().unwrap_or("").to_string();
                    let description = t["description"].as_str().map(String::from);
                    let input_schema = t
                        .get("input_schema")
                        .cloned()
                        .unwrap_or(Value::Object(Default::default()));
                    ToolDef {
                        name,
                        description,
                        input_schema,
                        kind: if builtin {
                            ToolKind::AnthropicBuiltin
                        } else {
                            ToolKind::Function
                        },
                        raw: if builtin { Some(t.clone()) } else { None },
                    }
                })
                .collect()
        })
        .unwrap_or_default();

    let params = Params {
        temperature: v["temperature"].as_f64(),
        top_p: v["top_p"].as_f64(),
        max_tokens: v["max_tokens"].as_u64().map(|n| n as u32),
        stop: v["stop_sequences"]
            .as_array()
            .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
            .unwrap_or_default(),
        // 顶层 thinking 配置原样保留，build_request 时透传给 anthropic 上游。
        // 非 object（null/缺省）视为未设置。
        thinking: v.get("thinking").filter(|t| t.is_object()).cloned(),
    };

    Ok(ChatRequest { model, system, messages, tools, params, stream })
}

fn parse_content_blocks(m: &Value) -> Vec<ContentBlock> {
    let mut blocks = Vec::new();
    if let Some(arr) = m.get("content").and_then(|c| c.as_array()) {
        for b in arr {
            match b.get("type").and_then(|t| t.as_str()) {
                Some("text") => {
                    if let Some(t) = b["text"].as_str() {
                        blocks.push(ContentBlock::Text(t.to_string()));
                    }
                }
                Some("tool_use") => {
                    let id = b["id"].as_str().unwrap_or("").to_string();
                    let name = b["name"].as_str().unwrap_or("").to_string();
                    let input = b.get("input").cloned().unwrap_or(Value::Object(Default::default()));
                    blocks.push(ContentBlock::ToolUse { id, name, input });
                }
                Some("tool_result") => {
                    let tool_use_id = b["tool_use_id"].as_str().unwrap_or("").to_string();
                    let content = match b.get("content") {
                        Some(Value::String(s)) => s.clone(),
                        Some(Value::Array(a)) => a
                            .iter()
                            .filter_map(|x| x.get("text").and_then(|t| t.as_str()).map(String::from))
                            .collect::<Vec<_>>()
                            .join(""),
                        _ => String::new(),
                    };
                    let is_error = b["is_error"].as_bool().unwrap_or(false);
                    blocks.push(ContentBlock::ToolResult { tool_use_id, content, is_error });
                }
                _ => {} // image 等多模态：Phase 2B+
            }
        }
    } else if let Some(s) = m.get("content").and_then(|c| c.as_str()) {
        if !s.is_empty() {
            blocks.push(ContentBlock::Text(s.to_string()));
        }
    }
    blocks
}

fn ir_blocks_to_anthropic(blocks: &[ContentBlock]) -> Vec<Value> {
    blocks
        .iter()
        .filter_map(|b| match b {
            ContentBlock::Text(t) if !t.is_empty() => Some(json!({"type":"text","text":t})),
            ContentBlock::ToolUse { id, name, input } => {
                Some(json!({"type":"tool_use","id":id,"name":name,"input":input}))
            }
            ContentBlock::ToolResult { tool_use_id, content, is_error } => {
                Some(json!({"type":"tool_result","tool_use_id":tool_use_id,"content":content,"is_error":is_error}))
            }
            _ => None,
        })
        .collect()
}

/// IR → Anthropic 请求（max_tokens 缺省注入 4096）。
pub fn build_request(ir: &ChatRequest) -> Value {
    let mut messages = Vec::new();
    for m in &ir.messages {
        match m.role {
            Role::System => {}
            Role::User | Role::Tool => {
                let blocks = ir_blocks_to_anthropic(&m.content);
                if !blocks.is_empty() {
                    messages.push(json!({"role":"user","content":blocks}));
                }
            }
            Role::Assistant => {
                let blocks = ir_blocks_to_anthropic(&m.content);
                if !blocks.is_empty() {
                    messages.push(json!({"role":"assistant","content":blocks}));
                }
            }
        }
    }

    let mut body = Map::new();
    body.insert("model".into(), json!(ir.model));
    body.insert("messages".into(), Value::Array(messages));
    body.insert("max_tokens".into(), json!(ir.params.max_tokens.unwrap_or(4096)));
    if let Some(s) = &ir.system {
        body.insert("system".into(), json!(s));
    }
    if let Some(t) = ir.params.temperature {
        body.insert("temperature".into(), json!(t));
    }
    if let Some(t) = ir.params.top_p {
        body.insert("top_p".into(), json!(t));
    }
    if !ir.params.stop.is_empty() {
        body.insert("stop_sequences".into(), json!(ir.params.stop));
    }
    if let Some(thinking) = &ir.params.thinking {
        // 同协议透传：让上游按客户端原始 thinking 配置决定是否开思考。
        body.insert("thinking".into(), thinking.clone());
    }
    if !ir.tools.is_empty() {
        let tools: Vec<Value> = ir
            .tools
            .iter()
            .map(|t| {
                // 内置工具：同协议出口原样还原（保留 type 等服务端字段）。
                if t.kind == ToolKind::AnthropicBuiltin {
                    if let Some(raw) = &t.raw {
                        return raw.clone();
                    }
                    // 无 raw（理论不该发生，兜底用 name 重建最小定义）
                    return json!({"type":"web_search_20250305","name":t.name});
                }
                // 普通 function：剔除 default 字段保持与旧行为一致
                let mut o = Map::new();
                o.insert("name".into(), json!(t.name));
                if let Some(d) = &t.description {
                    o.insert("description".into(), json!(d));
                }
                o.insert("input_schema".into(), t.input_schema.clone());
                Value::Object(o)
            })
            .collect();
        body.insert("tools".into(), Value::Array(tools));
    }
    if ir.stream {
        body.insert("stream".into(), json!(true));
    }
    Value::Object(body)
}

/// Anthropic message 响应 → IR。
pub fn parse_response(v: &Value) -> Result<ChatResponse> {
    let model = v["model"].as_str().unwrap_or("").to_string();
    let mut content = Vec::new();
    for b in v["content"].as_array().into_iter().flatten() {
        match b.get("type").and_then(|t| t.as_str()) {
            Some("text") => {
                if let Some(t) = b["text"].as_str() {
                    content.push(ContentBlock::Text(t.to_string()));
                }
            }
            Some("tool_use") => {
                let id = b["id"].as_str().unwrap_or("").to_string();
                let name = b["name"].as_str().unwrap_or("").to_string();
                let input = b.get("input").cloned().unwrap_or(Value::Object(Default::default()));
                content.push(ContentBlock::ToolUse { id, name, input });
            }
            _ => {}
        }
    }
    let finish = match v["stop_reason"].as_str() {
        Some("max_tokens") => StopReason::Length,
        Some("tool_use") => StopReason::ToolUse,
        Some("stop_sequence") => StopReason::StopSequence,
        _ => StopReason::Stop,
    };
    let usage = Usage {
        prompt_tokens: v["usage"]["input_tokens"].as_u64().unwrap_or(0),
        completion_tokens: v["usage"]["output_tokens"].as_u64().unwrap_or(0),
        cache_creation_tokens: v["usage"]["cache_creation_input_tokens"].as_u64().unwrap_or(0),
        cache_read_tokens: v["usage"]["cache_read_input_tokens"].as_u64().unwrap_or(0),
    };
    Ok(ChatResponse { model, content, finish_reason: finish, usage, reasoning: None })
}

/// IR → Anthropic message 响应。
pub fn build_response(ir: &ChatResponse) -> Value {
    let mut content: Vec<Value> = Vec::new();
    if let Some(r) = &ir.reasoning {
        if !r.is_empty() {
            content.push(json!({"type":"thinking","thinking":r}));
        }
    }
    for b in &ir.content {
        match b {
            ContentBlock::Text(t) if !t.is_empty() => content.push(json!({"type":"text","text":t})),
            ContentBlock::ToolUse { id, name, input } => {
                content.push(json!({"type":"tool_use","id":id,"name":name,"input":input}));
            }
            _ => {}
        }
    }

    let stop_reason = match ir.finish_reason {
        StopReason::Stop => "end_turn",
        StopReason::Length => "max_tokens",
        StopReason::ToolUse => "tool_use",
        StopReason::StopSequence => "stop_sequence",
        StopReason::ContentFilter => "end_turn",
    };

    // usage 按需回写 cache 字段（0 时省略，保持与上游协议一致；同协议透传时不丢缓存信息）。
    let mut usage = serde_json::Map::new();
    usage.insert("input_tokens".into(), json!(ir.usage.prompt_tokens));
    usage.insert("output_tokens".into(), json!(ir.usage.completion_tokens));
    if ir.usage.cache_creation_tokens > 0 {
        usage.insert("cache_creation_input_tokens".into(), json!(ir.usage.cache_creation_tokens));
    }
    if ir.usage.cache_read_tokens > 0 {
        usage.insert("cache_read_input_tokens".into(), json!(ir.usage.cache_read_tokens));
    }

    json!({
        "id": format!("msg_{}", std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)),
        "type": "message",
        "role": "assistant",
        "model": ir.model,
        "content": content,
        "stop_reason": stop_reason,
        "usage": Value::Object(usage)
    })
}
