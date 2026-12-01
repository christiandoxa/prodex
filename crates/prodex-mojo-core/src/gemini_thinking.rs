//! Model family and effort policy shared by Gemini configuration writers.

pub(crate) enum ThinkingSetting {
    Disabled,
    Level(&'static str),
    Budget(u64),
}

fn contains_model_marker(model: &[u8], marker: &[u8]) -> bool {
    model
        .windows(marker.len())
        .any(|part| part.eq_ignore_ascii_case(marker))
}

pub(crate) fn uses_thinking_level(model: &[u8]) -> bool {
    let markers: &[&[u8]] = &[b"gemini-4", b"gemini-3", b"gemma-3", b"gemma-4"];
    markers
        .iter()
        .any(|marker| contains_model_marker(model, marker))
}

pub(crate) fn setting(model: &[u8], effort: Option<&[u8]>) -> ThinkingSetting {
    let matches_effort = |label| effort.is_some_and(|value| value.eq_ignore_ascii_case(label));
    if matches_effort(b"none") || matches_effort(b"minimal") {
        return ThinkingSetting::Disabled;
    }
    if uses_thinking_level(model) {
        let level = if matches_effort(b"low") {
            "LOW"
        } else if matches_effort(b"medium")
            || (effort.is_none() && contains_model_marker(model, b"gemini-4-argon"))
        {
            "MEDIUM"
        } else {
            "HIGH"
        };
        return ThinkingSetting::Level(level);
    }
    let budget = if matches_effort(b"low") {
        1_024
    } else if matches_effort(b"xhigh") {
        24_576
    } else {
        8_192
    };
    ThinkingSetting::Budget(budget)
}
