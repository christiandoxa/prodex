use crate::runtime_catalog_config::toml_string_literal;
use crate::{
    codex_cli_config_override_value, codex_effective_config_exact_value,
    codex_effective_config_value,
};
use anyhow::{Context, Result, bail};
use prodex_cli::{
    SUPER_ANTHROPIC_DEFAULT_AUTO_COMPACT_LIMIT, SUPER_ANTHROPIC_DEFAULT_CONTEXT_WINDOW,
    SUPER_ANTHROPIC_DEFAULT_MODEL, SUPER_COPILOT_DEFAULT_AUTO_COMPACT_LIMIT,
    SUPER_COPILOT_DEFAULT_CONTEXT_WINDOW, SUPER_COPILOT_DEFAULT_MODEL,
    SUPER_KIRO_DEFAULT_AUTO_COMPACT_LIMIT, SUPER_KIRO_DEFAULT_CONTEXT_WINDOW,
    SUPER_KIRO_DEFAULT_MODEL,
};
use prodex_kernel::super_provider_config::{
    ExternalProviderConfigError, ExternalProviderNumericField, ExternalProviderNumericIssue,
    external_provider_numeric_config,
};
use prodex_provider_core::ProviderId;
use serde_json::json;
use std::ffi::OsString;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

#[cfg(test)]
mod catalog_merge_tests;
mod catalog_model;

const EXTERNAL_MODEL_CATALOG_FILE: &str = "prodex-external-provider-model-catalog.json";
pub(crate) const COPILOT_RUNTIME_MODEL_CATALOG_FILE: &str =
    "prodex-copilot-runtime-model-catalog.json";
pub(crate) const PROVIDER_MODEL_CATALOG_MAX_BYTES: u64 = 1024 * 1024;

pub(crate) fn provider_api_keys_from_list(value: &str) -> Option<Vec<String>> {
    let keys = value
        .split([',', ';', '\n'])
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string)
        .collect::<Vec<_>>();
    (!keys.is_empty()).then_some(keys)
}

pub(crate) fn read_provider_model_catalog_text(path: &Path) -> Result<Option<String>> {
    let file = match fs::File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error).context("failed to open provider model catalog"),
    };
    let mut contents = String::new();
    file.take(PROVIDER_MODEL_CATALOG_MAX_BYTES + 1)
        .read_to_string(&mut contents)
        .context("failed to read provider model catalog")?;
    if contents.len() as u64 > PROVIDER_MODEL_CATALOG_MAX_BYTES {
        bail!(
            "provider model catalog exceeds the hard limit of {} bytes",
            PROVIDER_MODEL_CATALOG_MAX_BYTES
        );
    }
    Ok(Some(contents))
}

#[derive(Clone, Copy)]
enum ExternalCatalogProvider {
    Anthropic,
    Copilot,
    Kiro,
}

pub(crate) fn write_copilot_runtime_model_catalog(
    codex_home: &Path,
    model_catalog: &[serde_json::Value],
) -> Result<()> {
    if model_catalog.len() > prodex_provider_core::PROVIDER_MODEL_CATALOG_HARD_LIMIT {
        bail!(
            "Copilot model catalog exceeds the hard limit of {} entries",
            prodex_provider_core::PROVIDER_MODEL_CATALOG_HARD_LIMIT
        );
    }
    prodex_shared_codex_fs::create_codex_home_if_missing(codex_home)?;
    let catalog_path = codex_home.join(COPILOT_RUNTIME_MODEL_CATALOG_FILE);
    let catalog = json!({ "models": model_catalog });
    let contents = serde_json::to_string_pretty(&catalog)
        .context("failed to serialize Copilot model catalog")?;
    if contents.len() as u64 > PROVIDER_MODEL_CATALOG_MAX_BYTES {
        bail!(
            "Copilot model catalog exceeds the hard limit of {} bytes",
            PROVIDER_MODEL_CATALOG_MAX_BYTES
        );
    }
    secret_store::SecretManager::new(secret_store::FileSecretBackend::new())
        .write_text(&secret_store::SecretLocation::file(&catalog_path), contents)
        .map_err(anyhow::Error::new)
        .with_context(|| format!("failed to write {}", catalog_path.display()))?;
    Ok(())
}

pub(crate) fn prepare_external_provider_catalog_codex_args(
    codex_home: &Path,
    user_args: &[OsString],
) -> Result<Vec<OsString>> {
    external_provider_catalog_codex_args(codex_home, user_args, true)
}

pub(crate) fn preview_external_provider_catalog_codex_args(
    codex_home: &Path,
    user_args: &[OsString],
) -> Result<Vec<OsString>> {
    external_provider_catalog_codex_args(codex_home, user_args, false)
}

fn external_provider_catalog_codex_args(
    codex_home: &Path,
    user_args: &[OsString],
    write_catalog: bool,
) -> Result<Vec<OsString>> {
    if codex_cli_config_override_value(user_args, "model_catalog_json").is_some() {
        return Ok(user_args.to_vec());
    }
    let Some(provider) = external_catalog_provider(codex_home, user_args)? else {
        return Ok(user_args.to_vec());
    };
    let model = external_catalog_model_for_launch(codex_home, user_args, provider)?;
    let context_window =
        codex_effective_config_exact_value(codex_home, user_args, "model_context_window")?;
    let auto_compact_token_limit = codex_effective_config_exact_value(
        codex_home,
        user_args,
        "model_auto_compact_token_limit",
    )?;
    let normalized = external_provider_numeric_config(
        context_window.as_deref(),
        provider.default_context_window() as u64,
        auto_compact_token_limit.as_deref(),
        provider.default_auto_compact_token_limit() as u64,
    )
    .map_err(|error| match error {
        ExternalProviderConfigError::InvalidValue { field, issue } => {
            let key = match field {
                ExternalProviderNumericField::ContextWindow => "model_context_window",
                ExternalProviderNumericField::AutoCompactTokenLimit => {
                    "model_auto_compact_token_limit"
                }
            };
            let message = match issue {
                ExternalProviderNumericIssue::Empty => "cannot be empty",
                ExternalProviderNumericIssue::Whitespace => "must not contain whitespace",
                ExternalProviderNumericIssue::InvalidUnsignedInteger => {
                    "must be an unsigned integer"
                }
                ExternalProviderNumericIssue::MustBeGreaterThanOne => "must be greater than 1",
            };
            anyhow::anyhow!("external provider {key} {message}")
        }
        ExternalProviderConfigError::Kernel(error) => {
            anyhow::anyhow!("external provider config normalization failed: {error:?}")
        }
    })?;
    let context_window = normalized.context_window;
    let auto_compact_token_limit = normalized.auto_compact_token_limit;
    let catalog_path = codex_home.join(EXTERNAL_MODEL_CATALOG_FILE);
    if write_catalog {
        write_external_model_catalog(
            codex_home,
            provider,
            &model,
            context_window,
            auto_compact_token_limit,
        )?;
    }
    let mut args = Vec::with_capacity(user_args.len() + 2);
    args.push(OsString::from("-c"));
    args.push(OsString::from(format!(
        "model_catalog_json={}",
        toml_string_literal(&catalog_path.to_string_lossy())
    )));
    args.extend(user_args.iter().cloned());
    Ok(args)
}

fn external_catalog_provider(
    codex_home: &Path,
    user_args: &[OsString],
) -> Result<Option<ExternalCatalogProvider>> {
    let Some(provider) = codex_effective_config_value(codex_home, user_args, "model_provider")?
    else {
        return Ok(None);
    };
    let provider = prodex_provider_core::provider_implementation_registry()
        .resolve_model_provider_id(&provider);
    Ok(match provider {
        Some(ProviderId::Anthropic) => Some(ExternalCatalogProvider::Anthropic),
        Some(ProviderId::Copilot) => Some(ExternalCatalogProvider::Copilot),
        Some(ProviderId::Kiro) => Some(ExternalCatalogProvider::Kiro),
        _ => None,
    })
}

fn external_catalog_model_for_launch(
    codex_home: &Path,
    user_args: &[OsString],
    provider: ExternalCatalogProvider,
) -> Result<String> {
    Ok(
        codex_effective_config_value(codex_home, user_args, "model")?
            .map(|model| model.trim().to_string())
            .filter(|model| !model.is_empty())
            .unwrap_or_else(|| provider.default_model().to_string()),
    )
}

fn write_external_model_catalog(
    codex_home: &Path,
    provider: ExternalCatalogProvider,
    model: &str,
    context_window: u64,
    auto_compact_token_limit: u64,
) -> Result<PathBuf> {
    prodex_shared_codex_fs::create_codex_home_if_missing(codex_home)?;
    let catalog_path = codex_home.join(EXTERNAL_MODEL_CATALOG_FILE);
    let catalog = json!({
        "models": catalog_model::external_catalog_models(
            codex_home,
            provider,
            model,
            context_window,
            auto_compact_token_limit,
        )?
    });
    let contents =
        serde_json::to_string_pretty(&catalog).context("failed to serialize provider catalog")?;
    secret_store::SecretManager::new(secret_store::FileSecretBackend::new())
        .write_text(&secret_store::SecretLocation::file(&catalog_path), contents)
        .map_err(anyhow::Error::new)
        .with_context(|| format!("failed to write {}", catalog_path.display()))?;
    Ok(catalog_path)
}

impl ExternalCatalogProvider {
    fn provider_id(self) -> ProviderId {
        match self {
            Self::Anthropic => ProviderId::Anthropic,
            Self::Copilot => ProviderId::Copilot,
            Self::Kiro => ProviderId::Kiro,
        }
    }

    fn default_model(self) -> &'static str {
        match self {
            Self::Anthropic => SUPER_ANTHROPIC_DEFAULT_MODEL,
            Self::Copilot => SUPER_COPILOT_DEFAULT_MODEL,
            Self::Kiro => SUPER_KIRO_DEFAULT_MODEL,
        }
    }

    fn default_context_window(self) -> usize {
        match self {
            Self::Anthropic => SUPER_ANTHROPIC_DEFAULT_CONTEXT_WINDOW,
            Self::Copilot => SUPER_COPILOT_DEFAULT_CONTEXT_WINDOW,
            Self::Kiro => SUPER_KIRO_DEFAULT_CONTEXT_WINDOW,
        }
    }

    fn default_auto_compact_token_limit(self) -> usize {
        match self {
            Self::Anthropic => SUPER_ANTHROPIC_DEFAULT_AUTO_COMPACT_LIMIT,
            Self::Copilot => SUPER_COPILOT_DEFAULT_AUTO_COMPACT_LIMIT,
            Self::Kiro => SUPER_KIRO_DEFAULT_AUTO_COMPACT_LIMIT,
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::profile_commands::KIRO_MODEL_CATALOG_FILE;
    use std::time::{SystemTime, UNIX_EPOCH};
    use {super::*, crate::test_support::test_temp_root};

    fn temp_codex_home(name: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        test_temp_root().join(format!("prodex-external-provider-config-{name}-{stamp}"))
    }

    #[test]
    fn external_provider_model_metadata_uses_canonical_provider_catalog() {
        for (provider, model, display) in [
            (
                ExternalCatalogProvider::Copilot,
                "GPT-6.1-SOL",
                "GPT-6.1 Sol",
            ),
            (
                ExternalCatalogProvider::Copilot,
                " GPT-6.1-SOL ",
                "GPT-6.1 Sol",
            ),
            (
                ExternalCatalogProvider::Kiro,
                "GPT-5.6-LUNA",
                "GPT-5.6 Luna",
            ),
        ] {
            let models = catalog_model::external_catalog_models(
                &temp_codex_home("metadata"),
                provider,
                model,
                100_000,
                90_000,
            )
            .unwrap();
            assert_eq!(models[0]["display_name"], display);
        }
    }

    #[test]
    fn external_provider_catalog_args_write_anthropic_catalog() {
        let codex_home = temp_codex_home("anthropic");
        let user_args = vec![
            OsString::from("-c"),
            OsString::from("model_provider=\"prodex-anthropic\""),
            OsString::from("-c"),
            OsString::from("model=\"claude-sonnet-4-6\""),
        ];
        let args = prepare_external_provider_catalog_codex_args(&codex_home, &user_args)
            .expect("Anthropic catalog should prepare");
        assert_eq!(args[0], OsString::from("-c"));
        assert!(args[1].to_string_lossy().starts_with("model_catalog_json="));

        let catalog_path = codex_home.join(EXTERNAL_MODEL_CATALOG_FILE);
        let catalog: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&catalog_path).unwrap()).unwrap();
        assert_eq!(catalog["models"][0]["slug"], "claude-sonnet-4-6");
        assert_eq!(catalog["models"][0]["supports_search_tool"], true);
        assert_eq!(catalog["models"][0]["input_modalities"][1], "image");
    }

    #[test]
    fn external_provider_catalog_resolves_registry_aliases() {
        let codex_home = temp_codex_home("copilot-alias");
        let user_args = vec![
            OsString::from("-c"),
            OsString::from("model_provider=\" GitHub_Copilot \""),
            OsString::from("-c"),
            OsString::from("model=\"gpt-6.1-sol\""),
        ];

        prepare_external_provider_catalog_codex_args(&codex_home, &user_args)
            .expect("Copilot alias should prepare a provider catalog");

        let catalog: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(codex_home.join(EXTERNAL_MODEL_CATALOG_FILE)).unwrap(),
        )
        .unwrap();
        assert_eq!(catalog["models"][0]["slug"], "gpt-6.1-sol");
    }

    #[test]
    fn external_copilot_static_catalog_reuses_latest_canonical_provider_models() {
        let models = prodex_provider_core::provider_catalog_entries_for(ProviderId::Copilot);
        let ids = models
            .iter()
            .map(|model| model.id.as_str())
            .collect::<Vec<_>>();
        for model in ["gpt-6-astra", "gpt-6.1-sol", "gpt-6-luna", "gpt-6-sol"] {
            assert!(
                ids.contains(&model),
                "missing canonical Copilot model {model}"
            );
        }
        assert!(!ids.contains(&"gpt-5.1-codex"));
        assert!(!ids.contains(&"gemini-3.1-pro-preview"));
    }

    #[test]
    fn external_provider_catalog_args_write_copilot_catalog() {
        let codex_home = temp_codex_home("copilot");
        let user_args = vec![
            OsString::from("-c"),
            OsString::from("model_provider=\"prodex-copilot\""),
            OsString::from("-c"),
            OsString::from("model=\"gpt-5.3-codex\""),
        ];

        let args = prepare_external_provider_catalog_codex_args(&codex_home, &user_args)
            .expect("Copilot catalog should prepare");
        assert_eq!(args[0], OsString::from("-c"));
        assert!(args[1].to_string_lossy().starts_with("model_catalog_json="));

        let catalog_path = codex_home.join(EXTERNAL_MODEL_CATALOG_FILE);
        let catalog: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&catalog_path).unwrap()).unwrap();
        assert_eq!(catalog["models"][0]["slug"], "gpt-5.3-codex");
        assert_eq!(catalog["models"][0]["context_window"], 272000);
        assert_eq!(catalog["models"][0]["auto_compact_token_limit"], 258400);
        assert_eq!(catalog["models"][0]["supports_search_tool"], true);
        assert_eq!(catalog["models"][0]["web_search_tool_type"], "text");
    }

    #[test]
    fn external_provider_catalog_args_use_imported_kiro_models() {
        let codex_home = temp_codex_home("kiro");
        fs::create_dir_all(&codex_home).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(&codex_home, fs::Permissions::from_mode(0o700)).unwrap();
        }
        fs::write(
            codex_home.join(KIRO_MODEL_CATALOG_FILE),
            serde_json::to_vec(&json!({
                "models": [
                    {
                        "id": "auto",
                        "name": "auto",
                        "description": "Models chosen by task",
                        "context_window_tokens": 1_000_000
                    },
                    {
                        "id": "deepseek-3.2",
                        "name": "deepseek-3.2",
                        "description": "Experimental preview of DeepSeek V3.2",
                        "context_window_tokens": 164_000
                    }
                ]
            }))
            .unwrap(),
        )
        .unwrap();
        let prodex_cli::Commands::Super(args) = prodex_cli::parse_cli_command_from([
            "prodex",
            "s",
            "--provider",
            "kiro",
            "--model",
            "auto",
        ])
        .unwrap() else {
            panic!("expected Super")
        };
        let (runtime, _) = crate::app_commands::runtime_launch::resolved_super_runtime_tool_args(
            *args, false, None,
        )
        .unwrap();
        let args = prepare_external_provider_catalog_codex_args(&codex_home, &runtime.codex_args)
            .expect("Kiro catalog should prepare");
        assert!(args[1].to_string_lossy().starts_with("model_catalog_json="));
        for key in ["model_context_window", "model_auto_compact_token_limit"] {
            assert_eq!(codex_cli_config_override_value(&args, key), None);
        }

        let catalog: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(codex_home.join(EXTERNAL_MODEL_CATALOG_FILE)).unwrap(),
        )
        .unwrap();
        assert_eq!(catalog["models"][0]["slug"], "auto");
        assert_eq!(catalog["models"][0]["context_window"], 1_000_000);
        assert_eq!(catalog["models"][1]["slug"], "deepseek-3.2");
        assert_eq!(catalog["models"][1]["context_window"], 164_000);
        assert_eq!(
            catalog["models"][1]["description"],
            "Experimental preview of DeepSeek V3.2"
        );
        let model = &catalog["models"][0];
        assert_eq!(model["input_modalities"], json!(["text"]));
        assert_eq!(model["supports_search_tool"], false);
        assert_eq!(model["supports_reasoning_summaries"], false);
        assert_eq!(model["supports_reasoning_summary_parameter"], false);
        let luna = &catalog["models"][2];
        assert_eq!(luna["slug"], "gpt-5.6-luna");
        assert_eq!(luna["default_reasoning_level"], "high");
        assert_eq!(
            luna["supported_reasoning_levels"]
                .as_array()
                .unwrap()
                .iter()
                .map(|level| level["effort"].as_str().unwrap())
                .collect::<Vec<_>>(),
            vec!["none", "low", "medium", "high", "xhigh", "max"]
        );
    }

    #[test]
    fn external_provider_catalog_args_write_full_copilot_reasoning_efforts() {
        let codex_home = temp_codex_home("copilot-efforts");
        let user_args = vec![
            OsString::from("-c"),
            OsString::from("model_provider=\"prodex-copilot\""),
            OsString::from("-c"),
            OsString::from("model=\"gpt-6.1-sol\""),
        ];

        prepare_external_provider_catalog_codex_args(&codex_home, &user_args)
            .expect("Copilot catalog should prepare");

        let catalog_path = codex_home.join(EXTERNAL_MODEL_CATALOG_FILE);
        let catalog: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&catalog_path).unwrap()).unwrap();
        assert_eq!(catalog["models"][0]["slug"], "gpt-6.1-sol");
        assert_eq!(catalog["models"][0]["context_window"], 1050000);
        assert_eq!(catalog["models"][0]["auto_compact_token_limit"], 997500);
        let efforts = catalog["models"][0]["supported_reasoning_levels"]
            .as_array()
            .expect("reasoning levels should be present")
            .iter()
            .map(|level| level["effort"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(efforts, vec!["low", "medium", "high", "xhigh", "max"]);
    }

    #[test]
    fn external_provider_catalog_args_includes_copilot_runtime_token_catalog() {
        let codex_home = temp_codex_home("copilot-dynamic");
        write_copilot_runtime_model_catalog(
            &codex_home,
            &[
                json!({
                    "id": "account/model-v1",
                    "object": "model",
                    "owned_by": "github-copilot"
                }),
                json!({
                    "id": "gpt-4o",
                    "object": "model",
                    "owned_by": "github-copilot"
                }),
            ],
        )
        .expect("dynamic Copilot catalog should write");
        let user_args = vec![
            OsString::from("-c"),
            OsString::from("model_provider=\"prodex-copilot\""),
        ];

        prepare_external_provider_catalog_codex_args(&codex_home, &user_args)
            .expect("Copilot catalog should prepare");

        let catalog_path = codex_home.join(EXTERNAL_MODEL_CATALOG_FILE);
        let catalog: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&catalog_path).unwrap()).unwrap();
        assert!(
            catalog["models"]
                .as_array()
                .unwrap()
                .iter()
                .any(|model| { model["slug"] == "account/model-v1" })
        );
        assert!(
            !catalog["models"]
                .as_array()
                .unwrap()
                .iter()
                .any(|model| { model["slug"] == "gpt-4o" })
        );
    }

    #[test]
    fn external_provider_catalog_uses_copilot_dynamic_prompt_limit_as_context_budget() {
        let codex_home = temp_codex_home("copilot-dynamic-prompt-limit");
        write_copilot_runtime_model_catalog(
            &codex_home,
            &[json!({
                "id": "gpt-5.6-account-only-model",
                "object": "model",
                "owned_by": "github-copilot",
                "capabilities": {
                    "limits": {
                        "max_context_window_tokens": 1050000,
                        "max_prompt_tokens": 333000,
                        "max_output_tokens": 128000
                    }
                }
            })],
        )
        .expect("dynamic Copilot catalog should write");
        let user_args = vec![
            OsString::from("-c"),
            OsString::from("model_provider=\"prodex-copilot\""),
            OsString::from("-c"),
            OsString::from("model=\"gpt-5.6-account-only-model\""),
        ];

        prepare_external_provider_catalog_codex_args(&codex_home, &user_args)
            .expect("Copilot catalog should prepare");

        let catalog_path = codex_home.join(EXTERNAL_MODEL_CATALOG_FILE);
        let catalog: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&catalog_path).unwrap()).unwrap();
        assert_eq!(catalog["models"][0]["slug"], "gpt-5.6-account-only-model");
        assert_eq!(catalog["models"][0]["context_window"], 333000);
        assert_eq!(catalog["models"][0]["auto_compact_token_limit"], 316350);
    }

    #[test]
    fn external_provider_catalog_args_respects_existing_catalog_override() {
        let codex_home = temp_codex_home("existing");
        let user_args = vec![
            OsString::from("-c"),
            OsString::from("model_provider=\"prodex-anthropic\""),
            OsString::from("-c"),
            OsString::from("model_catalog_json=\"/tmp/custom.json\""),
        ];

        let args = prepare_external_provider_catalog_codex_args(&codex_home, &user_args)
            .expect("existing catalog should be preserved");

        assert_eq!(args, user_args);
        assert!(!codex_home.join(EXTERNAL_MODEL_CATALOG_FILE).exists());
    }

    #[cfg(unix)]
    #[test]
    fn external_catalog_write_replaces_symlink_without_touching_target() {
        let codex_home = temp_codex_home("external-catalog-symlink");
        fs::create_dir_all(&codex_home).unwrap();
        let target = codex_home.join("target.json");
        let catalog_path = codex_home.join(EXTERNAL_MODEL_CATALOG_FILE);
        fs::write(&target, "do not touch").unwrap();
        std::os::unix::fs::symlink(&target, &catalog_path).unwrap();

        write_external_model_catalog(
            &codex_home,
            ExternalCatalogProvider::Anthropic,
            "claude-sonnet-4-6",
            100_000,
            90_000,
        )
        .unwrap();

        assert_eq!(fs::read_to_string(&target).unwrap(), "do not touch");
        assert!(
            !fs::symlink_metadata(&catalog_path)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        let _ = fs::remove_dir_all(codex_home);
    }

    #[cfg(unix)]
    #[test]
    fn copilot_runtime_catalog_write_replaces_symlink_without_touching_target() {
        let codex_home = temp_codex_home("copilot-runtime-catalog-symlink");
        fs::create_dir_all(&codex_home).unwrap();
        let target = codex_home.join("target.json");
        let catalog_path = codex_home.join(COPILOT_RUNTIME_MODEL_CATALOG_FILE);
        fs::write(&target, "do not touch").unwrap();
        std::os::unix::fs::symlink(&target, &catalog_path).unwrap();

        write_copilot_runtime_model_catalog(
            &codex_home,
            &[json!({
                "id": "gpt-5.6-account-only-model",
                "object": "model",
                "owned_by": "github-copilot"
            })],
        )
        .unwrap();

        assert_eq!(fs::read_to_string(&target).unwrap(), "do not touch");
        assert!(
            !fs::symlink_metadata(&catalog_path)
                .unwrap()
                .file_type()
                .is_symlink()
        );
        let _ = fs::remove_dir_all(codex_home);
    }

    #[test]
    fn external_provider_catalog_args_rejects_invalid_numeric_overrides() {
        for (value, message) in [
            ("", "external provider model_context_window cannot be empty"),
            (
                " 200000 ",
                "external provider model_context_window must not contain whitespace",
            ),
            (
                "not-a-number",
                "external provider model_context_window must be an unsigned integer",
            ),
            (
                "1",
                "external provider model_context_window must be greater than 1",
            ),
        ] {
            let codex_home = temp_codex_home("invalid-numeric");
            let user_args = vec![
                OsString::from("-c"),
                OsString::from("model_provider=\"prodex-anthropic\""),
                OsString::from("-c"),
                OsString::from(format!(
                    "model_context_window={}",
                    toml_string_literal(value)
                )),
            ];

            let err =
                prepare_external_provider_catalog_codex_args(&codex_home, &user_args).unwrap_err();

            assert!(err.to_string().contains(message));
            let _ = fs::remove_dir_all(codex_home);
        }
    }
}
