//! 跨协议转换 golden 测试：OpenAI ⇄ Anthropic 请求/响应。

use gateway_core::*;
use gateway_protocols::{anthropic, openai};
use serde_json::{json, Value};

fn v(s: &str) -> Value {
    serde_json::from_str(s).unwrap()
}

#[test]
fn openai_request_to_anthropic() {
    let req = v(r#"{"model":"gpt-4o","messages":[
        {"role":"system","content":"You are helpful"},
        {"role":"user","content":"hi"}]}"#);
    let ir = openai::parse_request(&req).unwrap();
    assert_eq!(ir.system.as_deref(), Some("You are helpful"));
    assert_eq!(ir.messages.len(), 1);

    let out = anthropic::build_request(&ir);
    assert_eq!(out["model"], "gpt-4o");
    assert_eq!(out["system"], "You are helpful");
    assert_eq!(out["max_tokens"], 4096); // 缺省注入
    assert_eq!(out["messages"][0]["role"], "user");
    assert_eq!(out["messages"][0]["content"][0]["text"], "hi");
}

#[test]
fn anthropic_request_to_openai() {
    let req = v(r#"{"model":"claude","max_tokens":200,"system":"S",
        "messages":[{"role":"user","content":"hi"}]}"#);
    let ir = anthropic::parse_request(&req).unwrap();
    assert_eq!(ir.system.as_deref(), Some("S"));
    assert_eq!(ir.params.max_tokens, Some(200));

    let out = openai::build_request(&ir);
    // system 提升为首条 system message
    assert_eq!(out["messages"][0]["role"], "system");
    assert_eq!(out["messages"][0]["content"], "S");
    assert_eq!(out["messages"][1]["role"], "user");
    assert_eq!(out["messages"][1]["content"], "hi");
    assert_eq!(out["max_tokens"], 200); // 保留
}

#[test]
fn openai_stream_request_includes_usage() {
    // 流式请求必须带 stream_options.include_usage：OpenAI 规范下不带则上游
    // 不返回 usage，网关侧 token 统计全部落 0。
    let req = v(r#"{"model":"gpt-4o","stream":true,"messages":[{"role":"user","content":"hi"}]}"#);
    let ir = openai::parse_request(&req).unwrap();
    let out = openai::build_request(&ir);
    assert_eq!(out["stream"], true);
    assert_eq!(out["stream_options"]["include_usage"], true);

    // 非流式不应携带 stream_options（部分上游对未知字段报 400）
    let req2 = v(r#"{"model":"gpt-4o","messages":[{"role":"user","content":"hi"}]}"#);
    let ir2 = openai::parse_request(&req2).unwrap();
    let out2 = openai::build_request(&ir2);
    assert!(out2.get("stream_options").is_none());
}

#[test]
fn openai_tool_calls_to_anthropic_and_back() {
    let req = v(r#"{"model":"gpt-4o","messages":[
        {"role":"user","content":"weather?"},
        {"role":"assistant","content":null,"tool_calls":[
            {"id":"call_1","type":"function","function":{"name":"get_weather","arguments":"{\"city\":\"NYC\"}"}}]},
        {"role":"tool","tool_call_id":"call_1","content":"sunny"}]}"#);
    let ir = openai::parse_request(&req).unwrap();

    let asst = ir.messages.iter().find(|m| m.role == Role::Assistant).unwrap();
    assert!(matches!(&asst.content[0], ContentBlock::ToolUse{ name, input, .. } if name=="get_weather" && input["city"]=="NYC"));
    let tool_msg = ir.messages.iter().find(|m| m.role == Role::Tool).unwrap();
    assert!(matches!(&tool_msg.content[0], ContentBlock::ToolResult{ tool_use_id, content, .. } if tool_use_id=="call_1" && content=="sunny"));

    // → Anthropic：tool_use 块 + tool_result 在 user 消息
    let out = anthropic::build_request(&ir);
    let asst_out = out["messages"].as_array().unwrap().iter()
        .find(|m| m["role"] == "assistant").unwrap();
    assert_eq!(asst_out["content"][0]["type"], "tool_use");
    assert_eq!(asst_out["content"][0]["name"], "get_weather");
    assert_eq!(asst_out["content"][0]["input"]["city"], "NYC");
    // tool_result 落入随后的 user 消息
    let user_tr = out["messages"].as_array().unwrap().iter()
        .find(|m| m["role"] == "user" && m["content"][0]["type"] == "tool_result").unwrap();
    assert_eq!(user_tr["content"][0]["tool_use_id"], "call_1");
    assert_eq!(user_tr["content"][0]["content"], "sunny");

    // 反向回 OpenAI 应还原结构
    let ir2 = anthropic::parse_request(&out).unwrap();
    let out2 = openai::build_request(&ir2);
    let asst2 = out2["messages"].as_array().unwrap().iter()
        .find(|m| m["role"] == "assistant").unwrap();
    assert_eq!(asst2["tool_calls"][0]["id"], "call_1");
    assert_eq!(asst2["tool_calls"][0]["function"]["arguments"], json!({"city":"NYC"}).to_string());
    let tool2 = out2["messages"].as_array().unwrap().iter()
        .find(|m| m["role"] == "tool").unwrap();
    assert_eq!(tool2["tool_call_id"], "call_1");
}

#[test]
fn openai_response_to_anthropic() {
    let resp = v(r#"{"model":"gpt-4o","choices":[{"index":0,
        "message":{"role":"assistant","content":"hi"},"finish_reason":"stop"}],
        "usage":{"prompt_tokens":3,"completion_tokens":1,"total_tokens":4}}"#);
    let ir = openai::parse_response(&resp).unwrap();
    assert_eq!(ir.finish_reason, StopReason::Stop);
    assert_eq!(ir.usage.prompt_tokens, 3);

    let out = anthropic::build_response(&ir);
    assert_eq!(out["stop_reason"], "end_turn");
    assert_eq!(out["content"][0]["type"], "text");
    assert_eq!(out["content"][0]["text"], "hi");
    assert_eq!(out["usage"]["input_tokens"], 3);
    assert_eq!(out["usage"]["output_tokens"], 1);
}

#[test]
fn anthropic_cache_tokens_parsed_and_rewritten() {
    // 非流式 Anthropic 响应携带 cache 字段：parse 读到、同协议 build_response 按需回写。
    let resp = v(r#"{"model":"claude","content":[{"type":"text","text":"hi"}],
        "stop_reason":"end_turn",
        "usage":{"input_tokens":100,"output_tokens":50,"cache_creation_input_tokens":4000,"cache_read_input_tokens":8000}}"#);
    let ir = anthropic::parse_response(&resp).unwrap();
    assert_eq!(ir.usage.prompt_tokens, 100);
    assert_eq!(ir.usage.completion_tokens, 50);
    assert_eq!(ir.usage.cache_creation_tokens, 4000);
    assert_eq!(ir.usage.cache_read_tokens, 8000);

    let out = anthropic::build_response(&ir);
    assert_eq!(out["usage"]["input_tokens"], 100);
    assert_eq!(out["usage"]["output_tokens"], 50);
    assert_eq!(out["usage"]["cache_creation_input_tokens"], 4000);
    assert_eq!(out["usage"]["cache_read_input_tokens"], 8000);
}

#[test]
fn anthropic_cache_zero_omitted_in_rewrite() {
    // cache 为 0 时 build_response 应省略字段，保持与上游协议一致。
    let resp = v(r#"{"model":"claude","content":[{"type":"text","text":"hi"}],
        "stop_reason":"end_turn","usage":{"input_tokens":3,"output_tokens":1}}"#);
    let ir = anthropic::parse_response(&resp).unwrap();
    let out = anthropic::build_response(&ir);
    assert!(out["usage"].get("cache_creation_input_tokens").is_none());
    assert!(out["usage"].get("cache_read_input_tokens").is_none());
}

#[test]
fn anthropic_response_to_openai_with_tool_use() {
    let resp = v(r#"{"model":"claude","content":[
        {"type":"text","text":"calling"},
        {"type":"tool_use","id":"t1","name":"run","input":{"x":1}}],
        "stop_reason":"tool_use","usage":{"input_tokens":5,"output_tokens":2}}"#);
    let ir = anthropic::parse_response(&resp).unwrap();
    assert_eq!(ir.finish_reason, StopReason::ToolUse);
    assert_eq!(ir.content.len(), 2);

    let out = openai::build_response(&ir);
    assert_eq!(out["choices"][0]["finish_reason"], "tool_calls");
    assert_eq!(out["choices"][0]["message"]["tool_calls"][0]["id"], "t1");
    assert_eq!(out["choices"][0]["message"]["tool_calls"][0]["function"]["arguments"], json!({"x":1}).to_string());
    assert_eq!(out["usage"]["total_tokens"], 7);
}

#[test]
fn stop_reason_mappings() {
    // max_tokens 双向
    let r1 = v(r#"{"model":"x","choices":[{"index":0,"message":{"role":"assistant","content":"."},"finish_reason":"length"}]}"#);
    assert_eq!(openai::parse_response(&r1).unwrap().finish_reason, StopReason::Length);
    let r2 = v(r#"{"model":"x","content":[{"type":"text","text":"."}],"stop_reason":"max_tokens"}"#);
    assert_eq!(anthropic::parse_response(&r2).unwrap().finish_reason, StopReason::Length);
}

#[test]
fn anthropic_builtin_tool_stripped_when_to_openai() {
    // Anthropic 客户端声明了内置 web_search + 一个普通 function。
    let req = v(r#"{"model":"claude","max_tokens":200,"messages":[{"role":"user","content":"hi"}],
        "tools":[
            {"type":"web_search_20250305","name":"web_search","max_uses":5},
            {"name":"get_weather","description":"天气","input_schema":{"type":"object","properties":{"city":{"type":"string"}}}}
        ]}"#);
    let ir = anthropic::parse_request(&req).unwrap();
    // IR 正确区分两类工具
    assert_eq!(ir.tools.len(), 2);
    assert_eq!(ir.tools[0].kind, ToolKind::AnthropicBuiltin);
    assert_eq!(ir.tools[1].kind, ToolKind::Function);

    // → OpenAI：内置工具被剔除，仅保留 function
    let out = openai::build_request(&ir);
    let tools = out["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 1, "内置工具应被剔除");
    assert_eq!(tools[0]["function"]["name"], "get_weather");
    // function schema 原样保留（已是合法 object）
    assert_eq!(tools[0]["function"]["parameters"]["type"], "object");
    assert_eq!(tools[0]["function"]["parameters"]["properties"]["city"]["type"], "string");
}

#[test]
fn openai_function_schema_normalized_when_type_missing() {
    // 普通 function 的 parameters 缺 type（空对象）——复现 DeepSeek 400 的根因。
    // 这种情况可能来自某些客户端或上游回传，归一化应补 type=object。
    let ir = ChatRequest {
        model: "deepseek".into(),
        system: None,
        messages: vec![],
        tools: vec![ToolDef {
            name: "noop".into(),
            description: None,
            input_schema: json!({}), // 缺 type —— 复现 400 根因
            kind: ToolKind::Function,
            raw: None,
        }],
        params: Params::default(),
        stream: false,
    };
    let out = openai::build_request(&ir);
    let params = &out["tools"][0]["function"]["parameters"];
    assert_eq!(params["type"], "object", "缺 type 时应补 object");
    assert!(params["properties"].is_object(), "应补空 properties");
}

#[test]
fn anthropic_builtin_tool_preserved_same_protocol() {
    // 同协议（Anthropic→Anthropic）透传：内置工具应原样还原，能力不丢。
    let req = v(r#"{"model":"claude","max_tokens":200,"messages":[{"role":"user","content":"hi"}],
        "tools":[
            {"type":"web_search_20250305","name":"web_search","max_uses":5},
            {"name":"get_weather","description":"天气","input_schema":{"type":"object","properties":{"city":{"type":"string"}}}}
        ]}"#);
    let ir = anthropic::parse_request(&req).unwrap();
    let out = anthropic::build_request(&ir);
    let tools = out["tools"].as_array().unwrap();
    assert_eq!(tools.len(), 2, "同协议不剔除任何工具");
    // 内置工具：保留原始 type 等服务端字段
    assert_eq!(tools[0]["type"], "web_search_20250305");
    assert_eq!(tools[0]["name"], "web_search");
    assert_eq!(tools[0]["max_uses"], 5, "raw 中的额外字段应保留");
    // 普通 function：结构正确
    assert_eq!(tools[1]["name"], "get_weather");
    assert_eq!(tools[1]["input_schema"]["properties"]["city"]["type"], "string");
}

#[test]
fn anthropic_thinking_passthrough_same_protocol() {
    // 客户端发 thinking 配置：同协议 anthropic 出口应原样透传给上游，不再被吞掉。
    let req = v(r#"{"model":"claude","max_tokens":200,
        "thinking":{"type":"adaptive"},
        "messages":[{"role":"user","content":"hi"}]}"#);
    let ir = anthropic::parse_request(&req).unwrap();
    assert_eq!(ir.params.thinking, Some(json!({"type":"adaptive"})));

    let out = anthropic::build_request(&ir);
    assert_eq!(out["thinking"], json!({"type":"adaptive"}), "同协议应透传 thinking");

    // 跨协议转 openai：openai 不认 anthropic 的 thinking 字段，不应注入。
    let out_oai = openai::build_request(&ir);
    assert!(out_oai.get("thinking").is_none(), "openai 出口不应注入 thinking");
}

#[test]
fn anthropic_thinking_absent_when_missing() {
    // 无 thinking 字段时不注入；null 也不当成配置。
    let req = v(r#"{"model":"claude","max_tokens":200,
        "thinking":null,
        "messages":[{"role":"user","content":"hi"}]}"#);
    let ir = anthropic::parse_request(&req).unwrap();
    assert!(ir.params.thinking.is_none());
    let out = anthropic::build_request(&ir);
    assert!(out.get("thinking").is_none());
}

#[test]
fn openai_response_cached_tokens_split_for_billing() {
    // OpenAI usage：prompt_tokens 为输入总量，prompt_tokens_details.cached_tokens 为其中缓存命中子集。
    // IR 应归一化为计费语义：prompt_tokens 只留未缓存部分（按 input 单价），cache_read_tokens 放缓存命中（按 cache_read 单价）。
    let resp = v(r#"{"model":"gpt-4o","choices":[{"index":0,
        "message":{"role":"assistant","content":"hi"},"finish_reason":"stop"}],
        "usage":{"prompt_tokens":13219,"completion_tokens":53,"total_tokens":13272,
                 "prompt_tokens_details":{"cached_tokens":10560}}}"#);
    let ir = openai::parse_response(&resp).unwrap();
    assert_eq!(ir.usage.prompt_tokens, 13219 - 10560, "prompt_tokens 应只含未缓存部分");
    assert_eq!(ir.usage.cache_read_tokens, 10560, "缓存命中应进 cache_read_tokens");
    assert_eq!(ir.usage.completion_tokens, 53);
}

#[test]
fn openai_response_no_cached_tokens_untouched() {
    // 无 cached_tokens 时行为不变。
    let resp = v(r#"{"model":"gpt-4o","choices":[{"index":0,
        "message":{"role":"assistant","content":"hi"},"finish_reason":"stop"}],
        "usage":{"prompt_tokens":100,"completion_tokens":5,"total_tokens":105}}"#);
    let ir = openai::parse_response(&resp).unwrap();
    assert_eq!(ir.usage.prompt_tokens, 100);
    assert_eq!(ir.usage.cache_read_tokens, 0);
}

#[test]
fn openai_build_response_reassembles_prompt_total_and_details() {
    // IR 内部 prompt_tokens 只含未缓存；build_response 给 openai 客户端时还原总量 + prompt_tokens_details。
    let ir = ChatResponse {
        model: "gpt-4o".into(),
        content: vec![ContentBlock::Text("hi".into())],
        finish_reason: StopReason::Stop,
        usage: Usage {
            prompt_tokens: 2659,       // 未缓存
            completion_tokens: 53,
            cache_read_tokens: 10560,  // 缓存命中
            ..Default::default()
        },
        reasoning: None,
        reasoning_signature: None,
    };
    let out = openai::build_response(&ir);
    assert_eq!(out["usage"]["prompt_tokens"], 2659 + 10560, "应还原为 openai 总量语义");
    assert_eq!(out["usage"]["total_tokens"], 2659 + 10560 + 53);
    assert_eq!(out["usage"]["prompt_tokens_details"]["cached_tokens"], 10560);
}

#[test]
fn anthropic_response_thinking_content_and_signature_roundtrip() {
    // 响应方向的 thinking 透传：parse_response 必须读出思考内容与签名（此前落入
    // `_ => {}` 被静默丢弃——思考 token 照常计费但客户端收不到内容）；build_response
    // 需把二者写回 thinking 块，thinking 工具循环依赖签名回传。
    let resp = v(r#"{"model":"claude","content":[
            {"type":"thinking","thinking":"先想一下","signature":"sig-abc"},
            {"type":"text","text":"答案"}
        ],
        "stop_reason":"end_turn",
        "usage":{"input_tokens":10,"output_tokens":20}}"#);
    let ir = anthropic::parse_response(&resp).unwrap();
    assert_eq!(ir.reasoning.as_deref(), Some("先想一下"), "thinking 块应进 reasoning");
    assert_eq!(ir.reasoning_signature.as_deref(), Some("sig-abc"));
    assert_eq!(ir.content.len(), 1, "非 thinking 块照常解析");

    let out = anthropic::build_response(&ir);
    let think = &out["content"][0];
    assert_eq!(think["type"], "thinking");
    assert_eq!(think["thinking"], "先想一下");
    assert_eq!(think["signature"], "sig-abc", "签名应随 thinking 块回传");
    assert_eq!(out["content"][1]["text"], "答案");

    // 无签名的思考块不带空 signature 字段（空串签名对 Anthropic 同样非法）
    let ir2 = gateway_core::ChatResponse {
        model: "claude".into(),
        content: vec![],
        finish_reason: gateway_core::StopReason::Stop,
        usage: Default::default(),
        reasoning: Some("只有内容".into()),
        reasoning_signature: None,
    };
    let out2 = anthropic::build_response(&ir2);
    assert!(out2["content"][0].get("signature").is_none());
}

#[test]
fn anthropic_request_thinking_signature_roundtrip() {
    // 请求方向的 thinking+signature 回传（工具循环）：IR 重建（非 body 透传）路径也必须
    // 保住签名，否则上游以 "thinking 块缺 signature" 拒绝。仅当目标请求带 thinking
    // 配置时输出；无签名（如来自 DeepSeek reasoning_content）不伪造回传。
    let req = v(r#"{"model":"claude","max_tokens":1024,
        "thinking":{"type":"enabled","budget_tokens":2048},
        "messages":[
            {"role":"user","content":"hi"},
            {"role":"assistant","content":[
                {"type":"thinking","thinking":"先想","signature":"sig-req"},
                {"type":"tool_use","id":"t1","name":"f","input":{}}
            ]},
            {"role":"user","content":[{"type":"tool_result","tool_use_id":"t1","content":"42"}]}
        ]}"#);
    let ir = anthropic::parse_request(&req).unwrap();
    let assistant = ir.messages.iter().find(|m| m.role == Role::Assistant).unwrap();
    assert_eq!(assistant.reasoning.as_deref(), Some("先想"));
    assert_eq!(assistant.reasoning_signature.as_deref(), Some("sig-req"));

    let out = anthropic::build_request(&ir);
    let think = &out["messages"][1]["content"][0];
    assert_eq!(think["type"], "thinking");
    assert_eq!(think["signature"], "sig-req", "IR 重建的请求应带回 thinking 签名");

    // 目标未开启 thinking：不输出 thinking 块（上游会拒收），thinking 文本静默丢弃
    let req2 = v(r#"{"model":"claude","max_tokens":1024,
        "messages":[
            {"role":"user","content":"hi"},
            {"role":"assistant","content":[
                {"type":"thinking","thinking":"先想","signature":"sig-req"},
                {"type":"text","text":"答案"}
            ]}
        ]}"#);
    let ir2 = anthropic::parse_request(&req2).unwrap();
    let out2 = anthropic::build_request(&ir2);
    let types: Vec<&str> = out2["messages"][1]["content"]
        .as_array()
        .unwrap()
        .iter()
        .map(|b| b["type"].as_str().unwrap())
        .collect();
    assert_eq!(types, vec!["text"], "未开启 thinking 时不得回传 thinking 块");
}
