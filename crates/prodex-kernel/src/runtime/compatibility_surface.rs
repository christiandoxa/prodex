use crate::KernelError;

const MAX_TOOL_LABELS: usize = 1_024;

const ROUTE_RESPONSES: i64 = 0;
const ROUTE_COMPACT: i64 = 1;
const ROUTE_CHAT_COMPLETIONS: i64 = 2;
const ROUTE_STANDARD: i64 = 3;

const FAMILY_UNKNOWN: i64 = 0;
const FAMILY_CODEX: i64 = 1;
const FAMILY_OPENAI_COMPATIBLE: i64 = 2;

const CLIENT_UNKNOWN: i64 = 0;
const CLIENT_CODEX_SUBAGENT: i64 = 1;
const CLIENT_CODEX_CLI: i64 = 2;
const CLIENT_CHAT_COMPLETIONS: i64 = 3;
const CLIENT_RESPONSES: i64 = 4;

const TOOLS: i64 = 1;
const WEB: i64 = 2;
const MCP: i64 = 4;
const COMPUTER: i64 = 8;
const SHELL: i64 = 16;
const APPROVAL: i64 = 32;

fn contains_ascii(value: &str, needle: &str) -> bool {
    value
        .as_bytes()
        .windows(needle.len())
        .any(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
}

fn tool_flags(tool_labels: &[&str], tools_present: i64) -> i64 {
    let mut flags = tools_present;
    for label in tool_labels {
        for (bit, keyword) in [
            (WEB, "web"),
            (MCP, "mcp"),
            (COMPUTER, "computer"),
            (SHELL, "shell"),
            (SHELL, "bash"),
            (APPROVAL, "approval"),
        ] {
            if flags & bit == 0 && contains_ascii(label, keyword) {
                flags |= bit;
            }
        }
    }
    flags
}

pub fn compatibility_surface_plan(
    facts: [i64; 10],
    user_agent: &str,
    tool_labels: &[&str],
) -> Result<[i64; 7], KernelError> {
    let [
        route,
        websocket,
        codex_headers,
        subagent,
        origin,
        stream,
        previous_response,
        turn_state,
        session,
        tools_present,
    ] = facts;
    if !(ROUTE_RESPONSES..=ROUTE_STANDARD).contains(&route)
        || !(-1..=1).contains(&stream)
        || [
            websocket,
            codex_headers,
            subagent,
            origin,
            previous_response,
            turn_state,
            session,
            tools_present,
        ]
        .into_iter()
        .any(|value| !matches!(value, 0 | 1))
        || tool_labels.len() > MAX_TOOL_LABELS
    {
        return Err(KernelError::InvalidInput);
    }
    let is_codex = websocket == 1 || codex_headers == 1 || contains_ascii(user_agent, "codex");
    let (family, client) = if is_codex {
        (
            FAMILY_CODEX,
            if subagent == 1 {
                CLIENT_CODEX_SUBAGENT
            } else {
                CLIENT_CODEX_CLI
            },
        )
    } else {
        match route {
            ROUTE_CHAT_COMPLETIONS => (FAMILY_OPENAI_COMPATIBLE, CLIENT_CHAT_COMPLETIONS),
            ROUTE_STANDARD => (FAMILY_UNKNOWN, CLIENT_UNKNOWN),
            _ => (FAMILY_OPENAI_COMPATIBLE, CLIENT_RESPONSES),
        }
    };
    let streaming = route != ROUTE_COMPACT
        && (websocket == 1 || stream == 1 || (route == ROUTE_RESPONSES && stream != 0));
    let continuation = previous_response | (turn_state << 1) | (session << 2);
    let unknown_client = family == FAMILY_UNKNOWN;
    let missing_turn_state = websocket == 1 && previous_response == 1 && turn_state == 0;
    let warnings = i64::from(unknown_client) | (i64::from(missing_turn_state) << 1);
    Ok([
        family,
        client,
        i64::from(streaming),
        tool_flags(tool_labels, tools_present),
        continuation,
        warnings,
        origin,
    ])
}

fn output_buffer(capacity: usize) -> Result<String, KernelError> {
    let mut output = String::new();
    output
        .try_reserve_exact(capacity)
        .map_err(|_| KernelError::Capacity)?;
    Ok(output)
}

fn render_labels(flags: i64, labels: &[(i64, &str)]) -> Result<String, KernelError> {
    let mask = labels.iter().fold(0, |mask, (bit, _)| mask | bit);
    if flags & !mask != 0 {
        return Err(KernelError::InvalidInput);
    }
    let mut output = output_buffer(64)?;
    for &(bit, label) in labels {
        if flags & bit != 0 {
            if !output.is_empty() {
                output.push('+');
            }
            output.push_str(label);
        }
    }
    if output.is_empty() {
        output.push_str("none");
    }
    Ok(output)
}

/// Render the ordered tool labels for compatibility logging.
pub fn compatibility_tool_surface(flags: i64) -> Result<String, KernelError> {
    render_labels(
        flags,
        &[
            (APPROVAL, "approval"),
            (COMPUTER, "computer"),
            (MCP, "mcp"),
            (SHELL, "shell"),
            (TOOLS, "tools"),
            (WEB, "web"),
        ],
    )
}

/// Render the ordered continuation labels for compatibility logging.
pub fn compatibility_continuation_surface(flags: i64) -> Result<String, KernelError> {
    render_labels(
        flags,
        &[(1, "previous_response"), (4, "session"), (2, "turn_state")],
    )
}

/// Replace each unsafe Unicode scalar in a diagnostic value with one underscore.
pub fn compatibility_log_safe_value(value: &str) -> Result<String, KernelError> {
    let mut output = output_buffer(value.len().max(1))?;
    if value.is_empty() {
        output.push('-');
    } else {
        output.extend(value.chars().map(|ch| {
            if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-' | '/' | ':') {
                ch
            } else {
                '_'
            }
        }));
    }
    Ok(output)
}

/// Trim a user-agent value for diagnostics.
pub fn compatibility_user_agent_display(value: Option<&str>) -> Result<String, KernelError> {
    let value = value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or("-");
    let mut output = output_buffer(value.len())?;
    output.push_str(value);
    Ok(output)
}

#[cfg(test)]
mod diagnostic_text_tests {
    use super::*;

    #[test]
    fn compatibility_field_rendering_preserves_order_and_unicode() {
        for (flags, expected) in [
            (0, "none"),
            (1, "tools"),
            (2, "web"),
            (4, "mcp"),
            (8, "computer"),
            (16, "shell"),
            (32, "approval"),
            (1 | 2 | 16, "shell+tools+web"),
            (63, "approval+computer+mcp+shell+tools+web"),
        ] {
            assert_eq!(compatibility_tool_surface(flags).unwrap(), expected);
        }
        for (flags, expected) in [
            (0, "none"),
            (1, "previous_response"),
            (2, "turn_state"),
            (4, "session"),
            (7, "previous_response+session+turn_state"),
        ] {
            assert_eq!(compatibility_continuation_surface(flags).unwrap(), expected);
        }
        for (value, expected) in [
            ("", "-"),
            ("codex-CLI/v0.5:yes", "codex-CLI/v0.5:yes"),
            ("a b", "a_b"),
            ("a\r\nb", "a__b"),
            ("日本語🧭", "____"),
            ("e\u{301}", "e_"),
            ("a\u{2003}b", "a_b"),
            ("å", "_"),
            ("a\0b", "a_b"),
        ] {
            assert_eq!(
                compatibility_log_safe_value(value).unwrap(),
                expected,
                "{value:?}"
            );
        }
        for (value, expected) in [
            (None, "-"),
            (Some(""), "-"),
            (Some(" \t\u{3000} "), "-"),
            (Some("\u{2003}Codex/1.2\u{3000}"), "Codex/1.2"),
            (Some("Codex Agent 1.2"), "Codex Agent 1.2"),
            (Some(" X \u{2003} Y "), "X \u{2003} Y"),
        ] {
            assert_eq!(
                compatibility_user_agent_display(value).unwrap(),
                expected,
                "{value:?}"
            );
        }
    }

    #[test]
    fn compatibility_rejects_invalid_tags_and_bounds() {
        for index in 0..10 {
            let mut facts = [0; 10];
            facts[index] = 4;
            assert_eq!(
                compatibility_surface_plan(facts, "", &[]),
                Err(KernelError::InvalidInput)
            );
        }
        assert_eq!(
            compatibility_surface_plan([0; 10], "", &["web"; 1025]),
            Err(KernelError::InvalidInput)
        );
        for flags in [-1, 64, i64::MAX] {
            assert_eq!(
                compatibility_tool_surface(flags),
                Err(KernelError::InvalidInput)
            );
        }
        for flags in [-1, 8, i64::MAX] {
            assert_eq!(
                compatibility_continuation_surface(flags),
                Err(KernelError::InvalidInput)
            );
        }
    }
}
