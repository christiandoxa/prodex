pub(super) struct StructuredLogFieldPolicy {
    pub(super) skip: bool,
    pub(super) known_safe: bool,
    pub(super) free_form: bool,
    pub(super) stable_code: bool,
    pub(super) location: bool,
}

pub(super) fn structured_log_field_policy(key: &str, value: &str) -> StructuredLogFieldPolicy {
    let skip = key
        .bytes()
        .any(|byte| matches!(byte, b'=' | b' ' | b'\t'..=b'\r'));
    let known_safe = matches!(
        key,
        "affinity"
            | "acceptance_state"
            | "balance"
            | "cold_start_jobs"
            | "excluded_count"
            | "effective_model"
            | "eligible_profiles_remaining"
            | "fallback"
            | "failure_class"
            | "health"
            | "inflight"
            | "mode"
            | "order"
            | "outcome"
            | "performance"
            | "pressure_mode"
            | "profile"
            | "profile_hash"
            | "prompt_cache_bound"
            | "ready"
            | "reason"
            | "reports"
            | "recovery_generation"
            | "recovery_outcome"
            | "requeue_reason"
            | "request"
            | "response_id"
            | "route"
            | "retry_layer"
            | "schema_version"
            | "side_effect_state"
            | "signaled"
            | "soft_limit"
            | "sync_probe_jobs"
            | "payload_b64"
            | "stream"
            | "stream_committed"
            | "trace"
            | "transport"
            | "useful"
            | "wait_ms"
            | "waited_ms"
            | "last_prompt_requeued"
            | "requested_model"
    );
    let free_form = [
        "error", "message", "detail", "body", "response", "stderr", "panic",
    ]
    .into_iter()
    .any(|name| key.eq_ignore_ascii_case(name));
    let stable_code = (1..=128).contains(&value.len())
        && !value.contains("sk-")
        && !value.contains("sk_")
        && value.bytes().all(|byte| {
            byte.is_ascii_lowercase()
                || byte.is_ascii_digit()
                || matches!(byte, b'_' | b'-' | b'.' | b':')
        });
    let location = ["path", "url", "endpoint"]
        .into_iter()
        .any(|name| key.eq_ignore_ascii_case(name))
        || ["_path", "_url", "_endpoint"]
            .into_iter()
            .any(|suffix| key.ends_with(suffix));
    StructuredLogFieldPolicy {
        skip,
        known_safe,
        free_form,
        stable_code,
        location,
    }
}

pub(super) struct SanitizedLogText {
    pub(super) value: String,
    pub(super) quote_required: bool,
}

pub(super) fn sanitize_log_text(value: &str) -> SanitizedLogText {
    let mut quote_required = value.is_empty();
    let value = value
        .chars()
        .map(|ch| {
            let ch = if ch.is_control() { ' ' } else { ch };
            quote_required |= matches!(ch, ' ' | '"' | '\\');
            ch
        })
        .collect();
    SanitizedLogText {
        value,
        quote_required,
    }
}

pub(super) fn strip_log_location(value: &str) -> String {
    let location = value.find(['?', '#']).map_or(value, |end| &value[..end]);
    // Treat everything through the final @ as user info, even in a malformed location.
    if let Some((scheme, rest)) = location.split_once("://")
        && let Some((_, suffix)) = rest.rsplit_once('@')
    {
        format!("{scheme}://<redacted>@{suffix}")
    } else {
        location.to_owned()
    }
}
