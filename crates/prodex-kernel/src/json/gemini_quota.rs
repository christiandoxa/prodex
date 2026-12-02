//! Gemini quota, rate-limit, and retry semantics.
use super::{JsonKind, JsonNode, tree::JsonTree};
use crate::KernelError;

mod retry_duration;
pub use retry_duration::{GeminiRetryTextKind, gemini_retry_text_delay_ms};
mod normalized_error;
pub use normalized_error::{gemini_error_normalization_needs_body, gemini_normalized_error_json};

enum QuotaCode {
    TerminalWithMessage,
    Terminal,
    RateLimit,
    Other,
}

fn quota_code(value: &str) -> QuotaCode {
    let value = value.trim();
    let matching = |tokens: &[&str]| tokens.iter().any(|token| value.eq_ignore_ascii_case(token));
    if matching(&["resource_exhausted", "quota_exhausted", "quota_exceeded"]) {
        QuotaCode::TerminalWithMessage
    } else if matching(&["insufficient_g1_credits_balance", "insufficient_quota"]) {
        QuotaCode::Terminal
    } else if matching(&["rate_limit_exceeded", "rate_limit_exceeded_error"]) {
        QuotaCode::RateLimit
    } else {
        QuotaCode::Other
    }
}

fn string_field<'a>(tree: &JsonTree<'a>, index: usize, keys: &[&str]) -> Option<&'a str> {
    let node = &tree.nodes[tree.field(index, keys)?];
    matches!(node.kind, JsonKind::String).then_some(node.text)
}

fn quota_codes(tree: &JsonTree<'_>, index: usize) -> impl Iterator<Item = QuotaCode> {
    ["status", "code", "reason"]
        .into_iter()
        .filter_map(move |key| string_field(tree, index, &[key]))
        .map(quota_code)
}

fn limit_name<'a>(tree: &JsonTree<'a>, index: usize) -> Option<&'a str> {
    string_field(tree, index, &["quotaId", "quota_limit", "quotaLimit"])
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeminiQuotaBodyPlan {
    pub terminal_quota: bool,
    pub rate_limit: bool,
    pub quota_message: Option<String>,
}

pub fn gemini_quota_body_plan(
    nodes: &[JsonNode<'_>],
    raw: &str,
) -> Result<GeminiQuotaBodyPlan, KernelError> {
    let tree = JsonTree::new(nodes, raw)?;
    let mut plan = GeminiQuotaBodyPlan {
        terminal_quota: false,
        rate_limit: false,
        quota_message: None,
    };
    let mut remaining = vec![0];
    // Reverse sibling order determines which quota message takes precedence.
    while let Some(index) = remaining.pop() {
        if matches!(nodes[index].kind, JsonKind::Object) {
            let mut has_quota_message = false;
            for code in quota_codes(&tree, index) {
                match code {
                    QuotaCode::TerminalWithMessage => {
                        plan.terminal_quota = true;
                        has_quota_message = true;
                    }
                    QuotaCode::Terminal => plan.terminal_quota = true,
                    QuotaCode::RateLimit => {
                        plan.rate_limit = true;
                        has_quota_message = true;
                    }
                    QuotaCode::Other => {}
                }
            }
            plan.terminal_quota |= limit_name(&tree, index)
                .is_some_and(|name| name.contains("PerDay") || name.contains("Daily"));
            if has_quota_message && plan.quota_message.is_none() {
                let message = ["message", "detail", "error"]
                    .into_iter()
                    .find_map(|key| string_field(&tree, index, &[key]))
                    .unwrap_or("Gemini account quota was exhausted.");
                plan.quota_message = Some(message.to_owned());
            }
        }
        remaining.extend(tree.children(index));
    }
    Ok(plan)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeminiRetryCandidateKind {
    ExplicitDuration,
    MessageText,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GeminiRetryCandidate<'a> {
    pub kind: GeminiRetryCandidateKind,
    pub text: &'a str,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeminiRetryCandidates<'a> {
    pub floor_ms: u64,
    pub fields: Vec<GeminiRetryCandidate<'a>>,
}

/// Extract retry candidates in node order and compute rate and minute floors.
pub fn gemini_retry_candidates<'a>(
    nodes: &'a [JsonNode<'a>],
    raw: &str,
) -> Result<GeminiRetryCandidates<'a>, KernelError> {
    let tree = JsonTree::new(nodes, raw)?;
    let mut candidates = GeminiRetryCandidates {
        floor_ms: 0,
        fields: Vec::new(),
    };
    for (index, node) in nodes.iter().enumerate() {
        if matches!(node.kind, JsonKind::Object) {
            if quota_codes(&tree, index).any(|code| matches!(code, QuotaCode::RateLimit)) {
                candidates.floor_ms = candidates.floor_ms.max(10_000);
            }
            if limit_name(&tree, index).is_some_and(|name| name.contains("PerMinute")) {
                candidates.floor_ms = candidates.floor_ms.max(60_000);
            }
        }
        if matches!(node.kind, JsonKind::String)
            && node
                .parent
                .is_some_and(|parent| matches!(nodes[parent].kind, JsonKind::Object))
        {
            let kind = match node.key {
                "retryDelay" => GeminiRetryCandidateKind::ExplicitDuration,
                "message" | "detail" | "error" => GeminiRetryCandidateKind::MessageText,
                _ => continue,
            };
            candidates.fields.push(GeminiRetryCandidate {
                kind,
                text: node.text,
            });
        }
    }
    Ok(candidates)
}

/// Select the largest positive delay across upstream frames and quota floors.
pub fn gemini_retry_delay_max(candidates_ms: &[u64]) -> Result<Option<u64>, KernelError> {
    Ok(candidates_ms
        .iter()
        .copied()
        .max()
        .filter(|&delay| delay > 0))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeminiQuotaHttpErrorKind {
    pub admissible: bool,
    pub error_type: String,
    pub error_code: String,
}

fn error_status_needs_body(status_code: u16) -> bool {
    status_code >= 400
}

fn quota_http_admissible(status_code: u16, terminal: bool, rate: bool) -> bool {
    error_status_needs_body(status_code) && (status_code != 429 || terminal || rate)
}

fn quota_error_labels(
    status_code: u16,
    terminal: bool,
    rate: bool,
) -> (&'static str, &'static str) {
    if terminal {
        ("insufficient_quota", "insufficient_quota")
    } else if rate {
        ("rate_limit_error", "rate_limit_exceeded")
    } else {
        match status_code {
            400 => ("invalid_request_error", "bad_request"),
            401 => ("authentication_error", "invalid_authentication"),
            403 => ("permission_error", "permission_denied"),
            404 => ("invalid_request_error", "not_found"),
            500..=599 => ("server_error", "provider_error"),
            _ => ("api_error", "provider_error"),
        }
    }
}

/// Classify an upstream HTTP error and determine whether its body can be normalized.
pub fn gemini_quota_http_error_kind(
    status_code: u16,
    body_terminal: bool,
    value_terminal: bool,
    value_rate: bool,
) -> Result<GeminiQuotaHttpErrorKind, KernelError> {
    let terminal = body_terminal || value_terminal;
    let (error_type, error_code) = quota_error_labels(status_code, terminal, value_rate);
    Ok(GeminiQuotaHttpErrorKind {
        admissible: quota_http_admissible(status_code, terminal, value_rate),
        error_type: error_type.to_owned(),
        error_code: error_code.to_owned(),
    })
}

fn retryable_quota_status(status_code: u16) -> bool {
    matches!(status_code, 403 | 429)
}

/// HTTP statuses eligible for a quota retry.
pub fn gemini_quota_retryable_http_status(status_code: u16) -> Result<bool, KernelError> {
    Ok(retryable_quota_status(status_code))
}

/// Allow precommit rotation only for blocked, eligible responses with an attempt remaining.
pub fn gemini_quota_should_rotate(
    status_code: u16,
    blocked: bool,
    hard_affinity: bool,
    attempt_index: usize,
    attempt_count: usize,
) -> Result<bool, KernelError> {
    Ok(blocked
        && retryable_quota_status(status_code)
        && !hard_affinity
        && attempt_index < attempt_count.saturating_sub(1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::json::JsonKind;

    fn tree<'a>(code: &'a str, message: &'a str, code_key: &'a str) -> Vec<JsonNode<'a>> {
        vec![
            JsonNode {
                kind: JsonKind::Object,
                first_child: Some(1),
                next_sibling: None,
                parent: None,
                key: "",
                text: "",
                raw_start: 0,
                raw_length: 2,
            },
            JsonNode {
                kind: JsonKind::Object,
                first_child: Some(2),
                next_sibling: None,
                parent: Some(0),
                key: "error",
                text: "",
                raw_start: 0,
                raw_length: 2,
            },
            JsonNode {
                kind: JsonKind::String,
                first_child: None,
                next_sibling: Some(3),
                parent: Some(1),
                key: code_key,
                text: code,
                raw_start: 0,
                raw_length: 2,
            },
            JsonNode {
                kind: JsonKind::String,
                first_child: None,
                next_sibling: None,
                parent: Some(1),
                key: "message",
                text: message,
                raw_start: 0,
                raw_length: 2,
            },
        ]
    }

    #[test]
    fn quota_body_visits_earlier_subtrees_after_neutral_last_siblings() {
        for (code, terminal, rate) in [
            ("QUOTA_EXHAUSTED", true, false),
            ("RATE_LIMIT_EXCEEDED", false, true),
        ] {
            let mut nodes = tree(code, "earlier quota detail", "reason");
            nodes[1].next_sibling = Some(4);
            nodes.push(JsonNode {
                kind: JsonKind::String,
                first_child: None,
                next_sibling: None,
                parent: Some(0),
                key: "z",
                text: "neutral last sibling",
                raw_start: 0,
                raw_length: 2,
            });
            assert_eq!(
                gemini_quota_body_plan(&nodes, "{}"),
                Ok(GeminiQuotaBodyPlan {
                    terminal_quota: terminal,
                    rate_limit: rate,
                    quota_message: Some("earlier quota detail".to_string()),
                }),
            );
        }
    }

    #[test]
    fn quota_body_classifies_nested_terminal_rate_and_message() {
        assert_eq!(
            gemini_quota_body_plan(&tree(" RESOURCE_EXHAUSTED ", "limited 🧭", "code"), "{}"),
            Ok(GeminiQuotaBodyPlan {
                terminal_quota: true,
                rate_limit: false,
                quota_message: Some("limited 🧭".to_string()),
            }),
        );
        assert_eq!(
            gemini_quota_body_plan(&tree(" Rate_Limit_Exceeded ", "slow", "status"), "{}"),
            Ok(GeminiQuotaBodyPlan {
                terminal_quota: false,
                rate_limit: true,
                quota_message: Some("slow".to_string()),
            }),
        );
        assert_eq!(
            gemini_quota_body_plan(&tree("ok", "hello", "code"), "{}"),
            Ok(GeminiQuotaBodyPlan {
                terminal_quota: false,
                rate_limit: false,
                quota_message: None,
            }),
        );
    }

    #[test]
    fn quota_body_keeps_default_message_from_last_qualifying_sibling() {
        let mut nodes = tree("quota_exhausted", "earlier message", "code");
        nodes[1].next_sibling = Some(4);
        nodes.extend([
            JsonNode {
                first_child: Some(5),
                next_sibling: None,
                ..nodes[1]
            },
            JsonNode {
                next_sibling: None,
                parent: Some(4),
                text: "rate_limit_exceeded",
                ..nodes[2]
            },
        ]);
        assert_eq!(
            gemini_quota_body_plan(&nodes, "{}"),
            Ok(GeminiQuotaBodyPlan {
                terminal_quota: true,
                rate_limit: true,
                quota_message: Some("Gemini account quota was exhausted.".to_owned()),
            }),
        );
    }

    #[test]
    fn quota_policy_rejects_invalid_utf8_spans_and_tree_links() {
        let mut invalid_span = tree("quota_exhausted", "quota message", "code");
        invalid_span[1].raw_start = 1;
        invalid_span[1].raw_length = 1;
        let mut invalid_parent = tree("quota_exhausted", "quota message", "code");
        invalid_parent[3].parent = Some(2);
        for nodes in [&[][..], &invalid_span, &invalid_parent] {
            assert_eq!(
                gemini_quota_body_plan(nodes, "é"),
                Err(KernelError::InvalidInput)
            );
            assert_eq!(
                gemini_retry_candidates(nodes, "é"),
                Err(KernelError::InvalidInput)
            );
        }
    }

    #[test]
    fn retry_candidates_extract_nested_message_and_rate_floor() {
        let nodes = tree(" rate_limit_exceeded ", "please retry in 1.5s", "code");
        let plan = gemini_retry_candidates(&nodes, "{}").unwrap();
        assert_eq!(plan.floor_ms, 10_000);
        assert_eq!(
            plan.fields,
            vec![GeminiRetryCandidate {
                kind: GeminiRetryCandidateKind::MessageText,
                text: "please retry in 1.5s",
            },]
        );
        assert_eq!(
            gemini_retry_delay_max(&[0, 1500, plan.floor_ms]),
            Ok(Some(10_000))
        );
        assert_eq!(
            gemini_retry_delay_max(&[60_000, 120_500, 9]),
            Ok(Some(120_500))
        );
        assert_eq!(gemini_retry_delay_max(&[]), Ok(None));
        assert_eq!(gemini_retry_delay_max(&[0, 0]), Ok(None));
        assert_eq!(gemini_retry_delay_max(&[u64::MAX, 2]), Ok(Some(u64::MAX)));
    }

    #[test]
    fn quota_http_error_kind_preserves_error_priority_and_unqualified_429_rejection() {
        for (status_code, terminal, rate, admitted, error_type, code) in [
            (200, false, false, false, "api_error", "provider_error"),
            (
                400,
                false,
                false,
                true,
                "invalid_request_error",
                "bad_request",
            ),
            (
                401,
                false,
                false,
                true,
                "authentication_error",
                "invalid_authentication",
            ),
            (
                403,
                false,
                false,
                true,
                "permission_error",
                "permission_denied",
            ),
            (
                404,
                false,
                false,
                true,
                "invalid_request_error",
                "not_found",
            ),
            (429, false, false, false, "api_error", "provider_error"),
            (
                429,
                false,
                true,
                true,
                "rate_limit_error",
                "rate_limit_exceeded",
            ),
            (
                429,
                true,
                false,
                true,
                "insufficient_quota",
                "insufficient_quota",
            ),
            (
                429,
                true,
                true,
                true,
                "insufficient_quota",
                "insufficient_quota",
            ),
            (500, false, false, true, "server_error", "provider_error"),
            (599, false, false, true, "server_error", "provider_error"),
            (600, false, false, true, "api_error", "provider_error"),
            (
                403,
                true,
                false,
                true,
                "insufficient_quota",
                "insufficient_quota",
            ),
        ] {
            let plan = gemini_quota_http_error_kind(status_code, terminal, false, rate).unwrap();
            assert_eq!(plan.admissible, admitted, "{status_code}/{terminal}/{rate}");
            assert_eq!(plan.error_type, error_type);
            assert_eq!(plan.error_code, code);
        }
        assert_eq!(
            gemini_quota_http_error_kind(403, false, true, true)
                .unwrap()
                .error_code,
            "insufficient_quota",
        );
    }

    #[test]
    fn quota_http_retry_rotate_never_breaks_hard_affinity_or_last_attempt() {
        for (status_code, retryable) in [
            (200, false),
            (400, false),
            (401, false),
            (403, true),
            (404, false),
            (429, true),
            (500, false),
        ] {
            assert_eq!(
                gemini_quota_retryable_http_status(status_code),
                Ok(retryable),
                "{status_code}",
            );
            assert_eq!(
                gemini_quota_should_rotate(status_code, true, false, 0, 2),
                Ok(retryable),
            );
            assert_eq!(
                gemini_quota_should_rotate(status_code, false, false, 0, 2),
                Ok(false),
            );
            assert_eq!(
                gemini_quota_should_rotate(status_code, true, true, 0, 2),
                Ok(false),
            );
            assert_eq!(
                gemini_quota_should_rotate(status_code, true, false, 1, 2),
                Ok(false),
            );
        }
        assert_eq!(
            gemini_quota_should_rotate(429, true, false, usize::MAX, usize::MAX),
            Ok(false)
        );
        assert_eq!(
            gemini_quota_should_rotate(429, true, false, 0, 0),
            Ok(false)
        );
        assert_eq!(
            gemini_quota_should_rotate(429, true, false, 0, 1),
            Ok(false)
        );
    }
}
