use crate::RUNTIME_PROXY_BUFFERED_RESPONSE_MAX_BYTES;
use std::collections::BTreeSet;
use std::io::{Read, Result as IoResult};
use std::sync::Arc;

pub(super) type RuntimeCopilotBindingRecorder = Arc<dyn Fn(String) + Send + Sync>;
pub(super) type RuntimeCopilotBindingAcceptance = Arc<dyn Fn() + Send + Sync>;

pub(super) fn runtime_copilot_remember_bindings_from_responses_body(
    recorder: Option<&RuntimeCopilotBindingRecorder>,
    body: &[u8],
) {
    let Some(recorder) = recorder else {
        return;
    };
    let Ok(value) = serde_json::from_slice::<serde_json::Value>(body) else {
        return;
    };
    if let Some(response_id) = runtime_copilot_response_id_from_value(&value) {
        recorder(response_id);
    }
}

pub(super) struct RuntimeCopilotResponsesSseBindingReader<R> {
    reader: R,
    line: Vec<u8>,
    at_stream_start: bool,
    line_overflowed: bool,
    data: String,
    discard_event: bool,
    binding_recorder: Option<RuntimeCopilotBindingRecorder>,
    seen_response_ids: BTreeSet<String>,
}

impl<R: Read> RuntimeCopilotResponsesSseBindingReader<R> {
    pub(super) fn new(reader: R, binding_recorder: Option<RuntimeCopilotBindingRecorder>) -> Self {
        Self {
            reader,
            line: Vec::new(),
            at_stream_start: true,
            line_overflowed: false,
            data: String::new(),
            discard_event: false,
            binding_recorder,
            seen_response_ids: BTreeSet::new(),
        }
    }

    // The size limit applies to binding observations only. Upstream bytes still pass through.
    fn observe_chunk(&mut self, bytes: &[u8]) {
        for piece in bytes.split_inclusive(|&byte| byte == b'\n') {
            if !self.line_overflowed {
                if piece.len() <= RUNTIME_PROXY_BUFFERED_RESPONSE_MAX_BYTES - self.line.len() {
                    self.line.extend_from_slice(piece);
                } else {
                    self.line.clear();
                    self.line_overflowed = true;
                    self.discard_event = true;
                }
            }
            if piece.ends_with(b"\n") {
                self.finish_line();
            }
        }
    }

    fn finish_line(&mut self) {
        let first = std::mem::take(&mut self.at_stream_start);
        let line = if first {
            runtime_proxy_crate::runtime_sse_without_initial_bom(&self.line)
        } else {
            self.line.as_slice()
        };
        if !std::mem::take(&mut self.line_overflowed)
            && let Ok(text) = std::str::from_utf8(line)
        {
            let text = text.trim_end_matches(['\r', '\n']);
            if text.is_empty() {
                self.dispatch_event();
            } else if !self.discard_event
                && let Some(data) = text.strip_prefix("data:").map(str::trim_start)
            {
                let separator = usize::from(!self.data.is_empty());
                if data.len() + separator
                    > RUNTIME_PROXY_BUFFERED_RESPONSE_MAX_BYTES - self.data.len()
                {
                    self.discard_event = true;
                } else {
                    if separator != 0 {
                        self.data.push('\n');
                    }
                    self.data.push_str(data);
                }
            }
        }
        self.line.clear();
    }

    fn dispatch_event(&mut self) {
        if !std::mem::take(&mut self.discard_event)
            && let Some(recorder) = self.binding_recorder.as_ref()
            && let Ok(value) = serde_json::from_str::<serde_json::Value>(&self.data)
            && let Some(response_id) = runtime_copilot_response_id_from_value(&value)
            && self.seen_response_ids.insert(response_id.clone())
        {
            recorder(response_id);
        }
        self.data.clear();
    }
}

impl<R: Read> Read for RuntimeCopilotResponsesSseBindingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> IoResult<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        let read = self.reader.read(buf)?;
        if self.binding_recorder.is_none() {
            return Ok(read);
        }
        if read > 0 {
            self.observe_chunk(&buf[..read]);
        } else {
            // Observe a final event without a blank line before returning EOF.
            if !self.line.is_empty() || self.line_overflowed {
                self.finish_line();
            }
            self.dispatch_event();
        }
        Ok(read)
    }
}

fn runtime_copilot_response_id_from_value(value: &serde_json::Value) -> Option<String> {
    prodex_provider_core::copilot_provider_core_response_id_from_value(value)
        .or_else(|| {
            value
                .get("responseId")
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
        })
        .or_else(|| {
            value
                .get("message")
                .and_then(|message| message.get("id"))
                .and_then(serde_json::Value::as_str)
                .map(str::to_string)
        })
        .map(|response_id| response_id.trim().to_string())
        .filter(|response_id| !response_id.is_empty())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    #[test]
    fn binding_reader_forwards_partial_lines_before_reading_more() {
        let first = b"data: {\"id\":";
        let upstream = first.as_slice().chain(std::io::repeat(b' ').take(1));
        let mut reader =
            RuntimeCopilotResponsesSseBindingReader::new(upstream, Some(Arc::new(|_| {})));
        let mut buf = [0; 32];

        let count = reader.read(&mut buf).unwrap();

        assert_eq!(&buf[..count], first);
    }

    #[test]
    fn binding_reader_forwards_large_events_and_recovers_after_them() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&seen);
        let recorder: RuntimeCopilotBindingRecorder = Arc::new(move |id| {
            captured.lock().unwrap().push(id);
        });
        let limit = RUNTIME_PROXY_BUFFERED_RESPONSE_MAX_BYTES;
        let chunk = "x".repeat(limit / 2);
        let source = format!(
            "data: {{\"id\":\"too-large-line\",\"details\":\"{chunk}{chunk}\"}}\n\n\
             data: {{\"id\":\"too-large-event\",\n\
             data: \"one\":\"{chunk}\",\n\
             data: \"two\":\"{chunk}\"}}\n\n\
             data: {{\"id\":\"next-response\"}}"
        );
        let mut reader =
            RuntimeCopilotResponsesSseBindingReader::new(source.as_bytes(), Some(recorder));
        let mut output = Vec::new();

        reader.read_to_end(&mut output).unwrap();

        assert_eq!(output, source.as_bytes());
        assert_eq!(*seen.lock().unwrap(), ["next-response"]);
    }

    #[test]
    fn binding_recorder_reads_native_provider_response_shapes() {
        let seen = Arc::new(Mutex::new(Vec::new()));
        let captured = Arc::clone(&seen);
        let recorder: RuntimeCopilotBindingRecorder = Arc::new(move |response_id| {
            captured.lock().unwrap().push(response_id);
        });
        for body in [
            br#"{"responseId":"gemini-response"}"#.as_slice(),
            br#"{"message":{"id":"anthropic-message"}}"#.as_slice(),
            br#"{"id":"kiro-response"}"#.as_slice(),
        ] {
            runtime_copilot_remember_bindings_from_responses_body(Some(&recorder), body);
        }
        assert_eq!(
            *seen.lock().unwrap(),
            vec![
                "gemini-response".to_string(),
                "anthropic-message".to_string(),
                "kiro-response".to_string(),
            ]
        );
    }
}
