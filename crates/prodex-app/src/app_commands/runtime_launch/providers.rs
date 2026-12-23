use super::{
    RuntimeLaunchRequest, RuntimeLaunchSelection, active_profile_selection_order,
    resolve_runtime_launch_profile_name, runtime_external_provider_class,
    runtime_launch_effective_gemini_thinking_budget_tokens, runtime_launch_profile_home,
};
#[path = "providers_env.rs"]
mod providers_env;
#[path = "providers_mode.rs"]
mod providers_mode;
#[path = "providers_profiles.rs"]
mod providers_profiles;
pub(super) use self::providers_env::{
    runtime_anthropic_api_keys_from_request_or_env, runtime_copilot_api_keys_from_request_or_env,
    runtime_deepseek_api_keys_from_request_or_env, runtime_deepseek_beta_base_url,
    runtime_deepseek_strict_tools_enabled, runtime_deepseek_web_search_mode,
    runtime_gemini_api_keys_from_request_or_env,
};
pub(super) use self::providers_mode::{
    local_rewrite_proxy_upstream_base_url, runtime_external_provider_rotation_summary,
    runtime_launch_model_provider_uses_local_rewrite, runtime_local_rewrite_model_provider_id,
    runtime_provider_mode_uses_single_api_key,
};
pub(super) use self::providers_profiles::{
    resolve_anthropic_runtime_launch_profile_name, resolve_copilot_runtime_launch_profile_name,
    resolve_gemini_runtime_launch_profile_name, resolve_kiro_runtime_launch_profile_name,
    runtime_anthropic_oauth_profiles_for_provider, runtime_copilot_profiles_for_provider,
    runtime_external_provider_matches_profile, runtime_external_provider_oauth_profile_count,
    runtime_gemini_oauth_profiles_for_provider, runtime_kiro_profile_for_provider,
};
use crate::{
    AppState, ChildProcessPlan, ProfileProvider, RuntimeAnthropicProviderAuth,
    RuntimeCopilotProviderAuth, RuntimeGeminiProviderAuth, RuntimeLocalRewriteProviderOptions,
    SuperExternalProvider, remove_provider_secret_env,
};
use anyhow::{Context, Result, bail};
use prodex_kernel::super_provider_config::RuntimeExternalProviderClass;
use reqwest::blocking::{Client, RequestBuilder};
use serde_json::Value;
use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

#[derive(Clone, Copy, Default)]
pub(crate) struct LocalModelMetadata {
    pub supports_images: bool,
    pub ninfer: bool,
    pub context_window: Option<u32>,
}

pub(crate) enum LocalModelLookup {
    LimitsAndImages,
    Capabilities,
}

pub(crate) fn local_model_metadata(
    base_url: &str,
    model: &str,
    api_key: Option<&str>,
    no_proxy: bool,
    lookup: LocalModelLookup,
) -> Result<LocalModelMetadata> {
    let url = crate::quota_support::openai_compatible_models_url(base_url)?;
    let keys = providers_env::runtime_local_api_keys_from_request_or_env(api_key)?;
    let catalog = fetch_model_metadata(no_proxy, lookup, |client| {
        let mut request = client.get(&url).header("accept", "application/json");
        if let Some(key) = keys.first() {
            request = request.bearer_auth(key);
        }
        request
    })?;
    let Some(model) = catalog_entry(&catalog, model) else {
        return Ok(LocalModelMetadata::default());
    };
    let supports_images = model["modalities"]["vision"].as_bool().unwrap_or_else(|| {
        ["/architecture/input_modalities", "/input_modalities"]
            .iter()
            .filter_map(|field| model.pointer(field).and_then(Value::as_array))
            .flatten()
            .any(|modality| modality.as_str() == Some("image"))
    });
    Ok(LocalModelMetadata {
        supports_images,
        ninfer: model["owned_by"].as_str() == Some("ninfer"),
        context_window: model_context_window(model),
    })
}

fn catalog_entry<'a>(catalog: &'a Value, model: &str) -> Option<&'a Value> {
    catalog["data"]
        .as_array()?
        .iter()
        .find(|entry| entry["id"].as_str() == Some(model))
}

fn model_context_window(model: &Value) -> Option<u32> {
    [
        "/max_prompt_tokens",
        "/capabilities/limits/max_prompt_tokens",
        "/context_window",
        "/context_length",
        "/max_model_len",
        "/meta/n_ctx",
        "/context_window_tokens",
        "/max_input_tokens",
        "/inputTokenLimit",
        "/capabilities/limits/max_context_window_tokens",
    ]
    .iter()
    .find_map(|field| {
        u32::try_from(model.pointer(field)?.as_u64()?)
            .ok()
            .filter(|&tokens| tokens > 2)
    })
}

pub(super) fn automatic_model_limits(args: &[OsString], dry_run: bool) -> bool {
    !dry_run
        && !prodex_runtime_launch::prodex_dry_run_requested(args)
        && [
            "model_catalog_json",
            "model_context_window",
            "model_auto_compact_token_limit",
        ]
        .iter()
        .all(|key| crate::codex_cli_config_override_value(args, key).is_none())
}

pub(super) fn apply_provider_limits(
    provider: SuperExternalProvider,
    base_url: &str,
    args: &mut Vec<OsString>,
    api_key: Option<&str>,
    no_proxy: bool,
) {
    let model = crate::codex_cli_config_override_value(args, "model");
    let limits = match provider {
        // Managed accounts supply their budgets when the profile catalog is loaded.
        SuperExternalProvider::Kiro => None,
        SuperExternalProvider::Copilot
            if matches!(
                runtime_copilot_api_keys_from_request_or_env(api_key),
                Ok(None)
            ) =>
        {
            None
        }
        _ => {
            let Some(pair) =
                provider_model_limits(provider, base_url, model.as_deref(), api_key, no_proxy)
            else {
                return;
            };
            Some(pair)
        }
    };
    for key in ["model_context_window", "model_auto_compact_token_limit"] {
        super::remove_first_codex_config_override_pair(args, key);
    }
    if let Some((context, compact)) = limits {
        args.splice(
            ..0,
            [
                "-c".into(),
                format!("model_context_window={context}").into(),
                "-c".into(),
                format!("model_auto_compact_token_limit={compact}").into(),
            ],
        );
    }
}

fn provider_model_limits(
    provider: SuperExternalProvider,
    base_url: &str,
    selected_model: Option<&str>,
    api_key: Option<&str>,
    no_proxy: bool,
) -> Option<(usize, usize)> {
    use SuperExternalProvider::*;
    let metadata = prodex_provider_core::provider_runtime_metadata(provider.provider_id())?;
    let model = selected_model.unwrap_or(metadata.default_model);
    let mut url = crate::validate_credential_free_http_url(base_url, "provider URL").ok()?;
    let keys = match provider {
        Anthropic => runtime_anthropic_api_keys_from_request_or_env(api_key),
        Copilot => runtime_copilot_api_keys_from_request_or_env(api_key),
        DeepSeek => runtime_deepseek_api_keys_from_request_or_env(api_key),
        Gemini => runtime_gemini_api_keys_from_request_or_env(api_key),
        Kiro => return None,
        OpenCode => {
            if base_url != provider.default_base_url() {
                return None;
            }
            let key = api_key
                .map(str::to_owned)
                .or_else(|| std::env::var(crate::runtime_opencode_auth::OPENCODE_API_KEY).ok())?;
            if key.is_empty() || !key.bytes().all(|byte| byte.is_ascii_graphic()) {
                return None;
            }
            Ok(Some(vec![key]))
        }
    }
    .ok()??;
    let key = keys.first()?;
    let model = if provider == Gemini {
        model.strip_prefix("models/").unwrap_or(model)
    } else {
        model
    };
    if matches!(model, "" | "." | "..") {
        return None;
    }
    url.path_segments_mut().ok()?.pop_if_empty().push("models");
    if matches!(provider, Anthropic | Gemini) {
        url.path_segments_mut().ok()?.push(model);
    }
    let catalog = fetch_model_metadata(no_proxy, LocalModelLookup::LimitsAndImages, |client| {
        let request = client.get(url.clone()).header("accept", "application/json");
        match provider {
            Anthropic => request
                .header("x-api-key", key)
                .header("anthropic-version", "2023-06-01"),
            Gemini => request.header("x-goog-api-key", key),
            Copilot => crate::profile_commands::copilot_models_request(client, url.as_str(), key),
            _ => request.bearer_auth(key),
        }
    })
    .ok()?;
    let entry = match provider {
        Anthropic if catalog["id"].as_str() == Some(model) => &catalog,
        Gemini if catalog["name"].as_str()?.strip_prefix("models/")? == model => &catalog,
        _ => catalog_entry(&catalog, model)?,
    };
    let context = model_context_window(entry)?;
    let compact = u64::from(context) * metadata.default_auto_compact_token_limit as u64
        / metadata.default_context_window as u64;
    Some((context as usize, compact as usize))
}

pub(super) fn resume_provider_codex_args(
    provider: SuperExternalProvider,
    base_url: &str,
    args: &[OsString],
    no_proxy: bool,
    dry_run: bool,
) -> Vec<OsString> {
    let model = super::runtime_launch_cli_model(args)
        .or_else(|| crate::codex_cli_config_override_value(args, "model"));
    let mut generated =
        super::super_external_provider_codex_args(provider, base_url, model.as_deref(), None, None);
    if automatic_model_limits(args, dry_run) {
        apply_provider_limits(provider, base_url, &mut generated, None, no_proxy);
    }
    generated
}

fn fetch_model_metadata(
    no_proxy: bool,
    lookup: LocalModelLookup,
    request: impl Fn(&Client) -> RequestBuilder,
) -> Result<Value> {
    let tls = crate::proxy_config::UpstreamTlsConfig::from_process()?;
    let (connect, timeout) = match lookup {
        LocalModelLookup::LimitsAndImages => (10, 15),
        LocalModelLookup::Capabilities => (2, 3),
    };
    let mut builder = reqwest::blocking::Client::builder()
        .connect_timeout(Duration::from_secs(connect))
        .timeout(Duration::from_secs(timeout))
        .redirect(reqwest::redirect::Policy::none())
        .tls_certs_merge(tls.http_certificates());
    if no_proxy {
        builder = builder.no_proxy();
    }
    let client = builder.build()?;
    let fetch = || {
        let response = request(&client).send()?;
        if !response.status().is_success() {
            if !response
                .headers()
                .contains_key(reqwest::header::RETRY_AFTER)
            {
                response.error_for_status_ref()?;
            }
            bail!("model lookup returned HTTP {}", response.status().as_u16());
        }
        crate::runtime_proxy::read_blocking_response_body_with_limit(
            response,
            1024 * 1024,
            "failed to read model metadata",
        )
    };
    let body = match fetch() {
        Err(error)
            if matches!(lookup, LocalModelLookup::LimitsAndImages)
                && retryable_model_lookup(&error) =>
        {
            std::thread::sleep(Duration::from_millis(250));
            fetch()?
        }
        result => result?,
    };
    Ok(serde_json::from_slice(&body)?)
}

fn retryable_model_lookup(error: &anyhow::Error) -> bool {
    // Blocking body reads wrap reqwest errors in io::Error.
    let request = error.downcast_ref::<reqwest::Error>().or_else(|| {
        error
            .downcast_ref::<std::io::Error>()?
            .get_ref()?
            .downcast_ref()
    });
    request.is_some_and(|e| {
        e.is_timeout()
            || e.is_connect()
            || e.is_request()
            || e.is_body()
            || matches!(e.status().map(|s| s.as_u16()), Some(408 | 500 | 502..=504))
    })
}

pub(super) fn isolate_auto_external_provider_child_env(
    provider: Option<SuperExternalProvider>,
    child: &mut ChildProcessPlan,
) {
    if provider.is_some() {
        remove_provider_secret_env(child);
    }
}

pub(super) fn runtime_launch_should_use_profileless_gemini(
    state: &AppState,
    gemini_external_provider: bool,
    external_provider_api_key: Option<&str>,
) -> bool {
    gemini_external_provider
        && runtime_gemini_api_keys_from_request_or_env(external_provider_api_key)
            .ok()
            .flatten()
            .is_some()
        && !state
            .profiles
            .values()
            .any(|profile| profile.provider.supports_codex_runtime())
        && !state
            .profiles
            .values()
            .any(|profile| matches!(profile.provider, ProfileProvider::Gemini { .. }))
}

pub(super) fn runtime_launch_should_use_profileless_external_provider(
    state: &AppState,
    external_provider: Option<&str>,
    external_provider_api_key: Option<&str>,
) -> bool {
    let Some(provider) = external_provider else {
        return false;
    };
    if !runtime_provider_mode_uses_single_api_key(Some(provider), external_provider_api_key) {
        return false;
    }
    !state
        .profiles
        .values()
        .any(|profile| profile.provider.supports_codex_runtime())
}

pub(super) fn runtime_launch_profile_home_for_external_provider(
    state: &AppState,
    profile_name: &str,
    external_provider: Option<&str>,
) -> Result<PathBuf> {
    if matches!(
        external_provider.and_then(runtime_external_provider_class),
        Some(
            RuntimeExternalProviderClass::Gemini
                | RuntimeExternalProviderClass::GeminiOauth
                | RuntimeExternalProviderClass::Copilot
                | RuntimeExternalProviderClass::Anthropic
                | RuntimeExternalProviderClass::Kiro
        )
    ) {
        let profile = state
            .profiles
            .get(profile_name)
            .with_context(|| format!("profile '{}' is missing", profile_name))?;
        if matches!(
            profile.provider,
            ProfileProvider::Gemini { .. }
                | ProfileProvider::Copilot { .. }
                | ProfileProvider::Kiro { .. }
                | ProfileProvider::Anthropic { .. }
                | ProfileProvider::Agy { .. }
        ) || profile.provider.supports_codex_runtime()
        {
            return Ok(profile.codex_home.clone());
        }
    }
    runtime_launch_profile_home(state, profile_name)
}

pub(super) fn runtime_local_rewrite_provider_options(
    state: &AppState,
    selection: &RuntimeLaunchSelection,
    request: &RuntimeLaunchRequest<'_>,
) -> Result<RuntimeLocalRewriteProviderOptions> {
    match request.external_provider {
        Some(provider)
            if runtime_external_provider_class(provider)
                == Some(RuntimeExternalProviderClass::Anthropic) =>
        {
            runtime_local_rewrite_anthropic_options(state, selection, request)
        }
        Some(provider)
            if runtime_external_provider_class(provider)
                == Some(RuntimeExternalProviderClass::Copilot) =>
        {
            runtime_local_rewrite_copilot_options(state, selection, request)
        }
        Some(provider)
            if runtime_external_provider_class(provider)
                == Some(RuntimeExternalProviderClass::DeepSeek) =>
        {
            runtime_local_rewrite_deepseek_options(selection, request)
        }
        Some(provider)
            if matches!(
                runtime_external_provider_class(provider),
                Some(
                    RuntimeExternalProviderClass::Gemini
                        | RuntimeExternalProviderClass::GeminiOauth
                )
            ) =>
        {
            runtime_local_rewrite_gemini_options(state, selection, request, provider)
        }
        Some(provider)
            if runtime_external_provider_class(provider)
                == Some(RuntimeExternalProviderClass::Kiro) =>
        {
            let auth = runtime_kiro_profile_for_provider(state, selection)?;
            Ok(RuntimeLocalRewriteProviderOptions::Kiro { auth })
        }
        Some(provider) => bail!("unsupported external provider '{provider}'"),
        None => {
            let local =
                request.model_provider_override == Some(prodex_cli::SUPER_LOCAL_PROVIDER_ID);
            let api_keys = if local {
                providers_env::runtime_local_api_keys_from_request_or_env(
                    request.external_provider_api_key,
                )?
            } else {
                Vec::new()
            };
            Ok(RuntimeLocalRewriteProviderOptions::OpenAiResponses { local, api_keys })
        }
    }
}

fn runtime_local_rewrite_anthropic_options(
    state: &AppState,
    selection: &RuntimeLaunchSelection,
    request: &RuntimeLaunchRequest<'_>,
) -> Result<RuntimeLocalRewriteProviderOptions> {
    if let Some(api_keys) =
        runtime_anthropic_api_keys_from_request_or_env(request.external_provider_api_key)?
    {
        return Ok(RuntimeLocalRewriteProviderOptions::Anthropic {
            auth: RuntimeAnthropicProviderAuth::ApiKeys { api_keys },
        });
    }
    if selection.profileless_local_home {
        bail!(
            "Anthropic provider requires Claude sign-in from `prodex login --with-claude`, or --api-key / ANTHROPIC_API_KEY(S)"
        );
    }
    let profiles = runtime_anthropic_oauth_profiles_for_provider(state, selection, request)?;
    Ok(RuntimeLocalRewriteProviderOptions::Anthropic {
        auth: RuntimeAnthropicProviderAuth::OAuthProfiles { profiles },
    })
}

fn runtime_local_rewrite_copilot_options(
    state: &AppState,
    selection: &RuntimeLaunchSelection,
    request: &RuntimeLaunchRequest<'_>,
) -> Result<RuntimeLocalRewriteProviderOptions> {
    if let Some(api_keys) =
        runtime_copilot_api_keys_from_request_or_env(request.external_provider_api_key)?
    {
        return Ok(RuntimeLocalRewriteProviderOptions::Copilot {
            auth: RuntimeCopilotProviderAuth::ApiKeys { api_keys },
        });
    }
    if selection.profileless_local_home {
        bail!(
            "Copilot provider requires `prodex profile import copilot`, or --api-key / GITHUB_COPILOT_API_KEY(S)"
        );
    }
    let profiles = runtime_copilot_profiles_for_provider(state, selection, request)?;
    Ok(RuntimeLocalRewriteProviderOptions::Copilot {
        auth: RuntimeCopilotProviderAuth::Profiles { profiles },
    })
}

fn runtime_local_rewrite_deepseek_options(
    selection: &RuntimeLaunchSelection,
    request: &RuntimeLaunchRequest<'_>,
) -> Result<RuntimeLocalRewriteProviderOptions> {
    let api_keys = runtime_deepseek_api_keys_from_request_or_env(
        request.external_provider_api_key,
    )?
    .context("DeepSeek provider requires --api-key or DEEPSEEK_API_KEY(S) in the environment")?;
    Ok(RuntimeLocalRewriteProviderOptions::DeepSeek {
        api_keys,
        strict_tools: runtime_deepseek_strict_tools_enabled(&selection.codex_home)?,
        beta_base_url: runtime_deepseek_beta_base_url(&selection.codex_home)?,
        web_search_mode: runtime_deepseek_web_search_mode(&selection.codex_home)?,
    })
}

fn runtime_local_rewrite_gemini_options(
    state: &AppState,
    selection: &RuntimeLaunchSelection,
    request: &RuntimeLaunchRequest<'_>,
    provider: &str,
) -> Result<RuntimeLocalRewriteProviderOptions> {
    let thinking_budget_tokens =
        runtime_launch_effective_gemini_thinking_budget_tokens(request, selection);
    if runtime_external_provider_class(provider) != Some(RuntimeExternalProviderClass::GeminiOauth)
        && let Some(api_keys) =
            runtime_gemini_api_keys_from_request_or_env(request.external_provider_api_key)?
    {
        return Ok(RuntimeLocalRewriteProviderOptions::Gemini {
            auth: RuntimeGeminiProviderAuth::ApiKeys { api_keys },
            thinking_budget_tokens,
        });
    }
    if selection.profileless_local_home {
        bail!(
            "Codex-fronted Gemini requires --api-key / GEMINI_API_KEY(S) / GOOGLE_API_KEY(S); Google Gemini OAuth profiles are disabled. Use `prodex s gemini` with API-key authentication; native Gemini CLI / Vertex AI compatibility is retired"
        );
    }
    let profiles = runtime_gemini_oauth_profiles_for_provider(state, selection, request)?;
    Ok(RuntimeLocalRewriteProviderOptions::Gemini {
        auth: RuntimeGeminiProviderAuth::OAuthProfiles { profiles },
        thinking_budget_tokens,
    })
}
