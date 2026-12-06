use super::*;

#[test]
fn parses_model_provider_from_config_toml() {
    let root = temp_dir("model-provider");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("config.toml"),
        "model_provider = \"amazon-bedrock\"\nmodel = \"gpt-5.4\"\n",
    )
    .unwrap();

    assert_eq!(
        codex_configured_model_provider(&root).unwrap().as_deref(),
        Some("amazon-bedrock")
    );
}

#[test]
fn parses_exact_key_without_stopping_on_prefix_match() {
    let root = temp_dir("exact-key");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("config.toml"),
        "model_provider = \"prodex-local\"\nmodel = \"qwen3-coder\"\n",
    )
    .unwrap();

    assert_eq!(
        codex_config_value(&root, "model").unwrap().as_deref(),
        Some("qwen3-coder")
    );
}

#[test]
fn parses_nested_toml_table_string_value() {
    let root = temp_dir("nested-table-string-value");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("config.toml"),
        "[model_providers.prodex-local]\nbase_url = 'http://127.0.0.1:8131/v1'\n",
    )
    .unwrap();

    assert_eq!(
        codex_config_value(&root, "model_providers.prodex-local.base_url")
            .unwrap()
            .as_deref(),
        Some("http://127.0.0.1:8131/v1")
    );
}

#[test]
fn parses_typed_nested_toml_value() {
    let root = temp_dir("typed-nested-value");
    fs::create_dir_all(&root).unwrap();
    let config_path = root.join("config.toml");
    fs::write(
        &config_path,
        "[deepseek]\nstrict_tools = true\nnotify = ['user-notifier']\n",
    )
    .unwrap();

    assert_eq!(
        codex_config_file_toml_value(&config_path, "deepseek.strict_tools").unwrap(),
        Some(toml::Value::Boolean(true))
    );
    assert!(matches!(
        codex_config_file_toml_value(&config_path, "deepseek.notify").unwrap(),
        Some(toml::Value::Array(_))
    ));
}

#[test]
fn exact_config_value_preserves_empty_and_whitespace_strings() {
    let root = temp_dir("exact-config-values");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("config.toml"),
        "empty = ''\nspaced = ' 128000 '\n",
    )
    .unwrap();

    assert_eq!(
        codex_config_exact_value(&root, "empty").unwrap().as_deref(),
        Some("")
    );
    assert_eq!(
        codex_config_exact_value(&root, "spaced")
            .unwrap()
            .as_deref(),
        Some(" 128000 ")
    );
    assert_eq!(codex_config_value(&root, "empty").unwrap(), None);
}

#[test]
fn exact_cli_override_preserves_empty_and_quoted_whitespace() {
    assert_eq!(
        codex_cli_config_override_exact_value(
            &[OsString::from("--config=model_context_window=''")],
            "model_context_window",
        )
        .as_deref(),
        Some("")
    );
    assert_eq!(
        codex_cli_config_override_exact_value(
            &[
                OsString::from("-c"),
                OsString::from("model_context_window=' 128000 '"),
            ],
            "model_context_window",
        )
        .as_deref(),
        Some(" 128000 ")
    );
    assert_eq!(
        codex_cli_config_override_value(
            &[OsString::from("--config=model_context_window=''")],
            "model_context_window",
        ),
        None
    );
}

#[test]
fn repeated_cli_overrides_use_the_last_value_before_literal_boundary() {
    let args = [
        OsString::from("-c"),
        OsString::from("model='first'"),
        OsString::from("--config=model='last'"),
        OsString::from("--"),
        OsString::from("--config=model='ignored'"),
    ];

    assert_eq!(
        codex_cli_config_override_value(&args, "model").as_deref(),
        Some("last")
    );
    assert_eq!(
        codex_cli_config_override_exact_value(&args, "model").as_deref(),
        Some("last")
    );
}

#[test]
fn cli_override_takes_precedence_over_config_file() {
    let root = temp_dir("cli-override-precedence");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("config.toml"), "model_provider = 'openai'\n").unwrap();

    let provider = codex_non_openai_model_provider(
        &root,
        codex_cli_config_override_value(
            &[
                OsString::from("--config"),
                OsString::from("model_provider='amazon-bedrock'"),
            ],
            "model_provider",
        )
        .as_deref(),
    )
    .unwrap()
    .unwrap();

    assert_eq!(provider.provider_id, "amazon-bedrock");
    assert_eq!(provider.source, CodexModelProviderSource::CliOverride);
}

#[test]
fn parses_valid_profile_v2_from_codex_args() {
    assert_eq!(
        codex_cli_profile_v2_name(&[
            OsString::from("exec"),
            OsString::from("--profile"),
            OsString::from("local_1-prod"),
        ])
        .as_deref(),
        Some("local_1-prod")
    );
    assert_eq!(
        codex_cli_profile_v2_name(&[OsString::from("--profile=team_2")]).as_deref(),
        Some("team_2")
    );
    assert_eq!(
        codex_cli_profile_v2_name(&[OsString::from("--profile-v2=team_2")]).as_deref(),
        Some("team_2")
    );
    assert_eq!(
        codex_cli_profile_v2_name(&[OsString::from("-p"), OsString::from("team_2")]).as_deref(),
        Some("team_2")
    );
    assert_eq!(
        codex_cli_profile_v2_name(&[OsString::from("-pteam_2")]).as_deref(),
        Some("team_2")
    );
    assert_eq!(
        codex_cli_profile_v2_name(&[OsString::from("-p=team_2")]).as_deref(),
        Some("team_2")
    );
}

#[test]
fn ignores_path_like_profile_v2_names_for_config_lookup() {
    let root = temp_dir("profile-v2-path-like");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("config.toml"),
        "model_provider = 'amazon-bedrock'\n",
    )
    .unwrap();
    fs::write(root.join("evil.config.toml"), "model_provider = 'openai'\n").unwrap();

    assert_eq!(
        codex_cli_profile_v2_name(&[OsString::from("--profile-v2=../evil")]),
        None
    );
    assert_eq!(
        codex_configured_model_provider_with_profile_v2(&root, Some("../evil"))
            .unwrap()
            .as_deref(),
        Some("amazon-bedrock")
    );
}

#[test]
fn profile_v2_config_overlays_base_config_for_model_provider() {
    let root = temp_dir("profile-v2-overlay");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("config.toml"),
        "model_provider = 'amazon-bedrock'\n",
    )
    .unwrap();
    fs::write(
        root.join("local.config.toml"),
        "model_provider = 'openai'\n",
    )
    .unwrap();

    assert_eq!(
        codex_configured_model_provider_with_profile_v2(&root, Some("local"))
            .unwrap()
            .as_deref(),
        Some("openai")
    );
    assert!(
        codex_non_openai_model_provider_with_profile_v2(&root, None, Some("local"))
            .unwrap()
            .is_none()
    );
}

#[test]
fn profile_v2_config_is_used_for_args_when_no_cli_override_exists() {
    let root = temp_dir("profile-v2-args");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("config.toml"), "model_provider = 'openai'\n").unwrap();
    fs::write(
        root.join("bedrock.config.toml"),
        "model_provider = 'amazon-bedrock'\n",
    )
    .unwrap();

    let provider = codex_non_openai_model_provider_for_args(
        &root,
        &[
            OsString::from("exec"),
            OsString::from("-p"),
            OsString::from("bedrock"),
        ],
    )
    .unwrap()
    .unwrap();

    assert_eq!(provider.provider_id, "amazon-bedrock");
    assert_eq!(
        provider.source,
        CodexModelProviderSource::ProfileV2ConfigFile
    );
}

#[test]
fn effective_config_helpers_include_profile_v2_overlays() {
    let root = temp_dir("profile-v2-effective");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("config.toml"),
        "model = 'base-model'\nmodel_context_window = '128000'\n",
    )
    .unwrap();
    fs::write(
        root.join("selected.config.toml"),
        "model = 'profile-model'\nmodel_context_window = ''\n",
    )
    .unwrap();
    let args = [OsString::from("--profile=selected")];

    assert_eq!(
        codex_effective_config_value(&root, &args, "model")
            .unwrap()
            .as_deref(),
        Some("profile-model")
    );
    assert_eq!(
        codex_effective_config_exact_value(&root, &args, "model_context_window")
            .unwrap()
            .as_deref(),
        Some("")
    );
}

#[test]
fn cli_override_takes_precedence_over_profile_v2_config() {
    let root = temp_dir("profile-v2-cli-override");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("config.toml"),
        "model_provider = 'base-provider'\ninvalid = [\n",
    )
    .unwrap();
    fs::write(
        root.join("bedrock.config.toml"),
        "model_provider = 'openai'\n",
    )
    .unwrap();

    let provider = codex_non_openai_model_provider_for_args(
        &root,
        &[
            OsString::from("--profile-v2=bedrock"),
            OsString::from("--config=model_provider=amazon-bedrock"),
        ],
    )
    .unwrap()
    .unwrap();

    assert_eq!(provider.provider_id, "amazon-bedrock");
    assert_eq!(provider.source, CodexModelProviderSource::CliOverride);
}

#[test]
fn explicit_openai_override_clears_non_openai_config() {
    let root = temp_dir("explicit-openai-override");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("config.toml"),
        "model_provider = 'amazon-bedrock'\n",
    )
    .unwrap();

    let provider = codex_non_openai_model_provider(
        &root,
        codex_cli_config_override_value(
            &[OsString::from("--config=model_provider=openai")],
            "model_provider",
        )
        .as_deref(),
    );

    assert!(provider.unwrap().is_none());
}

#[test]
fn invalid_toml_null_is_reported() {
    let root = temp_dir("fast-service-tier-not-model-provider");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("config.toml"),
        "service_tier = null\n[notice]\nfast_default_opt_out = true\n",
    )
    .unwrap();

    assert!(matches!(
        codex_configured_model_provider(&root),
        Err(CodexConfigError::Parse { .. })
    ));
    assert_eq!(
        codex_cli_config_override_value(
            &[
                OsString::from("-c"),
                OsString::from("service_tier=null"),
                OsString::from("--config=notice.fast_default_opt_out=true"),
            ],
            "model_provider",
        ),
        None
    );
}

#[test]
fn model_provider_override_survives_fast_service_tier_config() {
    let root = temp_dir("model-provider-with-fast-service-tier");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("config.toml"),
        "model_provider = 'amazon-bedrock'\n",
    )
    .unwrap();

    let override_value = codex_cli_config_override_value(
        &[
            OsString::from("-c"),
            OsString::from("service_tier=null"),
            OsString::from("--config=notice.fast_default_opt_out=true"),
            OsString::from("--config"),
            OsString::from("model_provider=openai"),
        ],
        "model_provider",
    );

    assert_eq!(override_value.as_deref(), Some("openai"));
    assert!(
        codex_non_openai_model_provider(&root, override_value.as_deref())
            .unwrap()
            .is_none()
    );
}

#[test]
fn malformed_toml_is_reported_instead_of_partially_parsed() {
    let root = temp_dir("malformed");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("config.toml"),
        "model_provider = 'amazon-bedrock'\ninvalid = [\n",
    )
    .unwrap();

    assert!(matches!(
        codex_configured_model_provider(&root),
        Err(CodexConfigError::Parse { .. })
    ));
    assert!(matches!(
        codex_non_openai_model_provider(&root, Some("cli-provider")),
        Err(CodexConfigError::Parse { .. })
    ));
}

#[test]
fn oversized_config_is_rejected_after_bounded_read() {
    let root = temp_dir("oversized");
    fs::create_dir_all(&root).unwrap();
    fs::write(
        root.join("config.toml"),
        vec![b'a'; CODEX_CONFIG_MAX_BYTES as usize + 1],
    )
    .unwrap();

    let error = codex_config_value(&root, "model_provider").unwrap_err();

    let CodexConfigError::Read { source, .. } = error else {
        panic!("expected bounded read error")
    };
    assert_eq!(source.kind(), io::ErrorKind::InvalidData);
    assert!(source.to_string().contains("safe size limit"));
    fs::remove_dir_all(root).unwrap();
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = env::temp_dir().join(format!(
        "prodex-codex-config-{name}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    dir
}

mod custom_provider;
