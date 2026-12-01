use super::*;
use base64::Engine as _;

#[test]
fn usage_auth_sync_source_labels_describe_the_operation() {
    assert_eq!(
        usage_auth_sync_source_label(UsageAuthSyncSource::Reloaded),
        "reloaded"
    );
    assert_eq!(
        usage_auth_sync_source_label(UsageAuthSyncSource::Refreshed),
        "refreshed"
    );
}

#[test]
fn auth_summary_detects_chatgpt_token() {
    let summary = auth_summary_from_auth_text(r#"{"tokens":{"access_token":" token "}}"#);
    assert_eq!(summary.label, "chatgpt");
    assert!(summary.quota_compatible);
}

#[test]
fn auth_summary_detects_api_key() {
    let summary =
        auth_summary_from_auth_text(r#"{"auth_mode":"api_key","OPENAI_API_KEY":"sk-test"}"#);
    assert_eq!(summary.label, "api-key");
    assert!(!summary.quota_compatible);
}

#[test]
fn auth_summary_detects_bedrock_api_key() {
    let summary = auth_summary_from_auth_text(
        r#"{"auth_mode":"bedrock_api_key","bedrock_api_key":{"api_key":"bedrock-test","region":"us-east-1"}}"#,
    );
    assert_eq!(summary.label, "bedrock-api-key");
    assert!(!summary.quota_compatible);
}

#[test]
fn quota_auth_keeps_display_precedence_and_provider_key_rejection() {
    let stored: StoredAuth = serde_json::from_str(
        r#"{
            "auth_mode":"  Chat_GPT  ",
            "OPENAI_API_KEY":"synthetic-openai-key",
            "bedrock_api_key":{"api_key":"synthetic-bedrock-key"}
        }"#,
    )
    .unwrap();
    let summary = auth_summary_from_stored_auth(&stored);
    assert_eq!(summary.label, "chatgpt");
    assert!(summary.quota_compatible);
    assert!(
        usage_auth_from_stored_auth(&stored)
            .unwrap_err()
            .to_string()
            .contains("Amazon Bedrock API key auth")
    );
}

#[test]
fn quota_auth_refresh_prefers_expiry_and_uses_wide_elapsed_arithmetic() {
    let mut auth = UsageAuth {
        access_token: "synthetic-token".to_owned(),
        account_id: None,
        refresh_token: None,
        expires_at: Some(i64::MAX),
        last_refresh: Some(i64::MIN),
    };
    assert!(usage_auth_needs_proactive_refresh_with_policy(
        &auth,
        i64::MAX,
        1,
        8
    ));
    assert!(!usage_auth_needs_proactive_refresh_with_policy(
        &auth,
        i64::MAX - 1,
        0,
        8
    ));
    auth.expires_at = None;
    assert!(usage_auth_needs_proactive_refresh_with_policy(
        &auth,
        i64::MAX,
        0,
        8
    ));
    assert!(!usage_auth_needs_proactive_refresh_with_policy(
        &auth,
        i64::MAX,
        0,
        i64::MAX
    ));
}

#[test]
fn usage_auth_rejects_bedrock_api_key_with_provider_hint() {
    let stored: StoredAuth = serde_json::from_str(
        r#"{"auth_mode":"bedrock_api_key","bedrock_api_key":{"api_key":"<redacted>","region":"us-east-1"}}"#,
    )
    .unwrap();
    let err = usage_auth_from_stored_auth(&stored).unwrap_err();
    assert!(err.to_string().contains("Amazon Bedrock API key auth"));
}

#[test]
fn usage_auth_prefers_jwt_account_id() {
    let jwt =
        test_jwt(r#"{"https://api.openai.com/auth":{"chatgpt_account_id":"acct_jwt"},"exp":200}"#);
    let stored: StoredAuth = serde_json::from_str(&format!(
        r#"{{
                "tokens": {{
                    "access_token": "{jwt}",
                    "account_id": "acct_stored",
                    "refresh_token": "refresh"
                }},
                "last_refresh": "1970-01-01T00:00:05Z"
            }}"#
    ))
    .unwrap();
    let auth = usage_auth_from_stored_auth(&stored).unwrap();

    assert_eq!(auth.account_id.as_deref(), Some("acct_jwt"));
    assert_eq!(auth.expires_at, Some(200));
    assert_eq!(auth.last_refresh, Some(5));
}

#[test]
fn usage_auth_accepts_v2_personal_access_token_with_stored_account_id() {
    let stored: StoredAuth = serde_json::from_str(
        r#"{
                "auth_mode": "personalAccessToken",
                "tokens": {
                    "access_token": "at-v2-opaque-token",
                    "account_id": "acct_stored",
                    "refresh_token": "refresh"
                }
            }"#,
    )
    .unwrap();
    let auth = usage_auth_from_stored_auth(&stored).unwrap();

    assert_eq!(auth.access_token, "at-v2-opaque-token");
    assert_eq!(auth.account_id.as_deref(), Some("acct_stored"));
    assert_eq!(auth.expires_at, None);
}

#[test]
fn refresh_mutates_tokens_and_timestamp() {
    let jwt = test_jwt(r#"{"https://api.openai.com/auth.chatgpt_account_id":"acct_refreshed"}"#);
    let mut value = serde_json::json!({"tokens":{"refresh_token":"old"}});

    apply_chatgpt_refresh(
        &mut value,
        ChatgptRefreshResponse {
            id_token: Some("id".to_string()),
            access_token: Some(jwt),
            refresh_token: Some("new".to_string()),
        },
        "2026-04-30T00:00:00Z".to_string(),
    )
    .unwrap();

    assert_eq!(value["tokens"]["id_token"], "id");
    assert_eq!(value["tokens"]["account_id"], "acct_refreshed");
    assert_eq!(value["tokens"]["refresh_token"], "new");
    assert_eq!(value["last_refresh"], "2026-04-30T00:00:00Z");
}

fn test_jwt(payload_json: &str) -> String {
    let header = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(br#"{"alg":"none"}"#);
    let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(payload_json.as_bytes());
    format!("{header}.{payload}.sig")
}
