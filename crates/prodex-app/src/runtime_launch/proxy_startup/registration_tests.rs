use super::*;
use crate::test_support::TestTempDir;
use std::cell::Cell;

thread_local! {
    pub(super) static AFTER_CONTINUATION_LOAD: Cell<Option<Box<dyn FnOnce()>>> =
        const { Cell::new(None) };
}

#[test]
fn runtime_proxy_rejects_registration_change_after_loading_continuations() {
    let root = TestTempDir::new("runtime-proxy-registration-restore");
    let _logs = crate::TestEnvVarGuard::set(
        "PRODEX_RUNTIME_LOG_DIR",
        &root.path().join("logs").to_string_lossy(),
    );
    let paths = AppPaths {
        root: root.path().to_path_buf(),
        state_file: root.path().join("state.json"),
        managed_profiles_root: root.path().join("profiles"),
        shared_codex_root: root.path().join("shared"),
        legacy_shared_codex_root: root.path().join("legacy-shared"),
    };
    let state = AppState {
        active_profile: Some("main".to_string()),
        profiles: BTreeMap::from([(
            "main".to_string(),
            ProfileEntry {
                codex_home: root.path().join("main-home"),
                managed: false,
                email: None,
                provider: ProfileProvider::Openai,
            },
        )]),
        ..AppState::default()
    };
    state.save(&paths).unwrap();
    let (state, registrations) =
        crate::app_state::load_app_state_with_registration_recovery(&paths)
            .unwrap()
            .value;
    let now = Local::now().timestamp();
    let continuations = RuntimeContinuationStore {
        response_profile_bindings: BTreeMap::from([(
            "resp_fixture".to_string(),
            ResponseProfileBinding {
                profile_name: "main".to_string(),
                bound_at: now,
                binding_identity: None,
            },
        )]),
        ..RuntimeContinuationStore::default()
    };
    save_runtime_continuations_for_profiles(&paths, &continuations, &state.profiles).unwrap();
    save_runtime_continuation_journal_for_profiles(&paths, &continuations, &state.profiles, now)
        .unwrap();

    let replacement_paths = paths.clone();
    let replacement = state.clone();
    let registration = registrations["main"].clone();
    AFTER_CONTINUATION_LOAD.set(Some(Box::new(move || {
        AppState::default()
            .save_with_removed_profiles(&replacement_paths, &["main".to_string()])
            .unwrap();
        replacement.save(&replacement_paths).unwrap();
        let (current, current_registrations) =
            crate::app_state::load_app_state_with_registration_recovery(&replacement_paths)
                .unwrap()
                .value;
        assert_eq!(current, replacement);
        assert_ne!(current_registrations["main"], registration);
    })));

    let result = start_runtime_rotation_proxy_with_options(RuntimeRotationProxyStartOptions {
        paths: &paths,
        state: &state,
        profile_registrations: Some(&registrations),
        current_profile: "main",
        upstream_base_url: "http://127.0.0.1:9".to_string(),
        include_code_review: false,
        upstream_no_proxy: true,
        auto_redeem: false,
        smart_context_enabled: false,
        presidio_redaction_enabled: false,
        model_context_window_tokens: None,
        listen: None,
    });
    assert!(AFTER_CONTINUATION_LOAD.take().is_none());
    let error = match result {
        Ok(proxy) => {
            drop(proxy);
            panic!("proxy started after the observed profile was replaced");
        }
        Err(error) => error,
    };
    assert!(error.to_string().contains("profile 'main'"), "{error:#}");
}
