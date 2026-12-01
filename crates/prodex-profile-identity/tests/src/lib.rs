use super::*;

#[test]
fn stored_auth_debug_redacts_bearer_material() {
    let sentinel = "profile-identity-debug-secret-sentinel";
    let stored = StoredAuth {
        tokens: Some(StoredTokens {
            access_token: Some(format!("access-{sentinel}")),
            account_id: Some(format!("account-{sentinel}")),
            id_token: Some(format!("id-{sentinel}")),
        }),
    };

    let rendered = format!("{stored:?}");
    assert!(rendered.contains("<redacted>"), "{rendered}");
    assert!(!rendered.contains(sentinel), "{rendered}");
}

#[test]
fn stored_auth_zeroizes_owned_material() {
    fn assert_zeroize_on_drop<T: ZeroizeOnDrop>() {}
    assert_zeroize_on_drop::<StoredAuth>();
    assert_zeroize_on_drop::<StoredTokens>();

    let mut stored = StoredAuth {
        tokens: Some(StoredTokens {
            access_token: Some("access-secret".to_string()),
            account_id: Some("account-secret".to_string()),
            id_token: Some("id-secret".to_string()),
        }),
    };
    stored.zeroize();

    assert!(stored.tokens.is_none());
}

#[test]
fn parses_identity_from_auth_json_with_id_token_account_priority() {
    let identity = parse_identity_from_auth_json(&format!(
        r#"{{
                "tokens": {{
                    "id_token": "{}",
                    "access_token": "{}",
                    "account_id": "stored-account"
                }}
            }}"#,
        chatgpt_id_token("user@example.com", Some("id-token-account")),
        chatgpt_access_token_with_auth_object("access-token-account"),
    ))
    .unwrap();

    assert_eq!(identity.email.as_deref(), Some("user@example.com"));
    assert_eq!(identity.account_id.as_deref(), Some("id-token-account"));
}

#[test]
fn parses_access_token_account_before_stored_account() {
    let identity = parse_identity_from_auth_json(&format!(
        r#"{{
                "tokens": {{
                    "id_token": "{}",
                    "access_token": "{}",
                    "account_id": "stored-account"
                }}
            }}"#,
        chatgpt_id_token("user@example.com", None),
        chatgpt_access_token_with_auth_object("access-token-account"),
    ))
    .unwrap();

    assert_eq!(identity.account_id.as_deref(), Some("access-token-account"));
}

#[test]
fn parses_v2_personal_access_token_identity_from_stored_account() {
    let identity = parse_identity_from_auth_json(&format!(
        r#"{{
                "auth_mode": "personalAccessToken",
                "tokens": {{
                    "id_token": "{}",
                    "access_token": "at-v2-opaque-token",
                    "account_id": "stored-account"
                }}
            }}"#,
        chatgpt_id_token("user@example.com", None),
    ))
    .unwrap();

    assert_eq!(identity.email.as_deref(), Some("user@example.com"));
    assert_eq!(identity.account_id.as_deref(), Some("stored-account"));
}

#[test]
fn parses_access_token_flat_account_claims() {
    let flat_claim = jwt_with_payload(serde_json::json!({
        "https://api.openai.com/auth.chatgpt_account_id": "flat-account",
    }));
    let legacy_claim = jwt_with_payload(serde_json::json!({
        "chatgpt_account_id": "legacy-account",
    }));

    assert_eq!(
        parse_account_id_from_access_token(&flat_claim)
            .unwrap()
            .as_deref(),
        Some("flat-account")
    );
    assert_eq!(
        parse_account_id_from_access_token(&legacy_claim)
            .unwrap()
            .as_deref(),
        Some("legacy-account")
    );
}

#[test]
fn parses_email_from_profile_or_top_level_claim() {
    let top_level = jwt_with_payload(serde_json::json!({
        "email": " top@example.com ",
    }));
    let profile = jwt_with_payload(serde_json::json!({
        "https://api.openai.com/profile": {
            "email": " profile@example.com ",
        },
    }));
    let empty_top_level = jwt_with_payload(serde_json::json!({
        "email": "\u{2003}",
        "https://api.openai.com/profile": {"email": "profile@example.com"},
    }));

    assert_eq!(
        parse_email_from_id_token(&top_level).unwrap().as_deref(),
        Some("top@example.com")
    );
    assert_eq!(
        parse_email_from_id_token(&profile).unwrap().as_deref(),
        Some("profile@example.com")
    );
    assert_eq!(parse_email_from_id_token(&empty_top_level).unwrap(), None);
}

#[test]
fn rejects_invalid_jwt_shape() {
    let err = parse_email_from_id_token("not-a-jwt").unwrap_err();

    assert!(format!("{err:#}").contains("invalid JWT format"));

    let token = jwt_with_payload(serde_json::json!({"email": "user@example.com"}));
    assert!(parse_email_from_id_token(&format!("{token}.extra")).is_err());
}

#[test]
fn rejects_noncanonical_jwt_payload_encoding() {
    let payload =
        base64::engine::general_purpose::URL_SAFE.encode(br#"{"email":"user@example.com"}"#);
    let error = parse_email_from_id_token(&format!("header.{payload}.signature")).unwrap_err();

    assert!(format!("{error:#}").contains("failed to decode JWT payload"));
}

#[test]
fn bedrock_api_key_auth_json_has_no_openai_identity() {
    let identity = parse_identity_from_auth_json(
        r#"{"auth_mode":"bedrock_api_key","bedrock_api_key":{"api_key":"bedrock-test","region":"us-east-1"}}"#,
    )
    .unwrap();

    assert_eq!(identity, ProfileIdentity::default());
}

#[test]
fn normalizes_email_and_account_id() {
    assert_eq!(normalize_email(" User@Example.COM "), "user@example.com");
    assert_eq!(
        normalize_optional_email("  user@example.com  ").as_deref(),
        Some("user@example.com")
    );
    assert_eq!(normalize_optional_email("   "), None);
    assert_eq!(normalize_account_id(" acct-one "), "acct-one");
    assert_eq!(
        normalize_optional_account_id(" acct-two ").as_deref(),
        Some("acct-two")
    );
    assert_eq!(normalize_optional_account_id("   "), None);
}

#[test]
fn profile_identity_presence_distinguishes_absent_and_populated_fields() {
    let blank = ProfileIdentity {
        email: Some("\u{2003}\u{3000}".to_string()),
        account_id: Some("\u{00a0}\u{202f}".to_string()),
    };
    assert!(!blank.has_email());
    assert!(!blank.has_account_id());

    let populated = ProfileIdentity {
        email: Some("\u{2003}user@example.com\u{3000}".to_string()),
        account_id: Some("\u{00a0}acct-one\u{202f}".to_string()),
    };
    assert!(populated.has_email());
    assert!(populated.has_account_id());

    let absent = ProfileIdentity::default();
    assert!(!absent.has_email());
    assert!(!absent.has_account_id());
}

#[test]
fn profile_identity_presence_matches_unicode_whitespace_contract() {
    let whitespace = [
        '\u{0009}', '\u{000A}', '\u{000B}', '\u{000C}', '\u{000D}', '\u{0020}', '\u{0085}',
        '\u{00A0}', '\u{1680}', '\u{2000}', '\u{2001}', '\u{2002}', '\u{2003}', '\u{2004}',
        '\u{2005}', '\u{2006}', '\u{2007}', '\u{2008}', '\u{2009}', '\u{200A}', '\u{2028}',
        '\u{2029}', '\u{202F}', '\u{205F}', '\u{3000}',
    ];
    for space in whitespace {
        let blank = ProfileIdentity {
            email: Some(space.to_string()),
            account_id: Some(format!("{space}{space}")),
        };
        assert!(!blank.has_email(), "U+{:04X} must trim", space as u32);
        assert!(!blank.has_account_id(), "U+{:04X} must trim", space as u32);

        let populated = ProfileIdentity {
            email: Some(format!("{space}e{space}")),
            account_id: Some(format!("{space}a{space}")),
        };
        assert!(
            populated.has_email(),
            "U+{:04X} must preserve inner value",
            space as u32
        );
        assert!(
            populated.has_account_id(),
            "U+{:04X} must preserve inner value",
            space as u32
        );
    }
    // These characters are NOT Rust trim whitespace and must remain present.
    for value in ["\u{200B}", "\u{FEFF}", "\u{0000}"] {
        assert!(!value.trim().is_empty());
        assert!(
            ProfileIdentity {
                email: Some(value.into()),
                account_id: None
            }
            .has_email()
        );
    }
}

#[test]
fn canonical_identity_key_combines_normalized_account_and_email() {
    assert_eq!(
        canonical_profile_identity_key(Some(" acct "), Some("User@Example.COM")),
        Some("account:acct|email:user@example.com".to_string())
    );
    assert_eq!(
        canonical_profile_identity_key(Some(" acct "), None),
        Some("account:acct".to_string())
    );
    assert_eq!(
        canonical_profile_identity_key(None, Some(" User@Example.COM ")),
        Some("email:user@example.com".to_string())
    );
    assert_ne!(
        canonical_profile_identity_key(Some("acct"), Some("first@example.com")),
        canonical_profile_identity_key(Some("acct"), Some("second@example.com"))
    );
    assert_eq!(canonical_profile_identity_key(Some(" "), Some(" ")), None);
}

#[test]
fn identity_match_requires_email_when_account_id_matches() {
    let discovered = vec![
        (
            "legacy".to_string(),
            ProfileIdentity {
                email: Some("User@Example.com".to_string()),
                account_id: None,
            },
        ),
        (
            "workspace".to_string(),
            ProfileIdentity {
                email: Some("other@example.com".to_string()),
                account_id: Some(" acct-one ".to_string()),
            },
        ),
    ];

    assert_eq!(
        find_matching_profile_identity(
            &discovered,
            &ProfileIdentity {
                email: Some("other@example.com".to_string()),
                account_id: Some("acct-one".to_string()),
            },
        )
        .as_deref(),
        Some("workspace")
    );
    assert_eq!(
        find_matching_profile_identity(
            &discovered,
            &ProfileIdentity {
                email: Some("different@example.com".to_string()),
                account_id: Some("acct-one".to_string()),
            },
        ),
        None
    );
    assert_eq!(
        find_matching_profile_identity(
            &discovered,
            &ProfileIdentity {
                email: Some("user@example.com".to_string()),
                account_id: Some("missing-account".to_string()),
            },
        )
        .as_deref(),
        Some("legacy")
    );
}

#[test]
fn identity_match_rejects_ambiguous_legacy_email() {
    let discovered = vec![
        (
            "first".to_string(),
            ProfileIdentity {
                email: Some("user@example.com".to_string()),
                account_id: None,
            },
        ),
        (
            "second".to_string(),
            ProfileIdentity {
                email: Some("USER@example.com".to_string()),
                account_id: None,
            },
        ),
    ];

    assert_eq!(
        find_matching_profile_identity(
            &discovered,
            &ProfileIdentity {
                email: Some("user@example.com".to_string()),
                account_id: None,
            },
        ),
        None
    );
}

#[test]
fn unique_profile_name_helpers_pick_first_available_candidate() {
    assert_eq!(
        unique_profile_name_for_email("User+Work@example.com", |candidate| {
            candidate == "user-work_example.com-3"
        }),
        "user-work_example.com-3"
    );
    assert_eq!(copilot_profile_name_base("User.Name"), "copilot-user.name");
    assert_eq!(
        unique_copilot_profile_name("User Name", |candidate| candidate == "copilot-user-name-2"),
        "copilot-user-name-2"
    );
    assert_eq!(
        unique_profile_name_from_base(" \u{2003} ", "copilot", |candidate| {
            candidate == "copilot-2"
        }),
        "copilot-2"
    );
    assert_eq!(
        unique_profile_name_from_base("  base  ", "fallback", |candidate| {
            candidate == "  base  -2"
        }),
        "  base  -2"
    );
}

#[test]
fn detects_email_derived_profile_name_for_other_email() {
    assert!(!profile_name_looks_email_derived_for_other_email(
        "main_example.com",
        "main@example.com"
    ));
    assert!(!profile_name_looks_email_derived_for_other_email(
        "main_example.com-2",
        "main@example.com"
    ));
    assert!(!profile_name_looks_email_derived_for_other_email(
        "primary",
        "main@example.com"
    ));
    assert!(profile_name_looks_email_derived_for_other_email(
        "customer_example.com",
        "team@example.com"
    ));
}

#[test]
fn profile_name_validation_matches_cli_rules() {
    validate_profile_name("main.profile_1").expect("valid profile name");

    assert_eq!(
        validate_profile_name("").unwrap_err().to_string(),
        "profile name cannot be empty"
    );
    assert_eq!(
        validate_profile_name("bad/name").unwrap_err().to_string(),
        "profile name cannot contain path separators"
    );
    assert_eq!(
        validate_profile_name("bad\\name").unwrap_err().to_string(),
        "profile name cannot contain path separators"
    );
    assert_eq!(
        validate_profile_name("..").unwrap_err().to_string(),
        "profile name cannot be '.' or '..'"
    );
    assert_eq!(
        validate_profile_name("bad name").unwrap_err().to_string(),
        "profile name may only contain letters, numbers, '.', '_' or '-'"
    );
}

#[test]
fn add_profile_option_validation_rejects_conflicting_sources() {
    assert_eq!(
        validate_add_profile_options(true, false, true)
            .unwrap_err()
            .to_string(),
        "--codex-home cannot be combined with --copy-from or --copy-current"
    );
    assert_eq!(
        validate_add_profile_options(false, true, true)
            .unwrap_err()
            .to_string(),
        "use either --copy-from or --copy-current"
    );
    validate_add_profile_options(false, true, false).expect("copy-from alone should pass");
}

#[test]
fn add_profile_source_kind_and_activation_are_planned() {
    assert_eq!(
        resolve_add_profile_source_kind(true, false, false).unwrap(),
        AddProfileSourceKind::ExternalHome
    );
    assert_eq!(
        resolve_add_profile_source_kind(false, true, false).unwrap(),
        AddProfileSourceKind::CopyFrom
    );
    assert_eq!(
        resolve_add_profile_source_kind(false, false, true).unwrap(),
        AddProfileSourceKind::CopyCurrent
    );
    assert_eq!(
        resolve_add_profile_source_kind(false, false, false).unwrap(),
        AddProfileSourceKind::EmptyManaged
    );
    assert!(AddProfileSourceKind::EmptyManaged.managed());
    assert!(!AddProfileSourceKind::ExternalHome.managed());
    assert!(should_activate_profile(false, false));
    assert!(should_activate_profile(true, true));
    assert!(!should_activate_profile(true, false));
}

#[test]
fn remove_profile_target_planning_validates_bulk_delete() {
    let profiles = [
        ("external-first", false),
        ("main", true),
        ("external", false),
    ];

    assert_eq!(
        resolve_remove_profile_targets(profiles, false, Some("main"), false).unwrap(),
        vec!["main".to_string()]
    );
    assert_eq!(
        resolve_remove_profile_targets(profiles, false, Some("missing"), false)
            .unwrap_err()
            .to_string(),
        "profile 'missing' does not exist"
    );
    assert_eq!(
        resolve_remove_profile_targets(profiles, true, None, false).unwrap(),
        ["external-first", "main", "external"]
    );
    assert_eq!(
        resolve_remove_profile_targets(profiles, true, None, true)
            .unwrap_err()
            .to_string(),
        "--delete-home with --all refuses to delete external profiles: external-first, external"
    );
}

#[test]
fn profile_home_delete_and_removed_state_are_planned() {
    assert!(!should_delete_profile_home(true, false, "/tmp/managed").unwrap());
    assert!(!should_delete_profile_home(false, false, "/tmp/external").unwrap());
    assert_eq!(
        should_delete_profile_home(false, true, "/tmp/external")
            .unwrap_err()
            .to_string(),
        "refusing to delete external path /tmp/external"
    );

    let plan = plan_removed_profile_state(["backup"], Some("main"), ["main"]);
    assert_eq!(plan.active_profile.as_deref(), Some("backup"));
    assert!(plan.removed_names.contains("main"));

    let plan = plan_removed_profile_state(["main", "backup"], Some("backup"), ["main"]);
    assert_eq!(plan.active_profile.as_deref(), Some("backup"));
}

#[test]
fn profile_identity_preserves_unicode_trim_and_ascii_case_rules() {
    assert_eq!(
        normalize_email("\u{2003}ÜSER@Example.COM\u{3000}"),
        "Üser@example.com"
    );
    assert_eq!(profile_name_from_email("雪@EXAMPLE.com"), "example.com");
    assert_eq!(
        normalize_account_id("\u{00a0} acct-unicode \u{202f}"),
        "acct-unicode"
    );
    assert_eq!(
        canonical_profile_identity_key(
            Some("\u{00a0} ÄcCt-Test \u{202f}"),
            Some("\u{2003}ÜSER@Example.COM\u{3000}")
        )
        .as_deref(),
        Some("account:ÄcCt-Test|email:Üser@example.com")
    );

    let discovered = vec![(
        "unicode".to_string(),
        ProfileIdentity {
            email: Some("ÜSER@Example.COM".to_string()),
            account_id: Some(" acct-unicode ".to_string()),
        },
    )];
    assert_eq!(
        find_matching_profile_identity(
            &discovered,
            &ProfileIdentity {
                email: Some("Üser@example.com".to_string()),
                account_id: Some("\u{2003}acct-unicode\u{3000}".to_string()),
            },
        )
        .as_deref(),
        Some("unicode")
    );
}

fn chatgpt_id_token(email: &str, account_id: Option<&str>) -> String {
    let mut auth = serde_json::Map::new();
    if let Some(account_id) = account_id {
        auth.insert(
            "chatgpt_account_id".to_string(),
            serde_json::Value::String(account_id.to_string()),
        );
    }
    jwt_with_payload(serde_json::json!({
        "https://api.openai.com/profile": {
            "email": email
        },
        "https://api.openai.com/auth": auth,
    }))
}

fn chatgpt_access_token_with_auth_object(account_id: &str) -> String {
    jwt_with_payload(serde_json::json!({
        "https://api.openai.com/auth": {
            "chatgpt_account_id": account_id,
        },
    }))
}

fn jwt_with_payload(payload: serde_json::Value) -> String {
    let header =
        base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(br#"{"alg":"none","typ":"JWT"}"#);
    let payload = base64::engine::general_purpose::URL_SAFE_NO_PAD.encode(payload.to_string());
    format!("{header}.{payload}.sig")
}
