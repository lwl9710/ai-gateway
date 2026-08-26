//! 协议分派薄封装：按 Protocol 委托给 openai / anthropic 的解析与编码。

use gateway_core::Protocol;
use gateway_protocols::{anthropic, openai};
use serde_json::Value;

pub(super) fn parse_request_by(protocol: Protocol, v: &Value) -> anyhow::Result<gateway_core::ChatRequest> {
    match protocol {
        Protocol::Openai => openai::parse_request(v),
        Protocol::Anthropic => anthropic::parse_request(v),
    }
}

pub(super) fn build_request_by(protocol: Protocol, ir: &gateway_core::ChatRequest) -> Value {
    match protocol {
        Protocol::Openai => openai::build_request(ir),
        Protocol::Anthropic => anthropic::build_request(ir),
    }
}

pub(super) fn parse_response_by(protocol: Protocol, v: &Value) -> anyhow::Result<gateway_core::ChatResponse> {
    match protocol {
        Protocol::Openai => openai::parse_response(v),
        Protocol::Anthropic => anthropic::parse_response(v),
    }
}

pub(super) fn build_response_by(protocol: Protocol, ir: &gateway_core::ChatResponse) -> Value {
    match protocol {
        Protocol::Openai => openai::build_response(ir),
        Protocol::Anthropic => anthropic::build_response(ir),
    }
}
