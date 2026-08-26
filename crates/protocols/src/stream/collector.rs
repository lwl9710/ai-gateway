//! 事件流聚合：把 ChatEvent 流聚合成非流式 `ChatResponse`。
//!
//! 用于上游对流式标记不敏感、对非流式请求也返回 SSE 时，将其还原为完整响应。

use std::collections::BTreeMap;

use gateway_core::{ChatEvent, ChatResponse, ContentBlock, StopReason, Usage};
use serde_json::Value;

#[derive(Default)]
struct ToolAcc {
    id: String,
    name: String,
    args: String,
}

#[derive(Default)]
pub struct StreamCollector {
    model: String,
    text: String,
    reasoning: String,
    reasoning_signature: Option<String>,
    tools: BTreeMap<usize, ToolAcc>,
    usage: Usage,
    finish: Option<StopReason>,
}

impl StreamCollector {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn push(&mut self, ev: ChatEvent) {
        match ev {
            ChatEvent::Start { model } => self.model = model,
            ChatEvent::TextDelta(s) => self.text.push_str(&s),
            ChatEvent::ReasoningDelta(s) => self.reasoning.push_str(&s),
            ChatEvent::ReasoningSignature(s) => self.reasoning_signature = Some(s),
            ChatEvent::ToolUseStart { tool_index, id, name } => {
                let t = self.tools.entry(tool_index).or_default();
                t.id = id;
                t.name = name;
            }
            ChatEvent::ToolUseDelta { tool_index, fragment } => {
                self.tools
                    .entry(tool_index)
                    .or_default()
                    .args
                    .push_str(&fragment);
            }
            ChatEvent::ToolUseEnd { .. } => {}
            ChatEvent::Usage(u) => {
                self.usage = u;
            }
            ChatEvent::Finish { reason } => self.finish = Some(reason),
        }
    }

    pub fn finish(self) -> ChatResponse {
        let mut content = Vec::new();
        if !self.text.is_empty() {
            content.push(ContentBlock::Text(self.text));
        }
        for (_, t) in self.tools {
            let input: Value = serde_json::from_str(&t.args).unwrap_or(Value::Null);
            content.push(ContentBlock::ToolUse {
                id: t.id,
                name: t.name,
                input,
            });
        }
        ChatResponse {
            model: self.model,
            content,
            finish_reason: self.finish.unwrap_or(StopReason::Stop),
            usage: self.usage,
            reasoning: if self.reasoning.is_empty() { None } else { Some(self.reasoning) },
            reasoning_signature: self.reasoning_signature,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn collector_aggregates_text_and_tools() {
        let mut c = StreamCollector::new();
        c.push(ChatEvent::Start { model: "m".into() });
        c.push(ChatEvent::TextDelta("Hello ".into()));
        c.push(ChatEvent::TextDelta("world".into()));
        c.push(ChatEvent::ToolUseStart { tool_index: 0, id: "t1".into(), name: "get".into() });
        c.push(ChatEvent::ToolUseDelta { tool_index: 0, fragment: "{\"q\":".into() });
        c.push(ChatEvent::ToolUseDelta { tool_index: 0, fragment: "1}".into() });
        c.push(ChatEvent::Usage(Usage { prompt_tokens: 10, completion_tokens: 5, ..Default::default() }));
        c.push(ChatEvent::Finish { reason: StopReason::ToolUse });
        let r = c.finish();
        assert_eq!(r.model, "m");
        assert_eq!(r.content.len(), 2);
        assert_eq!(r.content[0].text(), Some("Hello world"));
        match &r.content[1] {
            ContentBlock::ToolUse { id, name, input } => {
                assert_eq!(id, "t1");
                assert_eq!(name, "get");
                assert_eq!(input["q"].as_u64(), Some(1));
            }
            other => panic!("expected tool_use, got {:?}", other),
        }
        assert_eq!(r.usage.prompt_tokens, 10);
        assert_eq!(r.usage.completion_tokens, 5);
        assert_eq!(r.finish_reason, StopReason::ToolUse);
    }
}
