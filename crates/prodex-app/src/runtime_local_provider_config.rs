use crate::app_commands::runtime_launch::{
    LocalModelLookup, LocalModelMetadata, local_model_metadata,
};
use crate::runtime_catalog_config::{parse_catalog_u64, toml_string_literal};
use crate::{
    codex_cli_config_override_value, codex_effective_config_exact_value,
    codex_effective_config_value,
};
use anyhow::{Context, Result};
use prodex_cli::{
    SUPER_DEFAULT_AUTO_COMPACT_LIMIT, SUPER_DEFAULT_CONTEXT_WINDOW, SUPER_DEFAULT_LOCAL_MODEL,
    SUPER_LOCAL_PROVIDER_ID,
};
use prodex_kernel::super_provider_config::{
    RuntimeModelProviderClass, runtime_model_provider_class,
};
use prodex_provider_core::render_local_runtime_model_catalog;
use serde_json::json;
use std::ffi::OsString;
use std::path::Path;
#[cfg(test)]
use std::{fs, path::PathBuf};

const LOCAL_MODEL_CATALOG_FILE: &str = "prodex-local-model-catalog.json";

pub(crate) struct LocalModelDiscovery<'a> {
    pub cached: Option<LocalModelMetadata>,
    pub api_key: Option<&'a str>,
    pub no_proxy: bool,
}

// Resolve limits before the proxy is configured and reuse the selected entry's capabilities.
pub(crate) fn discover_local_model_limits(
    args: &mut prodex_cli::SuperArgs,
) -> Option<LocalModelMetadata> {
    let base_url = args.url.as_deref()?;
    if codex_cli_config_override_value(&args.codex_args, "model_providers.prodex-local.base_url")
        .is_some()
    {
        return None;
    }
    let model = args
        .local_model
        .as_deref()
        .unwrap_or(SUPER_DEFAULT_LOCAL_MODEL)
        .trim();
    let result = local_model_metadata(
        base_url,
        model,
        args.api_key.as_deref(),
        args.no_proxy,
        LocalModelLookup::LimitsAndImages,
    );
    let metadata = result.as_ref().ok();
    if let Some(context) = metadata.and_then(|m| m.context_window) {
        if args.local_model.is_none() {
            args.local_model = Some(SUPER_DEFAULT_LOCAL_MODEL.to_string());
        }
        let compact = u64::from(context) * 450_000 / 524_288;
        args.local_context_window = Some(context as usize);
        args.local_auto_compact_token_limit = Some(compact as usize);
        let message = format!(
            "Detected a local context window of {context} tokens. Auto-compact at {compact} tokens."
        );
        let lines = std::slice::from_ref(&message);
        let _ = crate::print_user_stderr_panel("Prodex Local", lines, lines);
    } else {
        let reason = match result
            .as_ref()
            .err()
            .and_then(|e| e.downcast_ref::<reqwest::Error>())
        {
            Some(e) if e.is_timeout() => "Local model lookup timed out",
            Some(e) if e.is_connect() => "Could not connect to the local model server",
            _ if metadata.is_some() => "No usable context window for the selected model",
            _ => "Local model lookup failed",
        };
        let warning = format!(
            "{reason}. Using defaults of {SUPER_DEFAULT_CONTEXT_WINDOW} context tokens and {SUPER_DEFAULT_AUTO_COMPACT_LIMIT} tokens for auto-compaction."
        );
        let fallback = format!("warning: {warning}");
        let _ = crate::print_user_stderr_panel("Prodex Warning", &[warning], &[fallback]);
    }
    Some(result.unwrap_or_default())
}

pub(crate) fn local_long_context_stream_idle_timeout_ms(context_window: u64) -> Option<u64> {
    // Long local prefills can take several minutes before the first SSE event.
    (context_window >= 131_072).then_some(900_000)
}

pub(crate) fn prepare_local_provider_catalog_codex_args(
    codex_home: &Path,
    user_args: &[OsString],
    discovery: Option<LocalModelDiscovery<'_>>,
) -> Result<Vec<OsString>> {
    local_provider_catalog_codex_args(codex_home, user_args, true, discovery)
}

pub(crate) fn preview_local_provider_catalog_codex_args(
    codex_home: &Path,
    user_args: &[OsString],
) -> Result<Vec<OsString>> {
    local_provider_catalog_codex_args(codex_home, user_args, false, None)
}

pub(crate) fn prepare_provider_capability_codex_args(
    codex_home: &Path,
    user_args: &[OsString],
    local_discovery: Option<LocalModelDiscovery<'_>>,
) -> Result<Vec<OsString>> {
    let args = prepare_local_provider_catalog_codex_args(codex_home, user_args, local_discovery)?;
    let args = crate::prepare_external_provider_catalog_codex_args(codex_home, &args)?;
    let args = crate::prepare_deepseek_provider_codex_args(codex_home, &args)?;
    crate::prepare_gemini_provider_codex_args(codex_home, &args)
}

fn local_provider_catalog_codex_args(
    codex_home: &Path,
    user_args: &[OsString],
    write_catalog: bool,
    discovery: Option<LocalModelDiscovery<'_>>,
) -> Result<Vec<OsString>> {
    let Some(provider) = codex_effective_config_value(codex_home, user_args, "model_provider")?
    else {
        return Ok(user_args.to_vec());
    };
    if runtime_model_provider_class(&provider)
        .expect("runtime model-provider classification should accept Rust strings")
        != Some(RuntimeModelProviderClass::Local)
    {
        return Ok(user_args.to_vec());
    }
    let mut local_args = user_args.to_vec();
    if provider == SUPER_LOCAL_PROVIDER_ID
        && let Some(override_arg) = local_codex_stream_idle_timeout_override(codex_home, user_args)?
    {
        local_args.splice(..0, ["-c".into(), override_arg]);
    }
    if codex_cli_config_override_value(user_args, "model_catalog_json").is_some() {
        return Ok(local_args);
    }

    let model = local_model_for_launch(codex_home, user_args)?;
    let context_window = local_u64_config_for_launch(
        codex_home,
        user_args,
        "model_context_window",
        SUPER_DEFAULT_CONTEXT_WINDOW as u64,
    )?;
    let auto_compact_token_limit = local_u64_config_for_launch(
        codex_home,
        user_args,
        "model_auto_compact_token_limit",
        SUPER_DEFAULT_AUTO_COMPACT_LIMIT as u64,
    )?
    .min(context_window.saturating_sub(1));
    let local_chat = prodex_kernel::json::local_model_uses_chat_completions(&model)
        .map_err(|error| anyhow::anyhow!("local model protocol selection failed: {error:?}"))?;
    if local_chat {
        let catalog =
            render_local_runtime_model_catalog(&model, context_window, auto_compact_token_limit)?;
        let supported = catalog["supported_reasoning_levels"]
            .as_array()
            .context("local model catalog has no reasoning levels")?;
        let supports = |value: &str| {
            supported
                .iter()
                .any(|level| level["effort"].as_str() == Some(value))
        };
        let explicit = codex_cli_config_override_value(user_args, "model_reasoning_effort");
        if let Some(effort) = explicit.as_deref() {
            anyhow::ensure!(
                supports(effort),
                "local model reasoning effort is unsupported; use low, medium, or xhigh"
            );
        } else {
            let inherited =
                codex_effective_config_value(codex_home, user_args, "model_reasoning_effort")?;
            let effort = inherited
                .as_deref()
                .filter(|effort| supports(effort))
                .or_else(|| catalog["default_reasoning_level"].as_str())
                .context("local model catalog has no default reasoning level")?;
            local_args.extend([
                "-c".into(),
                format!("model_reasoning_effort={}", toml_string_literal(effort)).into(),
            ]);
        }
    }
    let catalog_path = codex_home.join(LOCAL_MODEL_CATALOG_FILE);
    if write_catalog {
        let mut metadata = discovery
            .and_then(|discovery| {
                if discovery.cached.is_some() {
                    return discovery.cached;
                }
                let base_url = codex_cli_config_override_value(
                    user_args,
                    &format!("model_providers.{provider}.base_url"),
                )?;
                local_model_metadata(
                    &base_url,
                    &model,
                    discovery.api_key,
                    discovery.no_proxy,
                    LocalModelLookup::Capabilities,
                )
                .ok()
            })
            .unwrap_or_default();
        metadata.ninfer &= !local_chat;
        write_local_model_catalog(
            &catalog_path,
            &model,
            context_window,
            auto_compact_token_limit,
            metadata,
        )?;
    }

    let mut args = Vec::with_capacity(user_args.len() + 2);
    args.push(OsString::from("-c"));
    args.push(OsString::from(format!(
        "model_catalog_json={}",
        toml_string_literal(&catalog_path.to_string_lossy())
    )));
    args.extend(local_args);
    Ok(args)
}

fn local_codex_stream_idle_timeout_override(
    codex_home: &Path,
    user_args: &[OsString],
) -> Result<Option<OsString>> {
    use crate::runtime_launch::{
        runtime_launch_cli_model_context_window_tokens,
        runtime_launch_config_model_context_window_tokens_with_profile_v2,
    };
    use codex_config::{
        codex_cli_profile_v2_name, codex_config_file_toml_value, codex_profile_v2_config_path,
    };

    let key = "model_providers.prodex-local.stream_idle_timeout_ms";
    if codex_cli_config_override_value(user_args, key).is_some() {
        return Ok(None);
    }
    let profile = codex_cli_profile_v2_name(user_args);
    let context_window = match runtime_launch_cli_model_context_window_tokens(user_args) {
        Some(value) => Some(value),
        None => runtime_launch_config_model_context_window_tokens_with_profile_v2(
            codex_home,
            profile.as_deref(),
        )?,
    };
    let Some(timeout_ms) = context_window.and_then(local_long_context_stream_idle_timeout_ms)
    else {
        return Ok(None);
    };
    if let Some(profile_path) =
        profile.and_then(|name| codex_profile_v2_config_path(codex_home, &name))
        && codex_config_file_toml_value(&profile_path, key)?.is_some()
    {
        return Ok(None);
    }
    if codex_config_file_toml_value(&codex_home.join("config.toml"), key)?.is_some() {
        return Ok(None);
    }
    Ok(Some(format!("{key}={timeout_ms}").into()))
}

fn local_model_for_launch(codex_home: &Path, user_args: &[OsString]) -> Result<String> {
    Ok(
        codex_effective_config_value(codex_home, user_args, "model")?
            .map(|model| model.trim().to_string())
            .filter(|model| !model.is_empty())
            .unwrap_or_else(|| SUPER_DEFAULT_LOCAL_MODEL.to_string()),
    )
}

fn local_u64_config_for_launch(
    codex_home: &Path,
    user_args: &[OsString],
    key: &str,
    default_value: u64,
) -> Result<u64> {
    // The exact accessor preserves quoted whitespace for validation, but intentionally
    // returns only TOML strings. CLI context budgets are unquoted integer literals.
    let cli_value = codex_config::codex_cli_config_override_exact_value(user_args, key)
        .or_else(|| codex_cli_config_override_value(user_args, key));
    let value = match cli_value {
        Some(value) => Some(value),
        None => codex_effective_config_exact_value(codex_home, user_args, key)?,
    };
    let Some(value) = value else {
        return Ok(default_value);
    };
    parse_catalog_u64("local provider", key, &value)
}

fn write_local_model_catalog(
    catalog_path: &Path,
    model: &str,
    context_window: u64,
    auto_compact_token_limit: u64,
    metadata: LocalModelMetadata,
) -> Result<()> {
    if let Some(parent) = catalog_path.parent() {
        prodex_shared_codex_fs::create_codex_home_if_missing(parent)?;
    }
    let mut model =
        render_local_runtime_model_catalog(model, context_window, auto_compact_token_limit)?;
    if metadata.supports_images {
        model["input_modalities"] = json!(["text", "image"]);
    }
    if metadata.ninfer {
        model["apply_patch_tool_type"] = serde_json::Value::Null;
        model["supports_search_tool"] = json!(false);
    }
    let catalog = json!({"models": [model]});
    let contents =
        serde_json::to_string_pretty(&catalog).context("failed to serialize local catalog")?;
    secret_store::SecretManager::new(secret_store::FileSecretBackend::new())
        .write_text(&secret_store::SecretLocation::file(catalog_path), contents)
        .map_err(anyhow::Error::new)
        .with_context(|| format!("failed to write {}", catalog_path.display()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    include!("runtime_local_provider_config/catalog_tests.rs");
    include!("runtime_local_provider_config/offrail_tests.rs");

    fn temp_codex_home(name: &str) -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("prodex-local-provider-config-{name}-{stamp}"))
    }

    fn catalog_path_from_args(args: &[OsString]) -> PathBuf {
        let value = args
            .windows(2)
            .find_map(|window| {
                (window[0] == "-c").then(|| window[1].to_string_lossy().into_owned())
            })
            .and_then(|arg| arg.strip_prefix("model_catalog_json=").map(str::to_string))
            .expect("model_catalog_json override should be present");
        let document = toml::from_str::<toml::Value>(&format!("value = {value}"))
            .expect("model_catalog_json override should be valid TOML");
        PathBuf::from(
            document
                .get("value")
                .and_then(toml::Value::as_str)
                .expect("model_catalog_json override should be a string"),
        )
    }

    fn catalog_efforts(path: &Path) -> Vec<String> {
        let catalog: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(path).unwrap()).unwrap();
        catalog["models"][0]["supported_reasoning_levels"]
            .as_array()
            .expect("reasoning levels should be present")
            .iter()
            .map(|level| level["effort"].as_str().unwrap().to_string())
            .collect()
    }

    fn assert_contains_standard_efforts(efforts: &[String]) {
        for expected in ["low", "medium", "high", "xhigh"] {
            assert!(
                efforts.iter().any(|effort| effort == expected),
                "missing {expected} in {efforts:?}"
            );
        }
    }

    #[test]
    fn local_provider_catalog_args_write_tool_capable_catalog() {
        let codex_home = temp_codex_home("catalog");
        let user_args = vec![
            OsString::from("-c"),
            OsString::from("model_provider=\"prodex-local\""),
            OsString::from("-c"),
            OsString::from("model=\"local/qwen\""),
        ];

        let args = prepare_local_provider_catalog_codex_args(&codex_home, &user_args, None)
            .expect("local catalog should prepare");
        assert_eq!(args[0], OsString::from("-c"));
        assert!(args[1].to_string_lossy().starts_with("model_catalog_json="));

        let catalog_path = codex_home.join(LOCAL_MODEL_CATALOG_FILE);
        let catalog: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(&catalog_path).unwrap()).unwrap();
        assert_eq!(catalog["models"][0]["slug"], "local/qwen");
        assert_eq!(catalog["models"][0]["apply_patch_tool_type"], "freeform");
        assert_eq!(catalog["models"][0]["base_instructions"], "");
        assert_eq!(catalog["models"][0]["supports_search_tool"], true);
        let efforts = catalog["models"][0]["supported_reasoning_levels"]
            .as_array()
            .expect("reasoning levels should be present")
            .iter()
            .map(|level| level["effort"].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(efforts, vec!["low", "medium", "high", "xhigh"]);

        let _ = fs::remove_dir_all(codex_home);
    }

    #[test]
    fn provider_capability_catalogs_expose_standard_reasoning_efforts() {
        for (provider_id, model, supports_reasoning_summary_parameter) in [
            ("prodex-local", "local/qwen", false),
            ("prodex-copilot", "gpt-6.1-terra", true),
            ("prodex-anthropic", "claude-sonnet-4-6", true),
            ("prodex-deepseek", "deepseek-v4-pro", false),
            ("prodex-gemini", "gemini-2.5-pro", true),
            ("prodex-gemini", "gemini-4-argon", true),
        ] {
            let codex_home = temp_codex_home(provider_id);
            let user_args = vec![
                OsString::from("-c"),
                OsString::from(format!("model_provider=\"{provider_id}\"")),
                OsString::from("-c"),
                OsString::from(format!("model=\"{model}\"")),
            ];

            let args = prepare_provider_capability_codex_args(&codex_home, &user_args, None)
                .expect("provider catalog should prepare");
            let catalog_path = catalog_path_from_args(&args);
            let efforts = catalog_efforts(&catalog_path);
            if provider_id == "prodex-deepseek" {
                assert_eq!(efforts, ["none", "low", "high", "max"]);
            } else if model == "gemini-4-argon" {
                assert_eq!(efforts, ["low", "medium", "high"]);
            } else {
                assert_contains_standard_efforts(&efforts);
            }
            let catalog: serde_json::Value =
                serde_json::from_str(&fs::read_to_string(&catalog_path).unwrap()).unwrap();
            assert_eq!(
                catalog["models"][0]["supports_reasoning_summary_parameter"],
                supports_reasoning_summary_parameter
            );

            let _ = fs::remove_dir_all(codex_home);
        }
    }

    #[test]
    fn local_provider_catalog_args_respects_existing_catalog_override() {
        let codex_home = temp_codex_home("existing");
        let user_args = vec![
            OsString::from("-c"),
            OsString::from("model_provider=\"prodex-local\""),
            OsString::from("-c"),
            OsString::from("model_catalog_json=\"/tmp/custom.json\""),
        ];

        let args = prepare_local_provider_catalog_codex_args(&codex_home, &user_args, None)
            .expect("local catalog should prepare");

        assert_eq!(args, user_args);
        assert!(!codex_home.join(LOCAL_MODEL_CATALOG_FILE).exists());
    }

    #[cfg(unix)]
    #[test]
    fn local_catalog_write_replaces_symlink_without_touching_target() {
        let codex_home = temp_codex_home("catalog-symlink");
        fs::create_dir_all(&codex_home).unwrap();
        let target = codex_home.join("target.json");
        let catalog_path = codex_home.join(LOCAL_MODEL_CATALOG_FILE);
        fs::write(&target, "do not touch").unwrap();
        std::os::unix::fs::symlink(&target, &catalog_path).unwrap();

        write_local_model_catalog(
            &catalog_path,
            "local/qwen",
            100_000,
            90_000,
            LocalModelMetadata::default(),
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
    fn local_provider_catalog_args_rejects_invalid_numeric_overrides() {
        for (value, message) in [
            ("", "local provider model_context_window cannot be empty"),
            (
                " 128000 ",
                "local provider model_context_window must not contain whitespace",
            ),
            (
                "not-a-number",
                "local provider model_context_window must be an unsigned integer",
            ),
            (
                "1",
                "local provider model_context_window must be greater than 1",
            ),
        ] {
            let codex_home = temp_codex_home("invalid-numeric");
            let user_args = vec![
                OsString::from("-c"),
                OsString::from("model_provider=\"prodex-local\""),
                OsString::from("-c"),
                OsString::from(format!(
                    "model_context_window={}",
                    toml_string_literal(value)
                )),
            ];

            let err = prepare_local_provider_catalog_codex_args(&codex_home, &user_args, None)
                .expect_err("invalid local catalog override should fail");

            assert!(err.to_string().contains(message));
            let _ = fs::remove_dir_all(codex_home);
        }
    }
}
