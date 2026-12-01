use super::preflight::preflight_request;
use super::*;
use crate::test_support::TestTempDir;

fn with_launch_home(test: impl FnOnce(AppPaths)) {
    let temp = TestTempDir::new("runtime-launch-modes");
    let _home = TestEnvVarGuard::set("PRODEX_HOME", &temp.path().to_string_lossy());
    let _shared = TestEnvVarGuard::set("PRODEX_SHARED_CODEX_HOME", "shared-codex");
    let _logs = TestEnvVarGuard::set(
        "PRODEX_RUNTIME_LOG_DIR",
        &temp.path().join("logs").to_string_lossy(),
    );
    test(AppPaths::discover().unwrap());
}

fn launch_request() -> RuntimeLaunchRequest<'static> {
    RuntimeLaunchRequest {
        allow_auto_rotate: true,
        skip_quota_check: true,
        ..preflight_request(None)
    }
}

fn register_openai_pool(paths: &AppPaths) -> AppState {
    let state = AppState {
        active_profile: Some("main".to_owned()),
        profiles: ["main", "second"]
            .into_iter()
            .map(|name| {
                let codex_home = paths.root.join(name);
                write_runtime_launch_auth(
                    secret_store::auth_json_path(&codex_home),
                    serde_json::json!({
                        "tokens": {"access_token": format!("fixture-{name}")}
                    })
                    .to_string(),
                )
                .unwrap();
                (
                    name.to_owned(),
                    ProfileEntry {
                        codex_home,
                        managed: false,
                        email: None,
                        provider: ProfileProvider::Openai,
                    },
                )
            })
            .collect(),
        ..AppState::default()
    };
    state.save(paths).unwrap();
    state
}

#[test]
fn dry_run_previews_rotation_without_recording_selection() {
    with_launch_home(|paths| {
        let state = register_openai_pool(&paths);
        let original_state = fs::read(&paths.state_file).unwrap();
        let preview = prepare_runtime_launch_dry_run(launch_request()).unwrap();
        assert_eq!(preview.codex_home, state.profiles["main"].codex_home);
        let proxy = preview.runtime_proxy.unwrap();
        assert_eq!(proxy.listen_addr.port(), 0);
        assert_eq!(proxy.openai_mount_path, RUNTIME_PROXY_OPENAI_MOUNT_PATH);
        assert_eq!(fs::read(&paths.state_file).unwrap(), original_state);
    });
}

#[test]
fn profileless_local_launch_uses_shared_home_without_creating_profile() {
    with_launch_home(|paths| {
        let launched = prepare_runtime_launch(RuntimeLaunchRequest {
            model_provider_override: Some(SUPER_LOCAL_PROVIDER_ID),
            ..launch_request()
        })
        .unwrap();

        assert_eq!(launched.codex_home, paths.shared_codex_root);
        assert!(launched.codex_home.is_dir());
        assert!(!launched.managed);
        assert!(launched.runtime_proxy.is_none());
        assert!(!paths.state_file.exists());
    });
}

#[test]
fn profileless_rewrite_uses_same_mount_for_dry_run_and_launch() {
    const BASE_URL: &str = "http://127.0.0.1:9/v1";
    for profile_v2_name in [None, Some("local")] {
        with_launch_home(|paths| {
            if profile_v2_name.is_some() {
                fs::create_dir_all(&paths.shared_codex_root).unwrap();
                fs::write(
                    paths.shared_codex_root.join("local.config.toml"),
                    format!(
                        "model_provider = '{SUPER_LOCAL_PROVIDER_ID}'\n[model_providers.{SUPER_LOCAL_PROVIDER_ID}]\nbase_url = '{BASE_URL}'\n"
                    ),
                )
                .unwrap();
            }
            let request = || RuntimeLaunchRequest {
                base_url: profile_v2_name.is_none().then_some(BASE_URL),
                model_provider_override: profile_v2_name
                    .is_none()
                    .then_some(SUPER_LOCAL_PROVIDER_ID),
                profile_v2_name,
                smart_context_enabled: true,
                model_context_window_tokens: Some(65_536),
                ..launch_request()
            };

            let home_already_exists = paths.shared_codex_root.exists();
            let preview = prepare_runtime_launch_dry_run(request()).unwrap();
            assert_eq!(preview.codex_home, paths.shared_codex_root);
            let proxy_preview = preview.runtime_proxy.unwrap();
            assert_eq!(proxy_preview.listen_addr.port(), 0);
            assert_eq!(
                proxy_preview.openai_mount_path,
                RUNTIME_LOCAL_REWRITE_PROXY_MOUNT_PATH
            );
            assert_eq!(
                proxy_preview.local_model_provider_id.as_deref(),
                Some(SUPER_LOCAL_PROVIDER_ID)
            );
            assert_eq!(paths.shared_codex_root.exists(), home_already_exists);
            assert!(!paths.state_file.exists());

            let launched = prepare_runtime_launch(request()).unwrap();
            assert_eq!(launched.codex_home, paths.shared_codex_root);
            assert!(launched.codex_home.is_dir());
            assert!(!launched.managed);
            let proxy = launched.runtime_proxy.unwrap();
            assert_ne!(proxy.listen_addr.port(), 0);
            assert_eq!(proxy.openai_mount_path, proxy_preview.openai_mount_path);
            assert_eq!(
                proxy.local_model_provider_id,
                proxy_preview.local_model_provider_id
            );
            assert!(!paths.state_file.exists());
        });
    }
}

#[test]
fn local_provider_override_keeps_existing_profile_selection() {
    with_launch_home(|paths| {
        let state = register_openai_pool(&paths);
        let original_state = fs::read(&paths.state_file).unwrap();
        let request = || RuntimeLaunchRequest {
            model_provider_override: Some(SUPER_LOCAL_PROVIDER_ID),
            ..launch_request()
        };
        let preview = prepare_runtime_launch_dry_run(request()).unwrap();
        assert_eq!(preview.codex_home, state.profiles["main"].codex_home);
        assert!(!preview.managed);
        assert!(preview.runtime_proxy.is_none());
        assert_eq!(fs::read(&paths.state_file).unwrap(), original_state);

        let launched = prepare_runtime_launch(RuntimeLaunchRequest {
            profile: Some("second"),
            ..request()
        })
        .unwrap();
        assert_eq!(launched.codex_home, state.profiles["second"].codex_home);
        assert!(!launched.managed);
        assert!(launched.runtime_proxy.is_none());
        assert_eq!(
            AppState::load(&paths).unwrap().active_profile,
            state.active_profile
        );
    });
}

#[test]
fn native_profile_v2_provider_avoids_proxy_in_preview_and_launch() {
    with_launch_home(|paths| {
        let state = register_openai_pool(&paths);
        let home = &state.profiles["main"].codex_home;
        fs::write(home.join("config.toml"), "model_provider = 'openai'\n").unwrap();
        fs::write(
            home.join("bedrock.config.toml"),
            "model_provider = 'amazon-bedrock'\n",
        )
        .unwrap();
        let request = || RuntimeLaunchRequest {
            base_url: Some("http://127.0.0.1:9/backend-api"),
            profile: Some("main"),
            profile_v2_name: Some("bedrock"),
            ..launch_request()
        };

        let original_state = fs::read(&paths.state_file).unwrap();
        let preview = prepare_runtime_launch_dry_run(request()).unwrap();
        assert_eq!(&preview.codex_home, home);
        assert!(preview.runtime_proxy.is_none());
        assert_eq!(fs::read(&paths.state_file).unwrap(), original_state);

        let launched = prepare_runtime_launch(request()).unwrap();
        assert_eq!(&launched.codex_home, home);
        assert!(launched.runtime_proxy.is_none());
    });
}
