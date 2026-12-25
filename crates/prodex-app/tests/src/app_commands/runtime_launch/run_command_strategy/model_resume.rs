use super::*;
use crate::profile_local_config::{
    PRODEX_OPENAI_COMPAT_PROVIDER_ID, write_profile_openai_compatible_base_url,
};
use crate::test_support::TestTempDir;

#[test]
fn run_strategy_leaves_native_context_and_compaction_to_codex() {
    let temp = TestTempDir::new("run-native-context");
    let root = temp.path();
    fs::write(root.join("config.toml"), "model = 'gpt-6.1-sol'\n").unwrap();
    fs::write(
        root.join("models_cache.json"),
        r#"{"models":[{"slug":"gpt-6.1-sol","context_window":272000,"max_context_window":872000,"effective_context_window_percent":95}]}"#,
    )
    .unwrap();
    let prepared = PreparedRuntimeLaunch {
        selected_profile: None,
        paths: AppPaths {
            root: root.to_path_buf(),
            state_file: root.join("state.json"),
            managed_profiles_root: root.join("profiles"),
            shared_codex_root: root.join("shared"),
            legacy_shared_codex_root: root.join("legacy-shared"),
        },
        codex_home: root.to_path_buf(),
        managed: false,
        runtime_proxy: None,
    };

    let context = "model_context_window=invalid";
    let compaction = "--config=model_auto_compact_token_limit=430000";
    for (args, expected) in [
        (&["exec", "continue"][..], &[][..]),
        (
            &["exec", "-c", context, compaction, "continue"][..],
            &[context, compaction][..],
        ),
    ] {
        let mut strategy = RunCommandStrategy::new(RunArgs {
            profile: None,
            auto_rotate: false,
            no_auto_rotate: true,
            auto_redeem: false,
            skip_quota_check: true,
            full_access: false,
            base_url: None,
            no_proxy: false,
            dry_run: true,
            codex_features: CodexRuntimeFeatureArgs::default(),
            codex_args: args.iter().map(OsString::from).collect(),
        })
        .unwrap();
        let plan = strategy.build_plan(&prepared, None).unwrap();
        let context_args: Vec<_> = plan
            .child
            .args
            .iter()
            .filter_map(|arg| arg.to_str())
            .filter(|arg| {
                arg.contains("model_context_window=")
                    || arg.contains("model_auto_compact_token_limit=")
            })
            .collect();
        assert_eq!(context_args, expected);
    }
}

#[test]
fn run_strategy_projects_profile_compatibility_provider_for_in_app_resume() {
    let temp = TestTempDir::new("in-app-resume-profile-provider");
    let root = temp.path();
    let profile_home = root.join("profile-home");
    fs::create_dir_all(&profile_home).unwrap();
    fs::write(
        profile_home.join("config.toml"),
        "model = 'gpt-6.2-sol'\nmodel_reasoning_effort = 'high'\n",
    )
    .unwrap();
    let base_url = "http://127.0.0.1:9/v1";
    write_profile_openai_compatible_base_url(&profile_home, Some(base_url)).unwrap();
    let prepared = PreparedRuntimeLaunch {
        selected_profile: None,
        paths: AppPaths {
            root: root.to_path_buf(),
            state_file: root.join("state.json"),
            managed_profiles_root: root.join("profiles"),
            shared_codex_root: root.join("shared"),
            legacy_shared_codex_root: root.join("legacy-shared"),
        },
        codex_home: profile_home,
        managed: false,
        runtime_proxy: None,
    };

    let mut strategy = RunCommandStrategy::new(RunArgs {
        profile: Some("main".to_string()),
        auto_rotate: false,
        no_auto_rotate: true,
        auto_redeem: false,
        skip_quota_check: true,
        full_access: false,
        base_url: None,
        no_proxy: false,
        dry_run: true,
        codex_features: CodexRuntimeFeatureArgs::default(),
        codex_args: Vec::new(),
    })
    .unwrap();
    let plan = strategy.build_plan(&prepared, None).unwrap();
    assert_eq!(strategy.recovery_model.as_deref(), Some("gpt-6.2-sol"));

    for key in ["model", "model_provider", "model_reasoning_effort"] {
        assert!(
            codex_cli_config_override_value(&plan.child.args, key).is_none(),
            "{key} must not prevent Codex from restoring the selected thread model"
        );
    }
    let config: toml::Value =
        toml::from_str(&fs::read_to_string(plan.child.codex_home.join("config.toml")).unwrap())
            .unwrap();
    assert_eq!(
        config.get("model_provider").and_then(toml::Value::as_str),
        Some(PRODEX_OPENAI_COMPAT_PROVIDER_ID)
    );
    assert_eq!(
        config.get("model").and_then(toml::Value::as_str),
        Some("gpt-6.2-sol")
    );
    assert_eq!(
        config
            .get("model_reasoning_effort")
            .and_then(toml::Value::as_str),
        Some("high")
    );
    assert_eq!(
        codex_cli_config_override_value(
            &plan.child.args,
            &format!("model_providers.{PRODEX_OPENAI_COMPAT_PROVIDER_ID}.base_url")
        )
        .as_deref(),
        Some(base_url)
    );
}

#[test]
fn runtime_launch_parses_model_context_window_override() {
    assert_eq!(
        runtime_launch_cli_model_context_window_tokens(&[
            OsString::from("-c"),
            OsString::from("model_context_window=65536"),
        ]),
        Some(65_536)
    );
}

#[test]
fn runtime_launch_reads_profile_v2_model_context_window_overlay() {
    let temp = TestTempDir::new("profile-v2-context-window");
    let root = temp.path();
    fs::write(root.join("config.toml"), "model_context_window = 8192\n").unwrap();
    fs::write(
        root.join("local.config.toml"),
        "model_context_window = 65536\n",
    )
    .unwrap();

    assert!(
        codex_profile_v2_config_path(root, "local")
            .unwrap()
            .exists()
    );
    assert_eq!(
        runtime_launch_config_model_context_window_tokens(root),
        Some(8192)
    );
    let local_context =
        runtime_launch_config_model_context_window_tokens_with_profile_v2(root, Some("local"))
            .unwrap();
    let fallback_context =
        runtime_launch_config_model_context_window_tokens_with_profile_v2(root, Some("missing"))
            .unwrap();
    assert_eq!(local_context, Some(65_536));
    assert_eq!(fallback_context, Some(8192));
}
