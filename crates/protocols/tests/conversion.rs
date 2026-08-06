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
