//! Bounded local inspection over six ordered detector streams.

use prodex_domain::FindingKind;
use std::{cmp::Reverse, fmt};

use super::gateway::next_email;
use super::secret_like::{
    api_key_prefix, ascii_boundary_before, secret_token_end, skip_ascii_whitespace,
    starts_with_ascii_case, unquoted_field_end,
};
use super::{REDACTED, SensitiveKeyKind, redaction_sensitive_key_kind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalInspectionMatch {
    pub start: usize,
    pub end: usize,
    pub kind: FindingKind,
}

impl LocalInspectionMatch {
    const fn new(start: usize, end: usize, kind: FindingKind) -> Self {
        Self { start, end, kind }
    }
}

pub struct LocalInspectionResult {
    pub text: String,
    pub matches: Vec<LocalInspectionMatch>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LocalInspectionLimit;

impl fmt::Display for LocalInspectionLimit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("local inspection finding count exceeded safe limit")
    }
}

impl std::error::Error for LocalInspectionLimit {}

type NextMatch = fn(&str, usize) -> Option<LocalInspectionMatch>;

const DETECTORS: [NextMatch; 6] = [
    next_private_key,
    next_labeled_credential,
    next_bearer_token,
    next_prefixed_api_key,
    next_email_address,
    next_financial_identifier,
];

/// Masks detected or explicitly sensitive content and returns byte spans in the original text.
pub fn inspect_local(
    value: &str,
    sensitive_kind: Option<FindingKind>,
    max_matches: usize,
) -> Result<LocalInspectionResult, LocalInspectionLimit> {
    let output_limit = max_matches
        .checked_mul(REDACTED.len() - 1)
        .and_then(|expansion| value.len().checked_add(expansion))
        .and_then(|limit| limit.checked_add(32))
        .ok_or(LocalInspectionLimit)?;
    let mut matches = Vec::new();
    if let Some(kind) = sensitive_kind {
        if !value.is_empty() {
            if max_matches == 0 {
                return Err(LocalInspectionLimit);
            }
            matches
                .try_reserve_exact(1)
                .map_err(|_| LocalInspectionLimit)?;
            matches.push(LocalInspectionMatch::new(0, value.len(), kind));
        }
    } else {
        matches
            .try_reserve_exact(max_matches.min(value.len()))
            .map_err(|_| LocalInspectionLimit)?;
        let mut heads = DETECTORS.map(|detect| detect(value, 0));
        let mut covered_until = 0;
        // Select the earliest span, preferring the longest span and then the smallest kind.
        while let Some((stream, candidate)) = heads
            .iter()
            .copied()
            .enumerate()
            .filter_map(|(stream, finding)| finding.map(|finding| (stream, finding)))
            .min_by_key(|(_, finding)| (finding.start, Reverse(finding.end), finding.kind))
        {
            if candidate.start >= covered_until {
                if matches.len() == max_matches {
                    return Err(LocalInspectionLimit);
                }
                covered_until = candidate.end;
                matches.push(candidate);
            }
            heads[stream] = DETECTORS[stream](value, candidate.end);
        }
    }

    let removed = matches
        .iter()
        .map(|finding| finding.end - finding.start)
        .sum::<usize>();
    let required = matches
        .len()
        .checked_mul(REDACTED.len())
        .and_then(|replacement| (value.len() - removed).checked_add(replacement))
        .filter(|&length| length <= output_limit)
        .ok_or(LocalInspectionLimit)?;
    let mut text = String::new();
    text.try_reserve_exact(required)
        .map_err(|_| LocalInspectionLimit)?;
    let mut cursor = 0;
    for finding in &matches {
        text.push_str(&value[cursor..finding.start]);
        text.push_str(REDACTED);
        cursor = finding.end;
    }
    text.push_str(&value[cursor..]);
    Ok(LocalInspectionResult { text, matches })
}

fn next_private_key(value: &str, cursor: usize) -> Option<LocalInspectionMatch> {
    const KEY_MARKER: &str = "PRIVATE KEY-----";

    let start = cursor + value[cursor..].find("-----BEGIN ")?;
    let body = start + value[start..].find(KEY_MARKER)? + KEY_MARKER.len();
    let end = value[body..]
        .find(KEY_MARKER)
        .map_or(value.len(), |offset| body + offset + KEY_MARKER.len());
    Some(LocalInspectionMatch::new(
        start,
        end,
        FindingKind::PrivateKey,
    ))
}

fn next_labeled_credential(value: &str, mut cursor: usize) -> Option<LocalInspectionMatch> {
    let bytes = value.as_bytes();
    while cursor < bytes.len() {
        let key_start = cursor;
        let Some(key_end) = unquoted_field_end(bytes, key_start) else {
            cursor += 1;
            continue;
        };
        cursor = key_end;
        let separator = skip_ascii_whitespace(bytes, key_end);
        if !matches!(bytes.get(separator), Some(b':' | b'=')) {
            continue;
        }
        let Some(kind) = redaction_sensitive_key_kind(&value[key_start..key_end]) else {
            continue;
        };
        let value_start = skip_ascii_whitespace(bytes, separator + 1);
        let (start, end) = delimited_value(bytes, value_start);
        cursor = end.max(key_end);
        if start < end {
            let kind = match kind {
                SensitiveKeyKind::PrivateKey => FindingKind::PrivateKey,
                SensitiveKeyKind::ApiKey => FindingKind::ApiKey,
                SensitiveKeyKind::AccessToken => FindingKind::AccessToken,
                SensitiveKeyKind::Password => FindingKind::Password,
            };
            return Some(LocalInspectionMatch::new(start, end, kind));
        }
    }
    None
}

fn delimited_value(bytes: &[u8], start: usize) -> (usize, usize) {
    if let Some(&quote @ (b'\'' | b'"')) = bytes.get(start) {
        let content = start + 1;
        let end = bytes[content..]
            .iter()
            .position(|&byte| byte == quote)
            .map_or(bytes.len(), |offset| content + offset);
        return (content, end);
    }
    (start, secret_token_end(bytes, start))
}

fn next_bearer_token(value: &str, cursor: usize) -> Option<LocalInspectionMatch> {
    const BEARER: &str = "bearer";

    let bytes = value.as_bytes();
    (cursor..bytes.len()).find_map(|index| {
        if !ascii_boundary_before(bytes, index) || !starts_with_ascii_case(bytes, index, BEARER) {
            return None;
        }
        let scheme_end = index + BEARER.len();
        let start = skip_ascii_whitespace(bytes, scheme_end);
        let end = secret_token_end(bytes, start);
        (start > scheme_end && end > start).then_some(LocalInspectionMatch::new(
            start,
            end,
            FindingKind::AccessToken,
        ))
    })
}

fn next_prefixed_api_key(value: &str, cursor: usize) -> Option<LocalInspectionMatch> {
    let bytes = value.as_bytes();
    (cursor..bytes.len()).find_map(|start| {
        let prefix = api_key_prefix(bytes, start)?;
        let end = secret_token_end(bytes, start);
        (end - start >= prefix.len() + 8).then_some(LocalInspectionMatch::new(
            start,
            end,
            FindingKind::ApiKey,
        ))
    })
}

fn next_email_address(value: &str, cursor: usize) -> Option<LocalInspectionMatch> {
    let range = next_email(value, cursor)?;
    Some(LocalInspectionMatch::new(
        range.start,
        range.end,
        FindingKind::EmailAddress,
    ))
}

fn next_financial_identifier(value: &str, mut cursor: usize) -> Option<LocalInspectionMatch> {
    let bytes = value.as_bytes();
    while cursor < bytes.len() {
        if !bytes[cursor].is_ascii_digit() {
            cursor += 1;
            continue;
        }
        let start = cursor;
        let mut digits = 0;
        while let Some(&byte) = bytes.get(cursor) {
            if byte.is_ascii_digit() {
                digits += 1;
            } else if !matches!(byte, b' ' | b'-') {
                break;
            }
            cursor += 1;
        }
        while cursor > start && matches!(bytes[cursor - 1], b' ' | b'-') {
            cursor -= 1;
        }
        if (13..=19).contains(&digits) {
            return Some(LocalInspectionMatch::new(
                start,
                cursor,
                FindingKind::FinancialAccount,
            ));
        }
    }
    None
}
