mod fields;

use crate::KernelError;
use crate::json_scan::raw::{last_member, nonblank_string, string_body, trim_start};
use crate::json_scan::{scan_value, skip_whitespace};
use fields::{headers_state, scan_usage};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuntimeResponseMetadataJsonPlan {
    pub response_ids: [Option<(usize, usize)>; 3],
    pub event_type: Option<(usize, usize)>,
    pub turn_state: Option<(usize, usize)>,
    pub headers_turn_state: Option<(usize, usize)>,
    pub token_usage_present: bool,
    pub token_usage_spans: [Option<(usize, usize)>; 4],
}

pub fn runtime_response_event_is_completed(event_type: Option<&str>) -> Result<bool, KernelError> {
    Ok(event_type == Some("response.completed"))
}

fn response_ids<'a>(root: &'a str, response: Option<&'a str>) -> [Option<&'a str>; 3] {
    let root_id = last_member(root, "object")
        .and_then(string_body)
        .filter(|object| *object == "response" || object.ends_with(".response"))
        .and_then(|_| last_member(root, "id"));
    let candidates = [
        response.and_then(|response| last_member(response, "id")),
        last_member(root, "response_id"),
        root_id,
    ];
    let mut selected = [None; 3];
    let mut count = 0;
    for candidate in candidates
        .into_iter()
        .flatten()
        .filter(|token| string_body(token).is_some())
    {
        if !selected[..count].contains(&Some(candidate)) {
            selected[count] = Some(candidate);
            count += 1;
        }
    }
    selected
}

fn body_turn_state(object: &str) -> Option<&str> {
    ["turn_state", "turnState"]
        .into_iter()
        .find_map(|key| last_member(object, key).filter(|token| nonblank_string(token)))
}

pub fn runtime_response_metadata_json(
    raw: &str,
) -> Result<RuntimeResponseMetadataJsonPlan, KernelError> {
    let trimmed = trim_start(raw);
    let tail = scan_value(trimmed.as_bytes(), 0)
        .filter(|tail| skip_whitespace(tail).is_empty())
        .ok_or(KernelError::InvalidInput)?;
    let root = &trimmed[..trimmed.len() - tail.len()];

    // Every selected token is borrowed verbatim from the original argument.
    let span = |token: &str| {
        let start = token.as_ptr() as usize - raw.as_ptr() as usize;
        (start, start + token.len())
    };
    let response = last_member(root, "response");
    let turn_state = response
        .and_then(|response| last_member(response, "headers"))
        .and_then(headers_state)
        .or_else(|| last_member(root, "headers").and_then(headers_state))
        .or_else(|| response.and_then(body_turn_state))
        .or_else(|| body_turn_state(root));
    let token_usage_spans = scan_usage(root)
        .unwrap_or_default()
        .map(|token| token.map(span));
    Ok(RuntimeResponseMetadataJsonPlan {
        response_ids: response_ids(root, response).map(|token| token.map(span)),
        event_type: last_member(root, "type")
            .filter(|token| nonblank_string(token))
            .map(span),
        turn_state: turn_state.map(span),
        headers_turn_state: headers_state(root).map(span),
        token_usage_present: token_usage_spans.iter().any(Option::is_some),
        token_usage_spans,
    })
}

#[cfg(test)]
mod response_metadata_tests {
    use super::runtime_response_metadata_json;

    fn token(raw: &str, span: Option<(usize, usize)>) -> Option<&str> {
        span.map(|(start, end)| &raw[start..end])
    }

    #[test]
    fn raw_response_metadata_keeps_precedence_trim_and_usage() {
        let raw = r#"{
            "type":" response.completed ",
            "response":{
                "id":"resp-a",
                "headers":{"X-CODEX-TURN-STATE":["\t turn-a \n"]},
                "usage":{
                    "input_tokens":41,
                    "input_tokens_details":{"cached_tokens":11},
                    "output_tokens":9,
                    "output_tokens_details":{"reasoning_tokens":3}
                }
            },
            "response_id":"resp-a",
            "object":"response",
            "id":"resp-a"
        }"#;
        let plan = runtime_response_metadata_json(raw).unwrap();

        assert_eq!(token(raw, plan.response_ids[0]), Some(r#""resp-a""#));
        assert_eq!(plan.response_ids[1], None);
        assert_eq!(
            token(raw, plan.event_type),
            Some(r#"" response.completed ""#)
        );
        assert_eq!(token(raw, plan.turn_state), Some(r#""\t turn-a \n""#));
        assert_eq!(plan.headers_turn_state, None);
        assert!(plan.token_usage_present);
        let numbers = plan
            .token_usage_spans
            .map(|span| span.map(|(start, end)| raw[start..end].to_string()));
        assert_eq!(
            numbers,
            [
                Some("41".to_string()),
                Some("11".to_string()),
                Some("9".to_string()),
                Some("3".to_string())
            ]
        );

        let empty = runtime_response_metadata_json("{}").unwrap();
        assert_eq!(empty.response_ids, [None; 3]);
        assert_eq!(empty.event_type, None);
        assert_eq!(empty.turn_state, None);
        assert_eq!(empty.headers_turn_state, None);
        assert!(!empty.token_usage_present);
        assert_eq!(empty.token_usage_spans, [None; 4]);
    }

    #[test]
    fn turn_state_uses_the_first_usable_header_and_nested_response_precedence() {
        let raw = r#"{
            "x-codex-turn-state":["\t","direct"],
            "headers":[["x-codex-turn-state",""],{"key":"x-codex-turn-state","values":[null,"outer"]}],
            "response":{
                "headers":{"X-Codex-Turn-State":["\u3000",["first"]],"x-codex-turn-state":"second"},
                "turn_state":"body"
            }
        }"#;
        let plan = runtime_response_metadata_json(raw).unwrap();
        assert_eq!(token(raw, plan.turn_state), Some(r#""first""#));
        assert_eq!(token(raw, plan.headers_turn_state), Some(r#""direct""#));
    }

    #[test]
    fn token_usage_scan_stops_at_the_node_budget() {
        for (count, expected) in [(2_045, Some("7")), (2_046, None)] {
            let prefix = vec!["null"; count].join(",");
            let raw =
                format!(r#"{{"before":[{prefix}],"later":{{"usage":{{"prompt_tokens":7}}}}}}"#);
            let plan = runtime_response_metadata_json(&raw).unwrap();
            assert_eq!(token(&raw, plan.token_usage_spans[0]), expected);
            assert_eq!(plan.token_usage_present, expected.is_some());
        }
    }
}
