//! Gemini quota, rate-limit, and retry semantics.
use super::{JsonKind, JsonNode, signed, status, tree::JsonTree};
use crate::MojoError;

mod retry_duration;
pub use retry_duration::{GeminiRetryTextKind, gemini_retry_text_delay_ms};
mod normalized_error;
pub use normalized_error::{gemini_error_normalization_needs_body, gemini_normalized_error_json};

unsafe extern "C" {
    fn prodex_gemini_quota_error_kind_v1(
        abi_version: i64,
        http_status: i64,
        body_terminal: i64,
        value_terminal: i64,
        value_rate: i64,
        output_address: u64,
        output_capacity: i64,
        metadata_address: u64,
        metadata_capacity: i64,
    ) -> i64;
    fn prodex_gemini_quota_retryable_http_v1(
        abi_version: i64,
        http_status: i64,
        result_address: u64,
    ) -> i64;
    fn prodex_gemini_quota_rotate_v1(
        abi_version: i64,
        http_status: i64,
        quota_blocked: i64,
        hard_affinity: i64,
        attempt_index: u64,
        attempt_count: u64,
        result_address: u64,
    ) -> i64;
}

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
) -> Result<GeminiQuotaBodyPlan, MojoError> {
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
) -> Result<GeminiRetryCandidates<'a>, MojoError> {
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
pub fn gemini_retry_delay_max(candidates_ms: &[u64]) -> Result<Option<u64>, MojoError> {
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

fn quota_http_boolean(value: i64) -> Result<bool, MojoError> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(MojoError::InvalidOutput),
    }
}

/// HTTP error-kind and unknown-429 admission are exclusively Mojo policies.
/// Rust handles only HTTP response transport and JSON representation.
pub fn gemini_quota_http_error_kind(
    status_code: u16,
    body_terminal: bool,
    value_terminal: bool,
    value_rate: bool,
) -> Result<GeminiQuotaHttpErrorKind, MojoError> {
    let mut body = [0_u8; 128];
    let mut metadata = [-1_i64; 3];
    status(unsafe {
        prodex_gemini_quota_error_kind_v1(
            1,
            i64::from(status_code),
            i64::from(body_terminal),
            i64::from(value_terminal),
            i64::from(value_rate),
            body.as_mut_ptr() as usize as u64,
            signed(body.len())?,
            metadata.as_mut_ptr() as usize as u64,
            signed(metadata.len())?,
        )
    })?;
    let allowed = quota_http_boolean(metadata[0])?;
    let type_len = usize::try_from(metadata[1]).map_err(|_| MojoError::InvalidOutput)?;
    let code_len = usize::try_from(metadata[2]).map_err(|_| MojoError::InvalidOutput)?;
    let total = type_len
        .checked_add(code_len)
        .ok_or(MojoError::InvalidOutput)?;
    if type_len == 0 || code_len == 0 || total > body.len() {
        return Err(MojoError::InvalidOutput);
    }
    let error_type = std::str::from_utf8(&body[..type_len])
        .map_err(|_| MojoError::InvalidOutput)?
        .to_owned();
    let error_code = std::str::from_utf8(&body[type_len..total])
        .map_err(|_| MojoError::InvalidOutput)?
        .to_owned();
    Ok(GeminiQuotaHttpErrorKind {
        admissible: allowed,
        error_type,
        error_code,
    })
}

/// HTTP 403/429 quota-retry status ownership belongs to compiled Mojo.
pub fn gemini_quota_retryable_http_status(status_code: u16) -> Result<bool, MojoError> {
    let mut allowed = -1_i64;
    status(unsafe {
        prodex_gemini_quota_retryable_http_v1(
            1,
            i64::from(status_code),
            (&mut allowed as *mut i64) as usize as u64,
        )
    })?;
    quota_http_boolean(allowed)
}

/// The compiled owner decides precommit quota-response profile rotation.
/// A final attempt and hard-affinity owner never rotate, including at u64 max.
pub fn gemini_quota_should_rotate(
    status_code: u16,
    blocked: bool,
    hard_affinity: bool,
    attempt_index: usize,
    attempt_count: usize,
) -> Result<bool, MojoError> {
    let mut rotate = -1_i64;
    status(unsafe {
        prodex_gemini_quota_rotate_v1(
            1,
            i64::from(status_code),
            i64::from(blocked),
            i64::from(hard_affinity),
            u64::try_from(attempt_index).map_err(|_| MojoError::InvalidInput)?,
            u64::try_from(attempt_count).map_err(|_| MojoError::InvalidInput)?,
            (&mut rotate as *mut i64) as usize as u64,
        )
    })?;
    quota_http_boolean(rotate)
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
                Err(MojoError::InvalidInput)
            );
            assert_eq!(
                gemini_retry_candidates(nodes, "é"),
                Err(MojoError::InvalidInput)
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
    fn mojo_quota_http_error_kind_preserves_error_priority_and_unqualified_429_rejection() {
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
    fn mojo_quota_http_retry_rotate_never_breaks_hard_affinity_or_last_attempt() {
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

    #[test]
    fn mojo_quota_http_abis_reject_bad_flags_and_short_buffer_without_mutation() {
        let mut output = [61_u8; 128];
        let mut meta = [71_i64; 3];
        let buf = output.as_mut_ptr() as usize as u64;
        let metadata = meta.as_mut_ptr() as usize as u64;
        let call = |version, http, terminal, rate, out, cap, meta, meta_cap| unsafe {
            prodex_gemini_quota_error_kind_v1(
                version, http, terminal, 0, rate, out, cap, meta, meta_cap,
            )
        };
        assert_eq!(call(2, 429, 1, 0, buf, 128, metadata, 3), 4);
        assert_eq!(call(1, -1, 1, 0, buf, 128, metadata, 3), 1);
        assert_eq!(call(1, 65536, 1, 0, buf, 128, metadata, 3), 1);
        assert_eq!(call(1, 429, 2, 0, buf, 128, metadata, 3), 1);
        assert_eq!(call(1, 429, 1, -1, buf, 128, metadata, 3), 1);
        assert_eq!(call(1, 429, 1, 0, 0, 128, metadata, 3), 1);
        assert_eq!(call(1, 429, 1, 0, buf, 128, 0, 3), 1);
        assert_eq!(call(1, 429, 1, 0, buf, 128, metadata, 2), 1);
        assert_eq!(call(1, 429, 1, 0, buf, 1, metadata, 3), 3);
        assert_eq!(output, [61; 128]);
        assert_eq!(meta, [71; 3]);

        let mut result = 83_i64;
        let dest = (&mut result as *mut i64) as usize as u64;
        let retry = |version, code, out| unsafe {
            prodex_gemini_quota_retryable_http_v1(version, code, out)
        };
        assert_eq!(retry(2, 429, dest), 4);
        assert_eq!(retry(1, -1, dest), 1);
        assert_eq!(retry(1, 429, 0), 1);
        let rotate = |version, status, blocked, hard, out| unsafe {
            prodex_gemini_quota_rotate_v1(version, status, blocked, hard, 0, 2, out)
        };
        assert_eq!(rotate(2, 429, 1, 0, dest), 4);
        assert_eq!(rotate(1, -1, 1, 0, dest), 1);
        assert_eq!(rotate(1, 429, 2, 0, dest), 1);
        assert_eq!(rotate(1, 429, 1, 2, dest), 1);
        assert_eq!(rotate(1, 429, 1, 0, 0), 1);
        assert_eq!(result, 83);
    }
}
