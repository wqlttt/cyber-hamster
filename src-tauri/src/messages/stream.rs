//! Assemble one complete Messages response. Never save partial text or act on
//! incomplete tool arguments. HTTP chunks need not align with UTF-8 or SSE lines.
use super::{BAD_REPLY, Failure};
use serde_json::{Value, json};

const INCOMPLETE: &str = "流式回复中断，未保存不完整的总结。";
#[derive(Default)]
pub(super) struct Decoder {
    line: Vec<u8>,
    data: String,
    started: bool,
    blocks: Vec<Value>,
    current: Option<Value>,
    input: String,
    reason: Option<String>,
}

impl Decoder {
    pub(super) fn push(&mut self, chunk: &[u8]) -> Result<Option<Value>, Failure> {
        for part in chunk.split_inclusive(|&b| b == b'\n') {
            self.line.extend_from_slice(part);
            if !self.line.ends_with(b"\n") {
                continue;
            }
            let line = std::str::from_utf8(&self.line)
                .map_err(|_| BAD_REPLY)?
                .trim_end_matches(['\r', '\n'])
                .trim_start_matches('\u{feff}');
            if let Some(data) = line.strip_prefix("data:") {
                self.data.push_str(data.strip_prefix(' ').unwrap_or(data));
                self.data.push('\n');
            } else if line.is_empty() && !self.data.is_empty() {
                let event: Value = serde_json::from_str(&self.data).map_err(|_| INCOMPLETE)?;
                self.data.clear();
                if let Some(reply) = self.event(event)? {
                    return Ok(Some(reply));
                }
            }
            self.line.clear();
        }
        Ok(None)
    }

    pub(super) fn finish(&mut self) -> Result<Value, Failure> {
        self.push(b"\n\n")?.ok_or_else(|| INCOMPLETE.into())
    }

    fn event(&mut self, mut event: Value) -> Result<Option<Value>, Failure> {
        let kind = event["type"].as_str().ok_or(BAD_REPLY)?;
        let next = event["index"].as_u64() == Some(self.blocks.len() as u64);
        match kind {
            "ping" => {}
            "error" => return Err("模型服务在流式回复中返回错误，未保存总结。".into()),
            "message_start" if !self.started => {
                self.started = true;
            }
            "content_block_start"
                if self.started && next && self.current.is_none() && self.reason.is_none() =>
            {
                let block = event["content_block"].take();
                block["type"].as_str().ok_or(BAD_REPLY)?;
                self.current = Some(block);
            }
            "content_block_delta" if next => {
                let block = self.current.as_mut().ok_or(BAD_REPLY)?;
                let delta = &event["delta"];
                let field = match delta["type"].as_str() {
                    Some("text_delta") if block["type"] == "text" => "text",
                    Some("thinking_delta") if block["type"] == "thinking" => "thinking",
                    Some("signature_delta") => "signature",
                    Some("input_json_delta")
                        if block["type"] == "tool_use" || block["type"] == "server_tool_use" =>
                    {
                        self.input
                            .push_str(delta["partial_json"].as_str().ok_or(BAD_REPLY)?);
                        return Ok(None);
                    }
                    Some("citations_delta") => return Ok(None),
                    _ => return Err(BAD_REPLY.into()),
                };
                let mut value = block[field].take();
                if value.is_null() {
                    value = json!("");
                }
                let Value::String(text) = &mut value else {
                    return Err(BAD_REPLY.into());
                };
                text.push_str(delta[field].as_str().ok_or(BAD_REPLY)?);
                block[field] = value;
            }
            "content_block_stop" if next => {
                let mut block = self.current.take().ok_or(BAD_REPLY)?;
                if !self.input.trim().is_empty() {
                    block["input"] = serde_json::from_str(&self.input).map_err(|_| INCOMPLETE)?;
                }
                self.input.clear();
                self.blocks.push(block);
            }
            "message_delta" if self.started && self.current.is_none() => {
                if let Some(reason) = event["delta"]["stop_reason"].as_str() {
                    if self.reason.is_some() {
                        return Err(BAD_REPLY.into());
                    }
                    self.reason = Some(reason.into());
                }
            }
            "message_stop" if self.started && self.current.is_none() => {
                let reason = self.reason.take().ok_or(INCOMPLETE)?;
                return Ok(Some(json!({"stop_reason":reason,"content":self.blocks})));
            }
            "message_start"
            | "message_delta"
            | "message_stop"
            | "content_block_start"
            | "content_block_stop"
            | "content_block_delta" => return Err(INCOMPLETE.into()),
            _ => {} // Forward-compatible SSE events with no content.
        }
        Ok(None)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(events: &[Value]) -> String {
        events
            .iter()
            .map(|e| format!("event: {}\r\ndata: {e}\r\n\r\n", e["type"]))
            .collect()
    }
    #[test]
    fn arbitrary_chunks_and_split_unicode_and_tool_input() {
        let wire = body(&[
            json!({"type":"message_start","message":{"content":[]}}),
            json!({"type":"ping"}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":""}}),
            json!({"type":"content_block_delta","index":0,"delta":{"type":"text_delta","text":"读取中"}}),
            json!({"type":"content_block_stop","index":0}),
            json!({"type":"content_block_start","index":1,"content_block":{"type":"tool_use","name":"web_fetch","id":"call1","input":{}}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"{\"url\":"}}),
            json!({"type":"content_block_delta","index":1,"delta":{"type":"input_json_delta","partial_json":"\"https://example.com/\"}"}}),
            json!({"type":"content_block_stop","index":1}),
            json!({"type":"message_delta","delta":{"stop_reason":"tool_use"}}),
            json!({"type":"message_stop"}),
        ]);
        for size in [1, 2, 7, 64, wire.len()] {
            let mut decoder = Decoder::default();
            let result = wire
                .as_bytes()
                .chunks(size)
                .find_map(|c| decoder.push(c).unwrap())
                .unwrap();
            assert_eq!(result["content"][0]["text"], "读取中");
            assert_eq!(result["content"][1]["input"]["url"], "https://example.com/");
            assert_eq!(result["stop_reason"], "tool_use");
        }
    }
    #[test]
    fn truncated_or_failed_stream_is_not_an_answer() {
        let start = body(&[
            json!({"type":"message_start"}),
            json!({"type":"content_block_start","index":0,"content_block":{"type":"text","text":"partial"}}),
        ]);
        for suffix in [
            "",
            "data: [DONE]",
            "data: {\"type\":\"error\"}",
            "data: {\"type\":\"message_stop\"}",
            "data: {\"type\":\"content_block_stop\",\"index\":2}",
        ] {
            let mut d = Decoder::default();
            assert!(
                d.push(format!("{start}{suffix}").as_bytes())
                    .unwrap()
                    .is_none()
            );
            assert!(d.finish().is_err());
        }
    }
}
