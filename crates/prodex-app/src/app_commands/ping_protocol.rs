use super::{PingStatus, classify_ping_failure_status};
use serde_json::value::RawValue;
use std::collections::BTreeMap;

pub(super) fn validate_ping_jsonl(text: &str) -> PingStatus {
    use PingStatus::*;

    let mut thread_started = false;
    let mut turn_started = false;
    let mut saw_model_response = false;
    let mut lines = text.lines().peekable();
    while let Some(line) = lines.next() {
        let Ok(event) = serde_json::from_str::<BTreeMap<String, &RawValue>>(line) else {
            return ProtocolFailed;
        };
        match event.get("type").and_then(|value| raw_string(value)) {
            Some("thread.started")
                if !thread_started
                    && event.get("thread_id").is_some_and(|value| has_text(value)) =>
            {
                thread_started = true;
            }
            Some("turn.started") if thread_started && !turn_started => turn_started = true,
            Some("turn.completed") if turn_started && lines.peek().is_none() => {
                return if saw_model_response {
                    Pass
                } else {
                    UnexpectedResponse
                };
            }
            Some("turn.failed") => {
                return match classify_ping_failure_status(line) {
                    ProcessFailed => TurnFailed,
                    status => status,
                };
            }
            Some("error") => return classify_ping_failure_status(line),
            Some(kind @ ("item.started" | "item.updated" | "item.completed")) if turn_started => {
                let Some(item) = event.get("item").and_then(|value| {
                    serde_json::from_str::<BTreeMap<String, &RawValue>>(value.get()).ok()
                }) else {
                    return ProtocolFailed;
                };
                match item.get("type").and_then(|value| raw_string(value)) {
                    Some("reasoning") => {}
                    Some("agent_message") => {
                        saw_model_response |= kind == "item.completed"
                            && item.get("text").is_some_and(|value| has_text(value));
                    }
                    _ => return ProtocolFailed,
                }
            }
            _ => return ProtocolFailed,
        }
    }
    ProtocolFailed
}

fn raw_string(value: &RawValue) -> Option<&str> {
    value.get().strip_prefix('"')?.strip_suffix('"')
}

fn has_text(value: &RawValue) -> bool {
    let Some(text) = raw_string(value) else {
        return false;
    };
    // Keep the existing handling of escaped output in ping's JSONL protocol.
    let mut bytes = text.bytes();
    while let Some(byte) = bytes.next() {
        match byte {
            b' ' | b'\t' | b'\n' | b'\r' => {}
            b'\\' if matches!(bytes.next(), Some(b'n' | b'r' | b't')) => {}
            _ => return true,
        }
    }
    false
}
