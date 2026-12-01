use crate::{LocalInspectionLimit, LocalInspectionMatch, inspect_local};
use prodex_domain::FindingKind;

#[test]
fn local_inspection_masks_supported_values_and_returns_byte_ranges() {
    let value = "héllo user@example.test | Bearer token-123 | sk-proj-1234567890 | card 4111-1111-1111-1111";
    let redaction = inspect_local(value, None, 8).unwrap();

    assert_eq!(
        redaction.text,
        "héllo <redacted> | Bearer <redacted> | <redacted> | card <redacted>"
    );
    let range = |needle: &str| {
        let start = value.find(needle).unwrap();
        (start, start + needle.len())
    };
    let (email_start, email_end) = range("user@example.test");
    let (token_start, token_end) = range("token-123");
    let (api_key_start, api_key_end) = range("sk-proj-1234567890");
    let (account_start, account_end) = range("4111-1111-1111-1111");
    assert_eq!(
        redaction.matches,
        vec![
            LocalInspectionMatch {
                start: email_start,
                end: email_end,
                kind: FindingKind::EmailAddress
            },
            LocalInspectionMatch {
                start: token_start,
                end: token_end,
                kind: FindingKind::AccessToken
            },
            LocalInspectionMatch {
                start: api_key_start,
                end: api_key_end,
                kind: FindingKind::ApiKey
            },
            LocalInspectionMatch {
                start: account_start,
                end: account_end,
                kind: FindingKind::FinancialAccount
            },
        ]
    );
}

#[test]
fn local_inspection_resolves_overlaps_and_sensitive_field_override() {
    let labeled = inspect_local("prefix::sk-aaaaaaaa", None, 8).unwrap();
    assert_eq!(labeled.text, "prefix::<redacted>");
    assert_eq!(
        labeled.matches,
        vec![LocalInspectionMatch {
            start: 8,
            end: 19,
            kind: FindingKind::ApiKey,
        }]
    );

    let tied = inspect_local("access_token=sk-ant-fixture-value", None, 1).unwrap();
    assert_eq!(tied.text, "access_token=<redacted>");
    assert_eq!(tied.matches[0].kind, FindingKind::AccessToken);

    let sensitive = inspect_local("tenant value", Some(FindingKind::TenantSensitive), 8).unwrap();
    assert_eq!(sensitive.text, "<redacted>");
    assert_eq!(
        sensitive.matches,
        vec![LocalInspectionMatch {
            start: 0,
            end: 12,
            kind: FindingKind::TenantSensitive,
        }]
    );
    let empty = inspect_local("", Some(FindingKind::TenantSensitive), 8).unwrap();
    assert_eq!(empty.text, "");
    assert!(empty.matches.is_empty());
}

#[test]
fn local_inspection_rejects_more_matches_than_the_caller_capacity() {
    for (value, kind, cap) in [
        ("a@example.test b@example.test", None, 1),
        ("a@example.test", None, 0),
        ("tenant value", Some(FindingKind::TenantSensitive), 0),
    ] {
        assert!(matches!(
            inspect_local(value, kind, cap),
            Err(LocalInspectionLimit)
        ));
    }

    let unmatched = inspect_local("ordinary text", None, 0).unwrap();
    assert_eq!(unmatched.text, "ordinary text");
    assert!(unmatched.matches.is_empty());
}
