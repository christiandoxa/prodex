use super::{MAX_LOG_DISPLAY_BYTES, OPERATIONAL_SOURCE_LABELS};
use crate::KernelError;

pub fn render_log_event_label(source: &str) -> Result<String, KernelError> {
    if source.len() > MAX_LOG_DISPLAY_BYTES {
        return Err(KernelError::InvalidInput);
    }
    let label = match source {
        "ws" => "WEBSOCKET",
        "turn-context" => "MODEL",
        "session-context" => "SESSION",
        "prompt-engineering" => "PROMPT",
        "tool-output" => "TOOL RESULT",
        source if source.starts_with("tool-call:") => "TOOL CALL",
        source
            if matches!(
                source,
                "tokens" | "hook" | "user" | "assistant" | "reasoning"
            ) || OPERATIONAL_SOURCE_LABELS.contains(&source) =>
        {
            return Ok(source.to_ascii_uppercase());
        }
        source => {
            let prefix = "stream ";
            let length = prefix.len() + source.len();
            if length > MAX_LOG_DISPLAY_BYTES {
                return Err(KernelError::InvalidInput);
            }
            let mut label = String::new();
            label
                .try_reserve_exact(length)
                .map_err(|_| KernelError::Capacity)?;
            label.push_str(prefix);
            label.push_str(source);
            return Ok(label);
        }
    };
    Ok(label.to_owned())
}

#[cfg(test)]
#[path = "labels_tests.rs"]
mod tests;
