//! 协议适配层：OpenAI / Anthropic 的 ingress（入口解析）与 egress（出口编码）。
//! 双向转换基于 core 的 IR（`协议 → IR → 协议`）。
//! Phase 2A：非流式请求/响应双向转换。Phase 2B：流式事件转换（`stream`）。

pub mod anthropic;
pub mod openai;
pub mod stream;
