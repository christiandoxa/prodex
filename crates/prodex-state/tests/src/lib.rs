use super::*;
use prodex_provider_core::{ProviderId, RuntimeProviderBindingIdentity};

#[test]
fn app_state_schema_migrates_legacy_and_rejects_future_versions() {
    let legacy: AppState = serde_json::from_str(r#"{"active_profile":null}"#).unwrap();
    assert_eq!(
        serde_json::to_value(&legacy).unwrap()["schema_version"],
        APP_STATE_SCHEMA_VERSION
    );

    let future = format!(
        r#"{{"schema_version":{},"active_profile":null}}"#,
        APP_STATE_SCHEMA_VERSION + 1
    );
    assert!(serde_json::from_str::<AppState>(&future).is_err());
}

#[test]
fn response_profile_binding_reads_legacy_and_round_trips_secret_free_identity() {
    let legacy: ResponseProfileBinding =
        serde_json::from_str(r#"{"profile_name":"main","bound_at":7}"#).unwrap();
    assert!(legacy.binding_identity.is_none());

    let identity = RuntimeProviderBindingIdentity::from_raw_key(
        ProviderId::OpenAi,
        "sk-test-state",
        "https://api.example.com/v1",
        Some("main"),
    )
    .unwrap();
    let binding = ResponseProfileBinding {
        profile_name: "main".to_string(),
        bound_at: 8,
        binding_identity: Some(identity.clone()),
    };
    let encoded = serde_json::to_string(&binding).unwrap();
    assert!(!encoded.contains("sk-test-state"));
    assert_eq!(
        serde_json::from_str::<ResponseProfileBinding>(&encoded).unwrap(),
        binding
    );
}

fn profile(name: &str) -> (String, ProfileEntry) {
    (
        name.to_string(),
        ProfileEntry {
            codex_home: PathBuf::from(format!("/tmp/{name}")),
            managed: true,
            email: None,
            provider: ProfileProvider::Openai,
        },
    )
}

fn binding(profile_name: &str, bound_at: i64) -> ResponseProfileBinding {
    ResponseProfileBinding {
        binding_identity: None,
        profile_name: profile_name.to_string(),
        bound_at,
    }
}

#[test]
fn binding_pruning_preserves_conflicts_signed_times_and_lexical_ties() {
    let original = BTreeMap::from([
        (
            "conflict".to_string(),
            binding(HARD_BINDING_CONFLICT_PROFILE, i64::MIN),
        ),
        ("negative".to_string(), binding("alpha", -1)),
        ("tie-a".to_string(), binding("alpha", i64::MAX)),
        ("tie-b".to_string(), binding("alpha", i64::MAX)),
    ]);
    let mut bindings = original.clone();
    prune_profile_bindings(&mut bindings, usize::MAX);
    assert_eq!(bindings, original);
    prune_profile_bindings(&mut bindings, 2);
    assert_eq!(
        bindings,
        BTreeMap::from([
            (
                "conflict".to_string(),
                binding(HARD_BINDING_CONFLICT_PROFILE, i64::MIN)
            ),
            ("tie-b".to_string(), binding("alpha", i64::MAX)),
        ])
    );
    prune_profile_bindings(&mut bindings, 0);
    assert_eq!(bindings, BTreeMap::new());
}

#[test]
fn provider_capabilities_define_route_policy_and_quota_shape() {
    let openai = ProfileProvider::Openai.capabilities();
    assert_eq!(openai.runtime_route_policy, RuntimeRoutePolicy::NativeCodex);
    assert_eq!(openai.quota_shape, ProviderQuotaShape::OpenAiWindows);
    assert!(openai.uses_openai_client_format);
    assert!(openai.supports_runtime_rotation);
    assert!(ProfileProvider::Openai.supports_codex_runtime());

    let gemini = ProfileProvider::Gemini {
        email: "gemini@example.com".to_string(),
        project_id: None,
    }
    .capabilities();
    assert_eq!(
        gemini.runtime_route_policy,
        RuntimeRoutePolicy::ResponsesAdapter
    );
    assert_eq!(gemini.quota_shape, ProviderQuotaShape::GeminiBuckets);
    assert!(gemini.uses_openai_client_format);
    assert!(!gemini.supports_runtime_rotation);

    let copilot = ProfileProvider::Copilot {
        host: "github.com".to_string(),
        login: "octo".to_string(),
        api_url: "https://api.githubcopilot.com".to_string(),
        access_type_sku: None,
        copilot_plan: None,
    }
    .capabilities();
    assert_eq!(copilot.quota_shape, ProviderQuotaShape::CopilotMonthly);

    let kiro = ProfileProvider::Kiro {
        auth_key: "kiro:key".to_string(),
        auth_kind: None,
        profile_arn: None,
        profile_name: None,
        start_url: None,
        region: None,
    }
    .capabilities();
    assert_eq!(
        kiro.runtime_route_policy,
        RuntimeRoutePolicy::ResponsesAdapter
    );
    assert_eq!(kiro.quota_shape, ProviderQuotaShape::ExternalStatus);
    assert!(kiro.uses_openai_client_format);
    assert!(!kiro.supports_runtime_rotation);

    let agy = ProfileProvider::Agy { account: None }.capabilities();
    assert_eq!(agy.runtime_route_policy, RuntimeRoutePolicy::ExternalCli);
    assert!(!agy.uses_openai_client_format);
}

#[test]
fn merge_profile_bindings_preserves_conflicting_profile_owners() {
    let profiles = BTreeMap::from([profile("p1"), profile("p2")]);
    let existing = BTreeMap::from([
        ("same".to_string(), binding("p1", 10)),
        ("old_only".to_string(), binding("p1", 20)),
    ]);
    let incoming = BTreeMap::from([
        ("same".to_string(), binding("p2", 30)),
        ("stale".to_string(), binding("missing", 40)),
    ]);

    let merged = merge_profile_bindings(&existing, &incoming, &profiles);

    assert_eq!(
        merged
            .get("same")
            .map(|binding| binding.profile_name.as_str()),
        Some(HARD_BINDING_CONFLICT_PROFILE)
    );
    assert_eq!(merged.get("old_only"), Some(&binding("p1", 20)));
    assert!(!merged.contains_key("stale"));
}

#[test]
fn exact_external_bindings_survive_state_merge_without_a_local_profile_entry() {
    let identity = RuntimeProviderBindingIdentity::from_raw_key(
        ProviderId::Copilot,
        "copilot-test-key",
        "https://api.example.com/v1",
        Some("oauth-profile"),
    )
    .unwrap();
    let binding = ResponseProfileBinding {
        profile_name: "oauth-profile".to_string(),
        bound_at: 10,
        binding_identity: Some(identity),
    };
    let bindings = BTreeMap::from([("response".to_string(), binding.clone())]);
    let profiles = BTreeMap::new();

    let merged = merge_profile_bindings(&BTreeMap::new(), &bindings, &profiles);
    assert_eq!(merged.get("response"), Some(&binding));

    let newer_unverified = ResponseProfileBinding {
        binding_identity: None,
        bound_at: 15,
        ..binding.clone()
    };
    let merged = merge_profile_bindings(
        &bindings,
        &BTreeMap::from([("response".to_string(), newer_unverified)]),
        &profiles,
    );
    assert_eq!(
        merged["response"],
        ResponseProfileBinding {
            bound_at: 15,
            ..binding.clone()
        },
    );

    let compacted = compact_app_state_with_policy(
        AppState {
            response_profile_bindings: bindings,
            ..AppState::default()
        },
        20,
        AppStateCompactionPolicy::default(),
    );
    assert_eq!(
        compacted.response_profile_bindings.get("response"),
        Some(&binding)
    );
}

#[test]
fn timestamp_ties_merge_commutatively() {
    let profiles = BTreeMap::from([profile("p1"), profile("p2")]);
    let left_bindings = BTreeMap::from([("same".to_string(), binding("p1", 10))]);
    let right_bindings = BTreeMap::from([("same".to_string(), binding("p2", 10))]);
    assert_eq!(
        merge_profile_bindings(&left_bindings, &right_bindings, &profiles),
        merge_profile_bindings(&right_bindings, &left_bindings, &profiles)
    );
}

#[test]
fn compact_app_state_prunes_missing_profiles_and_expired_sessions() {
    let now = 120;
    let mut state = AppState {
        active_profile: Some("missing".to_string()),
        profiles: BTreeMap::from([profile("p1")]),
        last_run_selected_at: BTreeMap::from([
            ("p1".to_string(), now),
            ("missing".to_string(), now),
            (
                "old".to_string(),
                now - APP_STATE_LAST_RUN_RETENTION_SECONDS - 1,
            ),
        ]),
        response_profile_bindings: BTreeMap::from([
            ("live".to_string(), binding("p1", 1)),
            ("orphan".to_string(), binding("missing", 1)),
        ]),
        session_profile_bindings: BTreeMap::from([
            ("fresh".to_string(), binding("p1", now)),
            (
                "expired".to_string(),
                binding("p1", now - APP_STATE_SESSION_BINDING_RETENTION_SECONDS - 1),
            ),
        ]),
    };

    state = compact_app_state(state, now);

    assert_eq!(state.active_profile, None);
    assert_eq!(
        state.last_run_selected_at,
        BTreeMap::from([("p1".to_string(), now)])
    );
    assert_eq!(
        state.response_profile_bindings,
        BTreeMap::from([("live".to_string(), binding("p1", 1))])
    );
    assert_eq!(
        state.session_profile_bindings,
        BTreeMap::from([("fresh".to_string(), binding("p1", now))])
    );
}

#[test]
fn merge_runtime_state_snapshot_keeps_existing_profile_set_when_present() {
    let existing = AppState {
        active_profile: Some("p1".to_string()),
        profiles: BTreeMap::from([profile("p1")]),
        last_run_selected_at: BTreeMap::from([("p1".to_string(), 10)]),
        response_profile_bindings: BTreeMap::new(),
        session_profile_bindings: BTreeMap::new(),
    };
    let snapshot = AppState {
        active_profile: Some("p2".to_string()),
        profiles: BTreeMap::from([profile("p2")]),
        last_run_selected_at: BTreeMap::from([("p2".to_string(), 20)]),
        response_profile_bindings: BTreeMap::from([("r".to_string(), binding("p2", 20))]),
        session_profile_bindings: BTreeMap::new(),
    };

    let merged = merge_runtime_state_snapshot_with_policy(
        existing,
        &snapshot,
        20,
        AppStateCompactionPolicy::default(),
    );

    assert_eq!(merged.active_profile.as_deref(), Some("p1"));
    assert!(merged.profiles.contains_key("p1"));
    assert!(!merged.profiles.contains_key("p2"));
    assert_eq!(
        merged.last_run_selected_at,
        BTreeMap::from([("p1".to_string(), 10)])
    );
    assert!(merged.response_profile_bindings.is_empty());
}

#[test]
fn merge_app_state_for_save_preserves_concurrent_profile_additions() {
    let existing = AppState {
        active_profile: Some("first".to_string()),
        profiles: BTreeMap::from([profile("first")]),
        ..AppState::default()
    };
    let desired = AppState {
        active_profile: Some("second".to_string()),
        profiles: BTreeMap::from([profile("second")]),
        ..AppState::default()
    };

    let merged = merge_app_state_for_save_with_policy(
        existing,
        &desired,
        1,
        AppStateCompactionPolicy::default(),
    );

    assert_eq!(merged.active_profile.as_deref(), Some("second"));
    assert_eq!(merged.profiles.len(), 2);
    assert!(merged.profiles.contains_key("first"));
    assert!(merged.profiles.contains_key("second"));
}

#[test]
fn merge_app_state_for_save_does_not_restore_stale_active_profile() {
    let profiles = BTreeMap::from([profile("first"), profile("second")]);
    let existing = AppState {
        active_profile: Some("second".to_string()),
        profiles: profiles.clone(),
        last_run_selected_at: BTreeMap::from([
            ("first".to_string(), 10),
            ("second".to_string(), 20),
        ]),
        ..AppState::default()
    };
    let stale = AppState {
        active_profile: Some("first".to_string()),
        profiles,
        last_run_selected_at: BTreeMap::from([("first".to_string(), 10)]),
        ..AppState::default()
    };

    let merged = merge_app_state_for_save_with_policy(
        existing,
        &stale,
        20,
        AppStateCompactionPolicy::default(),
    );

    assert_eq!(merged.active_profile.as_deref(), Some("second"));
}

#[test]
fn explicit_profile_activation_survives_merge_against_older_active_profile() {
    let profiles = BTreeMap::from([profile("first"), profile("second")]);
    let existing = AppState {
        active_profile: Some("second".to_string()),
        profiles: profiles.clone(),
        last_run_selected_at: BTreeMap::from([("second".to_string(), 20)]),
        ..AppState::default()
    };
    let mut desired = AppState {
        profiles,
        ..AppState::default()
    };

    activate_profile(&mut desired, "first");

    let merged = merge_app_state_for_save_with_policy(
        existing,
        &desired,
        20,
        AppStateCompactionPolicy::default(),
    );

    assert_eq!(merged.active_profile.as_deref(), Some("first"));
    assert!(merged.last_run_selected_at["first"] > 20);
}

#[test]
fn profile_provider_identity_matches_preserve_case_and_presence_rules() {
    let copilot = ProfileProvider::Copilot {
        host: " GitHub.COM ".to_string(),
        login: "octo".to_string(),
        api_url: "https://api.github.com".to_string(),
        access_type_sku: None,
        copilot_plan: None,
    };
    assert!(copilot.copilot_matches("GitHub.COM", " octo "));
    assert!(!copilot.copilot_matches("github.com", "octo"));

    let gemini = ProfileProvider::Gemini {
        email: "\u{2003}ÜSER-ID\u{3000}".to_string(),
        project_id: None,
    };
    assert!(gemini.gemini_matches("Üser-id"));
    assert!(!gemini.gemini_matches("üser-id"));

    let anthropic = ProfileProvider::Anthropic {
        account: Some(" Acct ".to_string()),
        auth_method: Some(" OAuth ".to_string()),
    };
    assert!(anthropic.anthropic_matches(Some("acct"), Some("oauth")));
    assert!(anthropic.anthropic_matches(Some("ACCT"), None));
    assert!(!anthropic.anthropic_matches(None, Some("oauth")));
    let empty_account = ProfileProvider::Anthropic {
        account: Some(String::new()),
        auth_method: None,
    };
    assert!(!empty_account.anthropic_matches(None, None));
    assert!(empty_account.anthropic_matches(Some(" "), Some("oauth")));

    let kiro = ProfileProvider::Kiro {
        auth_key: "key ".to_string(),
        auth_kind: None,
        profile_arn: Some(" ARN:Example ".to_string()),
        profile_name: Some("  ".to_string()),
        start_url: None,
        region: None,
    };
    assert!(kiro.kiro_matches("key", Some("arn:example"), None));
    assert!(kiro.kiro_matches("key", Some("arn:example"), Some("\u{2003}")));
    assert!(!kiro.kiro_matches("KEY", Some("arn:example"), None));
    assert!(!kiro.kiro_matches("key", None, None));
}
