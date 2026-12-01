use std::collections::{BTreeSet, VecDeque};
use std::io::{BufRead, BufReader, Read, Result as IoResult};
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
    reader: BufReader<R>,
    pending: VecDeque<u8>,
    at_stream_start: bool,
    data: String,
    binding_recorder: Option<RuntimeCopilotBindingRecorder>,
    seen_response_ids: BTreeSet<String>,
    eof_dispatched: bool,
}

impl<R: Read> RuntimeCopilotResponsesSseBindingReader<R> {
    pub(super) fn new(reader: R, binding_recorder: Option<RuntimeCopilotBindingRecorder>) -> Self {
        Self {
            reader: BufReader::new(reader),
            pending: VecDeque::new(),
            at_stream_start: true,
            data: String::new(),
            binding_recorder,
            seen_response_ids: BTreeSet::new(),
            eof_dispatched: false,
        }
    }

    fn fill_pending(&mut self) -> IoResult<bool> {
        let mut line = Vec::new();
        let read = self.reader.read_until(b'\n', &mut line)?;
        if read == 0 {
            if !self.eof_dispatched {
                self.dispatch_event();
                self.eof_dispatched = true;
            }
            return Ok(false);
        }
        let parser_line = if std::mem::take(&mut self.at_stream_start) {
            runtime_proxy_crate::runtime_sse_without_initial_bom(&line)
        } else {
            line.as_slice()
        };
        self.observe_sse_line(parser_line);
        self.pending.extend(line);
        Ok(true)
    }

    fn observe_sse_line(&mut self, line: &[u8]) {
        let Ok(text) = std::str::from_utf8(line) else {
            return;
        };
        let text = text.trim_end_matches(['\r', '\n']);
        if text.is_empty() {
            self.dispatch_event();
            return;
        }
        if let Some(data) = text.strip_prefix("data:") {
            if !self.data.is_empty() {
                self.data.push('\n');
            }
            self.data.push_str(data.trim_start());
        }
    }

    fn dispatch_event(&mut self) {
        let data = std::mem::take(&mut self.data);
        if data.trim().is_empty() || data.trim() == "[DONE]" {
            return;
        }
        let Some(recorder) = self.binding_recorder.as_ref() else {
            return;
        };
        let Ok(value) = serde_json::from_str::<serde_json::Value>(&data) else {
            return;
        };
        if let Some(response_id) = runtime_copilot_response_id_from_value(&value)
            && self.seen_response_ids.insert(response_id.clone())
        {
            recorder(response_id);
        }
    }
}

impl<R: Read> Read for RuntimeCopilotResponsesSseBindingReader<R> {
    fn read(&mut self, buf: &mut [u8]) -> IoResult<usize> {
        if buf.is_empty() {
            return Ok(0);
        }
        while self.pending.is_empty() {
            if !self.fill_pending()? {
                return Ok(0);
            }
        }
        let mut written = 0;
        while written < buf.len() {
            let Some(byte) = self.pending.pop_front() else {
                break;
            };
            buf[written] = byte;
            written += 1;
        }
        Ok(written)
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
