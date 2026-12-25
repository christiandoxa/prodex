use super::*;
use crate::app_state::{
    RegisteredAppState, load_app_state_registry_read_only, load_registered_app_state_and_repair,
};
use crate::runtime_launch::emit_runtime_timing as emit_timing;
mod command_server;
mod gateway;
pub(crate) mod goal_resume;
mod preflight;
mod provider_names;
mod providers;
mod resume_provider;
pub(crate) mod resume_repair;
mod run_command_strategy;
mod selection;
mod session_delete;
mod usage_limit_recovery;
pub(crate) use command_server::handle_run;
use gateway::GatewayProviderLaunch;
pub(crate) use gateway::prepare_gateway_runtime;
use goal_resume::*;
pub(crate) use providers::{LocalModelLookup, LocalModelMetadata, local_model_metadata};
pub(super) use resume_provider::runtime_resume_provider_from_codex_args;
use resume_provider::*;
pub(crate) use resume_provider::{
    RuntimeResumeSessionSettings, runtime_resume_session_settings_from_codex_args,
};
use run_command_strategy::RunCommandStrategy;
use selection::RuntimeLaunchSelection;
pub(crate) use selection::resolve_runtime_launch_profile_name;
use session_delete::{cleanup_codex_deleted_session_binding, resolve_codex_delete_session_id};
pub(crate) use session_delete::{
    clear_codex_session_binding, maintain_shared_codex_session_after_child_exit,
    maintain_shared_codex_sessions_after_child_exit,
};
use std::{borrow::Cow, path::Path, time::Instant};
pub(crate) use usage_limit_recovery::allocate_runtime_session_marker;

pub(crate) fn attach_session_marker(
    plan: crate::RuntimeLaunchPlan,
    marker: std::path::PathBuf,
) -> crate::RuntimeLaunchPlan {
    plan.with_cleanup_path(marker.clone())
        .with_cleanup_path(usage_limit_recovery::runtime_goal_session_offset_path(
            &marker,
        ))
        .with_cleanup_path(crate::runtime_store::json_lock_file_path(&marker))
        .with_saved_session_marker(marker)
}
#[cfg(test)]
pub(crate) use usage_limit_recovery::runtime_goal_monitor_dir;
pub(crate) use usage_limit_recovery::{
    GoalResumeRelaunchPlan, GoalUsageLimitMonitor, RUNTIME_SESSION_CONTINUATION_PROMPT,
    RuntimeUsageLimitResumeOptions, next_observed_runtime_recovery_plan,
    next_runtime_usage_limit_plan, plan_runtime_usage_limit_relaunch,
    prepare_goal_usage_limit_monitor, runtime_exit_status_is_cancelled,
    runtime_session_recovery_message, runtime_session_recovery_wait_message,
    wait_for_runtime_recovery_round,
};
use {preflight::*, provider_names::*, providers::*, resume_repair::*};
pub(crate) fn resolved_super_runtime_tool_args(
    mut args: SuperArgs,
    presidio: bool,
    selected_model: Option<String>,
) -> Result<(RuntimeToolArgs, Option<LocalModelMetadata>)> {
    let normalized = prodex_runtime_launch::normalize_run_codex_args(&args.codex_args);
    let is_resume = prodex_runtime_launch::codex_resume_requested(&normalized);
    let effort_is_explicit =
        codex_cli_config_override_value(&args.codex_args, "model_reasoning_effort").is_some();
    let session_settings = is_resume
        .then(|| runtime_resume_session_settings_from_codex_args(&normalized))
        .flatten();
    let opencode = args.provider == Some(SuperExternalProvider::OpenCode);
    if opencode {
        anyhow::ensure!(
            args.base_url.is_none(),
            "OpenCode Go uses a fixed upstream URL"
        );
    }
    let cli_model = runtime_launch_cli_model(&args.codex_args)
        .or_else(|| codex_cli_config_override_value(&args.codex_args, "model"));
    if args.url.is_some() || args.provider.is_some() {
        args.local_model = cli_model
            .clone()
            .or(args.local_model)
            .or_else(|| session_settings.as_ref().and_then(|s| s.model.clone()))
            .or(selected_model);
    }
    let auto_limits = args.local_context_window.is_none()
        && args.local_auto_compact_token_limit.is_none()
        && automatic_model_limits(&args.codex_args, args.dry_run);
    let local_metadata = auto_limits
        .then(|| discover_local_model_limits(&mut args))
        .flatten();
    let model_is_explicit = args.local_model.is_some() || cli_model.is_some();
    warn_local_compaction_headroom(&args);
    let mut runtime_args = args.into_runtime_tool_args_with_presidio(presidio)?;
    if auto_limits && let Some(provider) = runtime_args.external_provider {
        apply_provider_limits(
            provider,
            runtime_args
                .base_url
                .as_deref()
                .unwrap_or_else(|| provider.default_base_url()),
            &mut runtime_args.codex_args,
            runtime_args.external_provider_api_key.as_deref(),
            runtime_args.no_proxy,
        );
    }
    if !model_is_explicit
        && (!opencode
            || session_settings
                .as_ref()
                .is_some_and(|settings| settings.model.is_some()))
    {
        remove_first_codex_config_override_pair(&mut runtime_args.codex_args, "model");
    }
    remove_resume_generated_effort_override(
        &mut runtime_args.codex_args,
        is_resume,
        effort_is_explicit,
    );
    restore_resume_session_settings(
        &mut runtime_args.codex_args,
        session_settings.as_ref(),
        model_is_explicit,
        effort_is_explicit,
    );
    if opencode {
        let dry_run = runtime_args.dry_run || prodex_dry_run_requested(&runtime_args.codex_args);
        crate::runtime_opencode_auth::configure_opencode_codex_args(
            &mut runtime_args.codex_args,
            runtime_args.external_provider_api_key.as_deref(),
            dry_run,
        )?;
    }
    Ok((runtime_args, local_metadata))
}

pub(crate) fn resolve_super_dry_run_main_agent(args: &mut SuperArgs) -> Result<()> {
    let session_provider = runtime_resume_provider_from_codex_args(&args.codex_args)?;
    super::super_config::resolve_super_main_agent_with_prompt(
        args,
        false,
        session_provider,
        |_, _| bail!("Super provider prompt is unavailable during dry-run"),
        super::SuperPromptOrder::PresidioFirst,
    )
    .map(|_| ())
}
pub(crate) fn restore_resume_session_settings(
    codex_args: &mut Vec<OsString>,
    settings: Option<&RuntimeResumeSessionSettings>,
    model_is_explicit: bool,
    effort_is_explicit: bool,
) {
    let Some(settings) = settings else {
        return;
    };
    for (key, value, is_explicit) in [
        ("model", settings.model.as_deref(), model_is_explicit),
        (
            "model_reasoning_effort",
            settings.reasoning_effort.as_deref(),
            effort_is_explicit,
        ),
    ] {
        if is_explicit {
            continue;
        }
        let Some(value) = value else {
            continue;
        };
        codex_args.splice(
            0..0,
            [
                OsString::from("-c"),
                OsString::from(format!(
                    "{key}={}",
                    crate::runtime_catalog_config::toml_string_literal(value)
                )),
            ],
        );
    }
}
pub(crate) fn remove_first_codex_config_override_pair(args: &mut Vec<OsString>, key: &str) -> bool {
    codex_config::remove_codex_config_overrides(
        args,
        key,
        codex_config::ConfigOverrideRemoval::FirstPair,
    )
}
struct RuntimeLaunchPreparationBuilder<'a> {
    request: RuntimeLaunchRequest<'a>,
    paths: AppPaths,
    profile_state: RegisteredAppState,
    selection: RuntimeLaunchSelection,
}
impl<'a> RuntimeLaunchPreparationBuilder<'a> {
    fn from_request(
        request: RuntimeLaunchRequest<'a>,
        gateway_provider: Option<GatewayProviderLaunch<'_>>,
    ) -> Result<Self> {
        let profile_started = Instant::now();
        let paths = AppPaths::discover()?;
        let mut profile_state = load_registered_app_state_and_repair(&paths)?;
        let selection = match gateway_provider {
            Some(gateway_provider) => {
                gateway_provider.select(&paths, &profile_state.state, &request)?
            }
            None => select_runtime_launch_profile(&paths, &mut profile_state, &request)?,
        };
        let update = if !selection.profileless_local_home
            && !selection.explicit_profile_requested
            && selection.non_openai_model_provider.is_none()
            && profile_state.state.active_profile.as_deref()
                != Some(selection.selected_profile_name.as_str())
        {
            RuntimeLaunchProfileUpdate::RecordRunAndActivateIfUnchanged
        } else {
            RuntimeLaunchProfileUpdate::RecordRun
        };
        emit_timing("startup.profile_resolution_ms", profile_started);
        record_runtime_launch_profile_selection(&paths, &mut profile_state, &selection, update)?;

        Ok(Self {
            request,
            paths,
            profile_state,
            selection,
        })
    }
    fn build(self) -> Result<PreparedRuntimeLaunch> {
        self.build_with_proxy_listen(true, None, None)
    }
    fn build_with_terminal_output(
        mut self,
        terminal_output: bool,
    ) -> Result<PreparedRuntimeLaunch> {
        record_runtime_launch_profile_selection(
            &self.paths,
            &mut self.profile_state,
            &self.selection,
            RuntimeLaunchProfileUpdate::RecordRun,
        )?;
        self.build_with_proxy_listen(terminal_output, None, None)
    }
    fn build_with_proxy_listen(
        self,
        terminal_output: bool,
        listen_addr: Option<SocketAddr>,
        gateway_provider: Option<GatewayProviderLaunch<'_>>,
    ) -> Result<PreparedRuntimeLaunch> {
        if !self.selection.profileless_local_home {
            let profile_name = &self.selection.selected_profile_name;
            let registry = load_app_state_registry_read_only(&self.paths)?;
            anyhow::ensure!(
                registry.as_ref().is_some_and(|current| self
                    .profile_state
                    .matches_profile(profile_name, current)),
                "profile '{profile_name}' was removed or changed during runtime launch preparation"
            );
        }
        if terminal_output {
            self.handle_non_openai_model_provider()?;
        }

        if self.selection.profileless_local_home {
            create_codex_home_if_missing(&self.selection.codex_home)?;
        }

        let managed = self.selected_profile_is_managed()?;
        if managed {
            ensure_managed_runtime_launch_home_under_root(&self.paths, &self.selection.codex_home)?;
            // ponytail: runtime launch only prepares links; full maintenance is explicit.
            let shared_fs_started = Instant::now();
            if self
                .profile_state
                .state
                .profiles
                .get(&self.selection.selected_profile_name)
                .is_some_and(|profile| {
                    matches!(&profile.provider, ProfileProvider::Anthropic { .. })
                })
            {
                prepare_managed_codex_home_for_runtime_launch_with_local_credentials(
                    &self.paths,
                    &self.selection.codex_home,
                )?;
            } else {
                prepare_managed_codex_home_for_runtime_launch(
                    &self.paths,
                    &self.selection.codex_home,
                )?;
            }
            emit_timing("startup.managed_home_prepare_ms", shared_fs_started);
            emit_timing("startup.shared_fs_prepare_ms", shared_fs_started);
        }

        let proxy_started = Instant::now();
        let runtime_proxy = RuntimeProxyStartupFactory::build_with_listen(
            &self.paths,
            &self.profile_state,
            &self.selection,
            &self.request,
            listen_addr,
            gateway_provider,
        )?;
        emit_timing("startup.runtime_proxy_prepare_ms", proxy_started);

        let RuntimeLaunchPreparationBuilder {
            paths, selection, ..
        } = self;
        Ok(PreparedRuntimeLaunch {
            selected_profile: (!selection.profileless_local_home)
                .then_some(selection.selected_profile_name),
            paths,
            codex_home: selection.codex_home,
            managed,
            runtime_proxy,
        })
    }
    fn handle_non_openai_model_provider(&self) -> Result<()> {
        let Some(setting) = self.selection.non_openai_model_provider.as_ref() else {
            return Ok(());
        };

        if self.request.force_runtime_proxy {
            bail!(
                "profile '{}' uses model_provider '{}' from {}. `prodex claude` requires the default OpenAI/Codex provider.",
                self.selection.selected_profile_name,
                setting.provider_id,
                setting.source.display_name(),
            );
        }

        if local_rewrite_proxy_upstream_base_url(&self.selection, &self.request)?.is_some() {
            if let Some(provider) = self.request.external_provider {
                let rotation = if runtime_external_provider_has_rotation_summary(provider) {
                    runtime_external_provider_rotation_summary(
                        &self.profile_state.state,
                        &self.selection.selected_profile_name,
                        provider,
                        self.request.external_provider_api_key,
                        self.request.allow_auto_rotate,
                    )
                } else {
                    "Quota preflight and account rotation stay disabled.".to_string()
                };
                print_stderr_panel(
                    "Runtime Provider",
                    &[format!(
                        "Using provider '{provider}' through the local compatibility proxy. Smart Context rewrites require a proven tokenizer. {rotation}",
                    )],
                )?;
            } else {
                print_stderr_panel(
                    "Runtime Provider",
                    &["Using prodex-local through the local compatibility proxy. Smart Context rewrites require a proven tokenizer. Quota preflight and account rotation stay disabled.".to_string()],
                )?;
            }
            return Ok(());
        }

        print_stderr_panel(
            "Runtime Provider",
            &[format_runtime_provider_direct_launch_message(
                setting.provider_id.as_str(),
                setting.source.display_name(),
            )],
        )?;
        Ok(())
    }
    fn selected_profile_is_managed(&self) -> Result<bool> {
        if self.selection.profileless_local_home {
            return Ok(false);
        }

        Ok(self
            .profile_state
            .state
            .profiles
            .get(&self.selection.selected_profile_name)
            .with_context(|| {
                format!(
                    "profile '{}' is missing",
                    self.selection.selected_profile_name
                )
            })?
            .managed)
    }
}

fn ensure_managed_runtime_launch_home_under_root(
    paths: &AppPaths,
    codex_home: &Path,
) -> Result<()> {
    prodex_shared_codex_fs::ensure_managed_profiles_root(paths)?;
    if !prodex_core::path_is_strictly_under_root(&paths.managed_profiles_root, codex_home) {
        bail!(
            "managed profile home {} is outside {}",
            codex_home.display(),
            paths.managed_profiles_root.display()
        );
    }
    Ok(())
}

struct RuntimeProxyStartupFactory;

impl RuntimeProxyStartupFactory {
    fn build_with_listen(
        paths: &AppPaths,
        profile_state: &RegisteredAppState,
        selection: &RuntimeLaunchSelection,
        request: &RuntimeLaunchRequest<'_>,
        listen_addr: Option<SocketAddr>,
        gateway_provider: Option<GatewayProviderLaunch<'_>>,
    ) -> Result<Option<RuntimeProxyEndpoint>> {
        if request.smart_context_enabled {
            // Initialize only the selected model's proven tokenizer before any
            // request deadline starts. Cold encoder setup is not per-turn work.
            let model = match request.requested_model.as_deref() {
                Some(model) => Some(model.to_owned()),
                None => crate::codex_config_value_with_profile_v2(
                    &selection.codex_home,
                    "model",
                    request.profile_v2_name,
                )?,
            };
            let model = runtime_proxy_crate::smart_context_normalized_model_name(model.as_deref());
            runtime_proxy_crate::smart_context_count_serialized_request(b"", model.as_deref());
        }
        let local_upstream_base_url = match gateway_provider {
            Some(gateway_provider) => Some(gateway_provider.upstream_base_url.to_owned()),
            None => local_rewrite_proxy_upstream_base_url(selection, request)?,
        };
        if let Some(local_upstream_base_url) = local_upstream_base_url {
            return Ok(Some(start_local_rewrite_proxy_endpoint(
                paths,
                profile_state,
                selection,
                request,
                local_upstream_base_url,
                listen_addr,
            )?));
        }

        if selection.non_openai_model_provider.is_some() {
            return Ok(None);
        }

        let runtime_upstream_base_url = quota_base_url(request.base_url)?;
        let force_http_responses =
            RuntimeConfig::from_env_policy_and_cli(paths)?.force_http_response_transport();
        let proxy_required = request.force_runtime_proxy || force_http_responses;
        let fixed = !request.allow_auto_rotate;
        let rewrites_requests = request.presidio_redaction_enabled || request.smart_context_enabled;
        if rewrites_requests || (proxy_required && fixed) {
            return Ok(Some(start_runtime_proxy_endpoint(
                paths,
                profile_state,
                selection,
                request,
                runtime_upstream_base_url,
                fixed,
                listen_addr,
            )?));
        }
        if proxy_required
            || should_enable_runtime_rotation_proxy(
                &profile_state.state,
                &selection.selected_profile_name,
                request.allow_auto_rotate,
            )
        {
            return Ok(Some(ensure_runtime_rotation_proxy_endpoint(
                paths,
                &selection.selected_profile_name,
                runtime_upstream_base_url.as_str(),
                request.include_code_review,
                request.upstream_no_proxy,
                request.smart_context_enabled,
                runtime_launch_effective_model_context_window_tokens(
                    request,
                    &selection.codex_home,
                )?,
            )?));
        }

        Ok(None)
    }

    fn preview(
        paths: &AppPaths,
        state: &AppState,
        selection: &RuntimeLaunchSelection,
        request: &RuntimeLaunchRequest<'_>,
    ) -> Result<Option<RuntimeProxyEndpoint>> {
        if local_rewrite_proxy_upstream_base_url(selection, request)?.is_some() {
            return Ok(Some(runtime_local_rewrite_proxy_dry_run_endpoint(
                paths, selection, request,
            )?));
        }

        if selection.non_openai_model_provider.is_some() {
            return Ok(None);
        }

        if request.presidio_redaction_enabled
            || request.force_runtime_proxy
            || request.smart_context_enabled
            || RuntimeConfig::from_env_policy_and_cli(paths)?.force_http_response_transport()
            || should_enable_runtime_rotation_proxy(
                state,
                &selection.selected_profile_name,
                request.allow_auto_rotate,
            )
        {
            return Ok(Some(runtime_proxy_dry_run_endpoint(paths)?));
        }

        Ok(None)
    }
}

pub(crate) fn prepare_runtime_launch(
    request: RuntimeLaunchRequest<'_>,
) -> Result<PreparedRuntimeLaunch> {
    RuntimeLaunchPreparationBuilder::from_request(request, None)?.build()
}

pub(super) fn prepare_runtime_launch_dry_run(
    request: RuntimeLaunchRequest<'_>,
) -> Result<PreparedRuntimeLaunch> {
    let paths = AppPaths::discover()?;
    let state = AppState::load(&paths)?;
    let selection = RuntimeLaunchSelection::resolve(
        &paths,
        &state,
        request.profile,
        request.model_provider_override,
        request.profile_v2_name,
        request.external_provider,
        request.external_provider_api_key,
    )?;
    validate_runtime_launch_upstream_base_url(&selection, &request)?;
    let managed = if selection.profileless_local_home {
        false
    } else {
        state
            .profiles
            .get(&selection.selected_profile_name)
            .with_context(|| format!("profile '{}' is missing", selection.selected_profile_name))?
            .managed
    };
    let runtime_proxy = RuntimeProxyStartupFactory::preview(&paths, &state, &selection, &request)?;

    Ok(PreparedRuntimeLaunch {
        selected_profile: (!selection.profileless_local_home)
            .then_some(selection.selected_profile_name),
        paths,
        codex_home: selection.codex_home,
        managed,
        runtime_proxy,
    })
}

fn runtime_proxy_dry_run_endpoint(paths: &AppPaths) -> Result<RuntimeProxyEndpoint> {
    Ok(RuntimeProxyEndpoint {
        listen_addr: "127.0.0.1:0"
            .parse()
            .context("failed to build dry-run runtime proxy address")?,
        openai_mount_path: RUNTIME_PROXY_OPENAI_MOUNT_PATH.to_string(),
        local_model_provider_id: None,
        force_http_responses: RuntimeConfig::from_env_policy_and_cli(paths)?
            .force_http_response_transport(),
        realtime_ws_base_url: None,
        realtime_ws_model: None,
        lease_dir: paths.root.join("runtime-broker-dry-run-leases"),
        broker_session_affinity_control: None,
        _lease: None,
        _direct_proxy: None,
    })
}

fn validate_runtime_launch_upstream_base_url(
    selection: &RuntimeLaunchSelection,
    request: &RuntimeLaunchRequest<'_>,
) -> Result<()> {
    if request.external_provider == Some(SuperExternalProvider::OpenCode.as_str()) {
        anyhow::ensure!(
            !request.presidio_redaction_enabled,
            "OpenCode Go uses Codex's direct transport. Use --no-presidio for this launch."
        );
    }
    if let Some(base_url) = request.base_url {
        validate_credential_free_http_url(base_url, "runtime upstream base URL")?;
    }
    if selection.non_openai_model_provider.is_none() {
        quota_base_url(request.base_url)?;
    } else if request.base_url.is_none()
        && let Some(provider) = selection.non_openai_model_provider.as_ref()
        && let Some(base_url) = codex_config_value_with_profile_v2(
            &selection.codex_home,
            &format!("model_providers.{}.base_url", provider.provider_id),
            request.profile_v2_name,
        )?
    {
        validate_credential_free_http_url(&base_url, "runtime upstream base URL")?;
    }
    Ok(())
}

fn runtime_local_rewrite_proxy_dry_run_endpoint(
    paths: &AppPaths,
    selection: &RuntimeLaunchSelection,
    request: &RuntimeLaunchRequest<'_>,
) -> Result<RuntimeProxyEndpoint> {
    let local_model_provider_id = runtime_local_rewrite_model_provider_id(selection, request)
        .unwrap_or(SUPER_LOCAL_PROVIDER_ID);
    Ok(RuntimeProxyEndpoint {
        listen_addr: "127.0.0.1:0"
            .parse()
            .context("failed to build dry-run runtime local rewrite proxy address")?,
        openai_mount_path: RUNTIME_LOCAL_REWRITE_PROXY_MOUNT_PATH.to_string(),
        local_model_provider_id: Some(local_model_provider_id.to_string()),
        force_http_responses: false,
        realtime_ws_base_url: None,
        realtime_ws_model: None,
        lease_dir: paths.root.join("runtime-local-proxy-dry-run-leases"),
        broker_session_affinity_control: None,
        _lease: None,
        _direct_proxy: None,
    })
}

fn start_runtime_proxy_endpoint(
    paths: &AppPaths,
    profile_state: &RegisteredAppState,
    selection: &RuntimeLaunchSelection,
    request: &RuntimeLaunchRequest<'_>,
    runtime_upstream_base_url: String,
    fixed: bool,
    listen_addr: Option<SocketAddr>,
) -> Result<RuntimeProxyEndpoint> {
    let model_context_window_tokens =
        runtime_launch_effective_model_context_window_tokens(request, &selection.codex_home)?;
    let proxy_state = runtime_proxy_endpoint_state(&profile_state.state, selection, fixed)?;
    let live_upstream_base_url = runtime_upstream_base_url.clone();
    let mut proxy = start_runtime_rotation_proxy_with_options(RuntimeRotationProxyStartOptions {
        paths,
        state: proxy_state.as_ref(),
        profile_registrations: Some(&profile_state.registrations),
        current_profile: &selection.selected_profile_name,
        upstream_base_url: runtime_upstream_base_url,
        include_code_review: request.include_code_review,
        upstream_no_proxy: request.upstream_no_proxy,
        auto_redeem: request.auto_redeem,
        smart_context_enabled: request.smart_context_enabled,
        presidio_redaction_enabled: request.presidio_redaction_enabled,
        model_context_window_tokens,
        listen: listen_addr.map(RuntimeRotationProxyListen::Required),
    })?;
    let live_log_source = publish_runtime_live_log_source(
        paths,
        &proxy,
        &selection.selected_profile_name,
        &live_upstream_base_url,
        request.include_code_review,
        request.upstream_no_proxy,
        request.smart_context_enabled,
    )?;
    proxy._live_log_source = Some(live_log_source);
    Ok(RuntimeProxyEndpoint {
        listen_addr: proxy.listen_addr,
        openai_mount_path: RUNTIME_PROXY_OPENAI_MOUNT_PATH.to_string(),
        local_model_provider_id: None,
        force_http_responses: RuntimeConfig::from_env_policy_and_cli(paths)?
            .force_http_response_transport(),
        realtime_ws_base_url: proxy
            .realtime_ws_sidecar_addr
            .map(|addr| format!("http://{addr}{RUNTIME_PROXY_OPENAI_MOUNT_PATH}/realtime")),
        realtime_ws_model: None,
        lease_dir: paths.root.join(if fixed {
            "runtime-fixed-proxy-leases"
        } else {
            "runtime-dedicated-proxy-leases"
        }),
        broker_session_affinity_control: None,
        _lease: None,
        _direct_proxy: Some(proxy),
    })
}

fn start_local_rewrite_proxy_endpoint(
    paths: &AppPaths,
    profile_state: &RegisteredAppState,
    selection: &RuntimeLaunchSelection,
    request: &RuntimeLaunchRequest<'_>,
    upstream_base_url: String,
    listen_addr: Option<SocketAddr>,
) -> Result<RuntimeProxyEndpoint> {
    let model_context_window_tokens =
        runtime_launch_effective_model_context_window_tokens(request, &selection.codex_home)?;
    let live_upstream_base_url = upstream_base_url.clone();
    let listen_addr = listen_addr.map(|address| address.to_string());
    let state = &profile_state.state;
    let mut proxy = crate::runtime_launch::start_runtime_local_rewrite_proxy_with_registrations(
        RuntimeLocalRewriteProxyStartOptions {
            paths,
            state,
            upstream_base_url,
            provider: runtime_local_rewrite_provider_options(state, selection, request)?,
            upstream_no_proxy: request.upstream_no_proxy,
            smart_context_enabled: request.smart_context_enabled,
            presidio_redaction_enabled: request.presidio_redaction_enabled,
            model_context_window_tokens,
            preferred_listen_addr: listen_addr.as_deref(),
        },
        Some(&profile_state.registrations),
    )?;
    let live_log_source = publish_runtime_live_log_source(
        paths,
        &proxy,
        &selection.selected_profile_name,
        &live_upstream_base_url,
        request.include_code_review,
        request.upstream_no_proxy,
        request.smart_context_enabled,
    )?;
    proxy._live_log_source = Some(live_log_source);
    let local_model_provider_id = runtime_local_rewrite_model_provider_id(selection, request)
        .unwrap_or(SUPER_LOCAL_PROVIDER_ID);
    Ok(RuntimeProxyEndpoint {
        listen_addr: proxy.listen_addr,
        openai_mount_path: RUNTIME_LOCAL_REWRITE_PROXY_MOUNT_PATH.to_string(),
        local_model_provider_id: Some(local_model_provider_id.to_string()),
        force_http_responses: false,
        realtime_ws_base_url: proxy
            .realtime_ws_sidecar_addr
            .map(|addr| format!("http://{addr}")),
        realtime_ws_model: proxy.realtime_ws_model.clone(),
        lease_dir: paths.root.join("runtime-local-proxy-leases"),
        broker_session_affinity_control: None,
        _lease: None,
        _direct_proxy: Some(proxy),
    })
}

fn runtime_proxy_endpoint_state<'a>(
    state: &'a AppState,
    selection: &RuntimeLaunchSelection,
    fixed: bool,
) -> Result<Cow<'a, AppState>> {
    if fixed {
        prodex_runtime_launch::fixed_runtime_proxy_state(state, &selection.selected_profile_name)
            .map(Cow::Owned)
    } else {
        Ok(Cow::Borrowed(state))
    }
}

fn runtime_launch_effective_gemini_thinking_budget_tokens(
    request: &RuntimeLaunchRequest<'_>,
    selection: &RuntimeLaunchSelection,
) -> Option<u64> {
    request.gemini_thinking_budget_tokens.or_else(|| {
        runtime_launch_config_gemini_thinking_budget_tokens_with_profile_v2(
            &selection.codex_home,
            request.profile_v2_name,
        )
    })
}

#[cfg(test)]
#[path = "../../tests/src/app_commands/runtime_launch_current.rs"]
mod tests;
