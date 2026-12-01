use super::*;

#[test]
fn super_anthropic_resolution_selects_oauth_profile_and_token() {
    let root = temp_dir("anthropic-oauth-profile-selection");
    let _env = TestEnvVarGuard::set("PRODEX_HOME", root.to_str().unwrap());
    let openai_home = root.join("openai-home");
    let anthropic_home = root.join("anthropic-home");
    create_codex_home_if_missing(&openai_home).unwrap();
    create_codex_home_if_missing(&anthropic_home).unwrap();
    write_runtime_launch_auth(
        anthropic_home.join(CLAUDE_CREDENTIALS_FILE),
        r#"{
          "claudeAiOauth": {
            "accessToken": "super-anthropic-access-token",
            "expiresAt": 1900000000000,
            "subscriptionType": "pro"
          }
        }"#,
    )
    .unwrap();
    write_state(
        &root,
        AppState {
            active_profile: Some("openai-main".to_string()),
            profiles: BTreeMap::from([
                (
                    "openai-main".to_string(),
                    ProfileEntry {
                        codex_home: openai_home,
                        managed: false,
                        email: None,
                        provider: ProfileProvider::Openai,
                    },
                ),
                (
                    "claude-main".to_string(),
                    ProfileEntry {
                        codex_home: anthropic_home.clone(),
                        managed: false,
                        email: Some("claude@example.com".to_string()),
                        provider: ProfileProvider::Anthropic {
                            account: Some("claude@example.com".to_string()),
                            auth_method: Some("claude-ai-oauth:pro".to_string()),
                        },
                    },
                ),
            ]),
            ..AppState::default()
        },
    );

    let request = RuntimeLaunchRequest {
        profile: None,
        allow_auto_rotate: false,
        auto_redeem: false,
        skip_quota_check: true,
        base_url: None,
        upstream_no_proxy: false,
        include_code_review: false,
        requested_model: None,
        smart_context_enabled: false,
        presidio_redaction_enabled: false,
        model_context_window_tokens: None,
        gemini_thinking_budget_tokens: None,
        force_runtime_proxy: false,
        model_provider_override: None,
        profile_v2_name: None,
        external_provider: Some("anthropic"),
        external_provider_api_key: None,
    };
    let paths = AppPaths::discover().unwrap();
    let state = AppState::load(&paths).unwrap();
    let selection = RuntimeLaunchSelection::resolve(
        &paths,
        &state,
        request.profile,
        request.model_provider_override,
        request.profile_v2_name,
        request.external_provider,
        request.external_provider_api_key,
    )
    .unwrap();
    assert_eq!(selection.selected_profile_name, "claude-main");
    let profiles = runtime_anthropic_oauth_profiles_for_provider(&state, &selection, &request)
        .expect("Super Anthropic should resolve imported OAuth credentials");
    assert_eq!(profiles.len(), 1);
    assert_eq!(profiles[0].profile_name, "claude-main");
    assert_eq!(profiles[0].access_token, "super-anthropic-access-token");
}

#[test]
fn runtime_launch_selection_prefers_openai_with_no_active_or_active_copilot() {
    let root = temp_dir("resolve-no-active-profile");
    let copilot_home = root.join("copilot");
    let openai_home = root.join("openai-main");
    fs::create_dir_all(&copilot_home).unwrap();
    fs::create_dir_all(&openai_home).unwrap();

    let mut state = AppState {
        active_profile: None,
        profiles: BTreeMap::from([
            (
                "copilot".to_string(),
                ProfileEntry {
                    codex_home: copilot_home,
                    managed: true,
                    email: None,
                    provider: ProfileProvider::Copilot {
                        host: "https://github.com".to_string(),
                        login: "copilot-user".to_string(),
                        api_url: "https://api.business.githubcopilot.com".to_string(),
                        access_type_sku: None,
                        copilot_plan: None,
                    },
                },
            ),
            (
                "openai-main".to_string(),
                ProfileEntry {
                    codex_home: openai_home,
                    managed: true,
                    email: None,
                    provider: ProfileProvider::Openai,
                },
            ),
        ]),
        ..AppState::default()
    };

    for active_profile in [None, Some("copilot".to_string())] {
        state.active_profile = active_profile;
        let selected =
            resolve_runtime_launch_profile_name(&state, None).expect("resolve runtime launch name");
        assert_eq!(selected, "openai-main");
    }
}

#[test]
fn runtime_launch_selection_resolve_chooses_profile_when_active_was_deleted() {
    let root = temp_dir("resolve-deleted-active-profile");
    let openai_home = root.join("openai-main");
    fs::create_dir_all(&openai_home).unwrap();

    let state = AppState {
        active_profile: Some("deleted".to_string()),
        profiles: BTreeMap::from([(
            "openai-main".to_string(),
            ProfileEntry {
                codex_home: openai_home,
                managed: true,
                email: None,
                provider: ProfileProvider::Openai,
            },
        )]),
        ..AppState::default()
    };

    let selected =
        resolve_runtime_launch_profile_name(&state, None).expect("resolve runtime launch name");
    assert_eq!(selected, "openai-main");
}

#[test]
fn runtime_launch_selection_skips_active_profile_with_missing_home() {
    let root = temp_dir("resolve-missing-active-home");
    let openai_home = root.join("openai-ready");
    fs::create_dir_all(&openai_home).unwrap();

    let state = AppState {
        active_profile: Some("missing-home".to_string()),
        profiles: BTreeMap::from([
            (
                "missing-home".to_string(),
                ProfileEntry {
                    codex_home: root.join("missing-home"),
                    managed: true,
                    email: None,
                    provider: ProfileProvider::Openai,
                },
            ),
            (
                "openai-ready".to_string(),
                ProfileEntry {
                    codex_home: openai_home,
                    managed: true,
                    email: None,
                    provider: ProfileProvider::Openai,
                },
            ),
        ]),
        ..AppState::default()
    };

    let selected =
        resolve_runtime_launch_profile_name(&state, None).expect("resolve runtime launch name");
    assert_eq!(selected, "openai-ready");
}

#[test]
fn prepare_runtime_launch_persists_implicit_selection_when_none_is_active() {
    let root = temp_dir("persist-no-active-profile-selection");
    let _env = TestEnvVarGuard::set("PRODEX_HOME", root.to_str().unwrap());
    let main_home = root.join("main-home");
    let second_home = root.join("second-home");
    fs::create_dir_all(&main_home).unwrap();
    fs::create_dir_all(&second_home).unwrap();
    write_state(
        &root,
        AppState {
            active_profile: None,
            profiles: BTreeMap::from([
                (
                    "main".to_string(),
                    ProfileEntry {
                        codex_home: main_home.clone(),
                        managed: false,
                        email: None,
                        provider: ProfileProvider::Openai,
                    },
                ),
                (
                    "second".to_string(),
                    ProfileEntry {
                        codex_home: second_home,
                        managed: false,
                        email: None,
                        provider: ProfileProvider::Openai,
                    },
                ),
            ]),
            ..AppState::default()
        },
    );

    let prepared = prepare_runtime_launch(RuntimeLaunchRequest {
        profile: None,
        allow_auto_rotate: true,
        auto_redeem: false,
        skip_quota_check: true,
        base_url: None,
        upstream_no_proxy: false,
        include_code_review: false,
        requested_model: None,
        smart_context_enabled: false,
        presidio_redaction_enabled: false,
        model_context_window_tokens: None,
        gemini_thinking_budget_tokens: None,
        force_runtime_proxy: false,
        model_provider_override: None,
        profile_v2_name: None,
        external_provider: None,
        external_provider_api_key: None,
    })
    .unwrap();

    assert_eq!(prepared.codex_home, main_home);
    let paths = AppPaths::discover().unwrap();
    let state = AppState::load(&paths).unwrap();
    assert_eq!(state.active_profile.as_deref(), Some("main"));
    assert!(state.last_run_selected_at.contains_key("main"));
}

#[test]
fn prepare_runtime_launch_replaces_deleted_active_profile_selection() {
    let root = temp_dir("persist-deleted-active-profile-selection");
    let _env = TestEnvVarGuard::set("PRODEX_HOME", root.to_str().unwrap());
    let main_home = root.join("main-home");
    fs::create_dir_all(&main_home).unwrap();
    write_state(
        &root,
        AppState {
            active_profile: Some("deleted".to_string()),
            profiles: BTreeMap::from([(
                "main".to_string(),
                ProfileEntry {
                    codex_home: main_home.clone(),
                    managed: false,
                    email: None,
                    provider: ProfileProvider::Openai,
                },
            )]),
            ..AppState::default()
        },
    );

    let prepared = prepare_runtime_launch(RuntimeLaunchRequest {
        profile: None,
        allow_auto_rotate: true,
        auto_redeem: false,
        skip_quota_check: true,
        base_url: None,
        upstream_no_proxy: false,
        include_code_review: false,
        requested_model: None,
        smart_context_enabled: false,
        presidio_redaction_enabled: false,
        model_context_window_tokens: None,
        gemini_thinking_budget_tokens: None,
        force_runtime_proxy: false,
        model_provider_override: None,
        profile_v2_name: None,
        external_provider: None,
        external_provider_api_key: None,
    })
    .unwrap();

    assert_eq!(prepared.codex_home, main_home);
    let paths = AppPaths::discover().unwrap();
    let state = AppState::load(&paths).unwrap();
    assert_eq!(state.active_profile.as_deref(), Some("main"));
    assert!(state.last_run_selected_at.contains_key("main"));
}

#[test]
fn runtime_launch_selection_respects_concurrent_profile_changes() {
    let root = temp_dir("persist-concurrent-profile-selection");
    let paths = AppPaths {
        state_file: root.join("state.json"),
        managed_profiles_root: root.join("profiles"),
        shared_codex_root: root.join("shared-codex"),
        legacy_shared_codex_root: root.join("shared"),
        root,
    };
    let state = AppState {
        profiles: ["main", "other"]
            .into_iter()
            .map(|name| {
                (
                    name.to_owned(),
                    ProfileEntry {
                        codex_home: paths.root.join(name),
                        managed: false,
                        email: None,
                        provider: ProfileProvider::Openai,
                    },
                )
            })
            .collect(),
        ..AppState::default()
    };
    state.save(&paths).unwrap();
    let mut observed = load_registered_app_state_and_repair(&paths).unwrap();

    let mut current = observed.state.clone();
    activate_profile(&mut current, "other");
    current.save(&paths).unwrap();
    let activated_fallback = save_runtime_launch_profile_selection(
        &paths,
        &mut observed,
        "main",
        RuntimeLaunchProfileUpdate::RecordRunAndActivateIfUnchanged,
    )
    .unwrap();
    assert_eq!(activated_fallback, None);
    assert_eq!(observed.state.active_profile.as_deref(), Some("other"));
    assert!(observed.state.last_run_selected_at.contains_key("main"));
    assert_eq!(AppState::load(&paths).unwrap(), observed.state);

    let mut replacement = observed.state.clone();
    replacement.profiles.get_mut("main").unwrap().codex_home = paths.root.join("replacement");
    replacement.save(&paths).unwrap();
    let error = save_runtime_launch_profile_selection(
        &paths,
        &mut observed,
        "main",
        RuntimeLaunchProfileUpdate::ActivateForQuota,
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("profile 'main' was removed or changed")
    );
    assert_eq!(AppState::load(&paths).unwrap(), replacement);

    replacement
        .save_with_removed_profiles(&paths, &["main".to_string()])
        .unwrap();
    let mut recreated = AppState::load(&paths).unwrap();
    recreated
        .profiles
        .insert("main".to_string(), observed.state.profiles["main"].clone());
    recreated.save(&paths).unwrap();
    let recreated = load_registered_app_state_and_repair(&paths).unwrap();
    assert_eq!(recreated.state.profiles, observed.state.profiles);
    assert_ne!(
        recreated.registrations["main"],
        observed.registrations["main"]
    );

    let error = save_runtime_launch_profile_selection(
        &paths,
        &mut observed,
        "main",
        RuntimeLaunchProfileUpdate::ActivateForQuota,
    )
    .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("profile 'main' was removed or changed")
    );
    assert_eq!(AppState::load(&paths).unwrap(), recreated.state);
    fs::remove_dir_all(&paths.root).unwrap();
}

#[test]
fn runtime_launch_rejects_recreated_profile_before_continuation_migration() {
    let root = crate::test_support::TestTempDir::new("runtime-launch-profile-recreation");
    let _home = TestEnvVarGuard::set("PRODEX_HOME", &root.path().to_string_lossy());
    let _shared = TestEnvVarGuard::set(
        "PRODEX_SHARED_CODEX_HOME",
        &root.path().join("shared-codex").to_string_lossy(),
    );
    let _code = TestEnvVarGuard::set("CODEX_HOME", &root.path().join("codex").to_string_lossy());
    let _claude = TestEnvVarGuard::set(
        "CLAUDE_CONFIG_DIR",
        &root.path().join("claude").to_string_lossy(),
    );
    let _logs = TestEnvVarGuard::set(
        "PRODEX_RUNTIME_LOG_DIR",
        &root.path().join("logs").to_string_lossy(),
    );
    let paths = AppPaths::discover().unwrap();
    let codex_home = paths.root.join("main-home");
    create_codex_home_if_missing(&codex_home).unwrap();
    let mut state = AppState {
        active_profile: Some("main".to_string()),
        profiles: BTreeMap::from([(
            "main".to_string(),
            ProfileEntry {
                codex_home,
                managed: false,
                email: None,
                provider: ProfileProvider::Openai,
            },
        )]),
        response_profile_bindings: BTreeMap::from([(
            "resp_previous_registration".to_string(),
            prodex_state::ResponseProfileBinding {
                profile_name: "main".to_string(),
                bound_at: chrono::Local::now().timestamp(),
                binding_identity: None,
            },
        )]),
        ..AppState::default()
    };
    state.save(&paths).unwrap();
    let (_, original_registrations) =
        crate::app_state::load_app_state_with_registration_recovery(&paths)
            .unwrap()
            .value;

    let builder = RuntimeLaunchPreparationBuilder::from_request(
        RuntimeLaunchRequest {
            profile: Some("main"),
            allow_auto_rotate: false,
            auto_redeem: false,
            skip_quota_check: true,
            base_url: Some("http://127.0.0.1:9"),
            upstream_no_proxy: true,
            include_code_review: false,
            requested_model: None,
            smart_context_enabled: false,
            presidio_redaction_enabled: false,
            model_context_window_tokens: None,
            gemini_thinking_budget_tokens: None,
            force_runtime_proxy: true,
            model_provider_override: None,
            profile_v2_name: None,
            external_provider: None,
            external_provider_api_key: None,
        },
        None,
    )
    .unwrap();

    AppState::default()
        .save_with_removed_profiles(&paths, &["main".to_string()])
        .unwrap();
    state.response_profile_bindings.clear();
    state.save(&paths).unwrap();
    let (current, current_registrations) =
        crate::app_state::load_app_state_with_registration_recovery(&paths)
            .unwrap()
            .value;
    assert_eq!(current, state);
    assert_ne!(
        original_registrations["main"],
        current_registrations["main"]
    );

    let continuation_path = crate::runtime_persistence::runtime_continuations_file_path(&paths);
    let listen = "127.0.0.1:0".parse().unwrap();
    let error = match builder.build_with_proxy_listen(false, Some(listen), None) {
        Ok(launch) => {
            drop(launch);
            panic!(
                "startup accepted recreated profile (continuation sidecar written: {})",
                continuation_path.exists()
            );
        }
        Err(error) => error,
    };
    assert!(format!("{error:#}").contains("profile 'main'"), "{error:#}");
    assert!(!continuation_path.exists());
}

#[test]
fn prepare_runtime_launch_allows_profileless_antigravity() {
    let root = temp_dir("profileless-antigravity");
    let _env = TestEnvVarGuard::set("PRODEX_HOME", root.to_str().unwrap());
    let shared_root = root.join("shared-codex");
    let _shared = TestEnvVarGuard::set("PRODEX_SHARED_CODEX_HOME", shared_root.to_str().unwrap());
    let prepared = prepare_runtime_launch(RuntimeLaunchRequest {
        profile: None,
        allow_auto_rotate: true,
        auto_redeem: false,
        skip_quota_check: true,
        base_url: None,
        upstream_no_proxy: false,
        include_code_review: false,
        requested_model: None,
        smart_context_enabled: false,
        presidio_redaction_enabled: false,
        model_context_window_tokens: None,
        gemini_thinking_budget_tokens: None,
        force_runtime_proxy: false,
        model_provider_override: None,
        profile_v2_name: None,
        external_provider: Some("antigravity"),
        external_provider_api_key: None,
    })
    .unwrap();
    assert_eq!(prepared.codex_home, shared_root);
    assert!(!prepared.managed);
    assert!(prepared.runtime_proxy.is_none());
}
