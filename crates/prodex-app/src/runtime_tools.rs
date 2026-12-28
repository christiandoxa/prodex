use super::*;
use crate::app_commands::runtime_launch::{
    GoalResumeRelaunchPlan, GoalUsageLimitMonitor, LocalModelMetadata,
    prepare_goal_usage_limit_monitor,
};
#[path = "runtime_tools/app_server_args.rs"]
mod app_server_args;
#[path = "runtime_tools/child_env.rs"]
mod child_env;
#[path = "runtime_tools/hook_trust.rs"]
mod hook_trust;
#[path = "runtime_tools/overlay.rs"]
mod overlay;
#[cfg(unix)]
#[path = "runtime_tools/session_app_server.rs"]
mod session_app_server;
#[cfg(unix)]
use session_app_server::build_session_app_server_companion;
#[path = "runtime_tools/provider_auth.rs"]
mod provider_auth;
#[cfg(test)]
#[path = "runtime_tools/provider_auth_tests.rs"]
mod provider_auth_tests;
#[cfg(unix)]
#[path = "runtime_tools/session_recovery.rs"]
mod session_recovery;
#[path = "runtime_tools/sub_agents.rs"]
mod sub_agents;
#[path = "runtime_tools/super_dry_run.rs"]
mod super_dry_run;
#[path = "runtime_tools/super_trust.rs"]
mod super_trust;
#[path = "runtime_tools/usage_limit_recovery.rs"]
mod usage_limit_recovery;
use app_server_args::project_app_server_config_args;
pub(super) use child_env::{clear_rtk_auto_wrap_control_env, prepend_child_path};
pub(crate) use overlay::{
    project_in_app_resume_model_settings, resolve_runtime_optional_tool_plan,
    runtime_overlay_transport_flags,
};
#[cfg(test)]
pub(crate) use provider_auth::PRODEX_PROVIDER_CODEX_API_KEY;
pub(crate) use provider_auth::{
    force_codex_api_key_auth_for_provider_runtime, write_provider_runtime_codex_auth,
};
pub(crate) use sub_agents::*;
pub(crate) use super_dry_run::handle_super_runtime_tools_dry_run;
pub(crate) use super_trust::{trusted_super_resume_codex_args, trusted_workspace_codex_args};

pub(super) fn session_app_server_companion_eligible(
    strategy: &RuntimeToolLaunchStrategy,
    runtime_args: &[OsString],
) -> bool {
    if !strategy.args.super_mode || prodex_runtime_launch::is_codex_exec_invocation(runtime_args) {
        return false;
    }
    let transport = overlay::runtime_overlay_transport_flags(runtime_args);
    !transport.remote && !transport.no_daemon
}

pub(crate) struct RuntimeToolLaunchStrategy {
    args: RuntimeToolArgs,
    codex_args: Vec<OsString>,
    include_code_review: bool,
    rtk_enabled: bool,
    presidio_enabled: bool,
    model_provider_override: Option<String>,
    profile_v2_name: Option<String>,
    model_context_window_tokens: Option<u64>,
    local_metadata: Option<LocalModelMetadata>,
    gemini_thinking_budget_tokens: Option<u64>,
    sub_agent: Option<ResolvedSuperSubAgent>,
    resume_session_path: Option<PathBuf>,
    auto_goal_resume_attempted_profiles: BTreeSet<String>,
    goal_usage_limit_monitor: Option<GoalUsageLimitMonitor>,
    pending_goal_resume_plan: Option<GoalResumeRelaunchPlan>,
    #[cfg(unix)]
    native_session_recovery: Option<session_recovery::NativeSessionRecovery>,
    goal_resume_session_affinity_release: Option<String>,
    recovery_model: Option<String>,
    runtime_recovery_log_target: Option<RuntimeRecoveryLogTarget>,
    transient_recovery_rounds: usize,
    recovery_generation: usize,
    allow_failed_profile_recovery: bool,
}

impl RuntimeToolLaunchStrategy {
    pub(crate) fn new_with_sub_agent(
        args: RuntimeToolArgs,
        sub_agent: Option<ResolvedSuperSubAgent>,
    ) -> Result<Self, prodex_cli::RuntimeFeaturePlanError> {
        let codex_feature_args = args.codex_args_with_feature_overrides()?;
        let selected_tools = args.selected_tool_set();
        let rtk_enabled = selected_tools.contains(prodex_optional_tools::OptionalToolId::Rtk);
        let presidio_enabled = args.presidio
            || selected_tools.contains(prodex_optional_tools::OptionalToolId::Presidio);
        let codex_args = codex_feature_args;
        let (codex_args, include_code_review) =
            prepare_codex_launch_args(&codex_args, args.full_access);
        let model_provider_override =
            codex_cli_config_override_value(&codex_args, "model_provider");
        let profile_v2_name = codex_cli_profile_v2_name(&codex_args);
        let model_context_window_tokens =
            runtime_launch_cli_model_context_window_tokens(&codex_args);
        let gemini_thinking_budget_tokens =
            runtime_launch_cli_gemini_thinking_budget_tokens(&codex_args);
        Ok(Self {
            args,
            codex_args,
            include_code_review,
            rtk_enabled,
            presidio_enabled,
            model_provider_override,
            profile_v2_name,
            model_context_window_tokens,
            local_metadata: None,
            gemini_thinking_budget_tokens,
            sub_agent,
            resume_session_path: None,
            auto_goal_resume_attempted_profiles: BTreeSet::new(),
            goal_usage_limit_monitor: None,
            pending_goal_resume_plan: None,
            #[cfg(unix)]
            native_session_recovery: None,
            goal_resume_session_affinity_release: None,
            recovery_model: None,
            runtime_recovery_log_target: None,
            transient_recovery_rounds: 0,
            recovery_generation: 0,
            allow_failed_profile_recovery: false,
        })
    }
}

impl RuntimeLaunchStrategy for RuntimeToolLaunchStrategy {
    fn codex_args(&self) -> &[OsString] {
        &self.codex_args
    }

    fn runtime_request(&self) -> RuntimeLaunchRequest<'_> {
        RuntimeLaunchRequest {
            profile: self.args.profile.as_deref(),
            allow_auto_rotate: !self.args.no_auto_rotate,
            auto_redeem: self.args.auto_redeem,
            skip_quota_check: self.args.skip_quota_check,
            base_url: self.args.base_url.as_deref(),
            upstream_no_proxy: self.args.no_proxy,
            include_code_review: self.include_code_review,
            requested_model: crate::runtime_launch_cli_model(&self.codex_args)
                .or_else(|| codex_cli_config_override_value(&self.codex_args, "model")),
            smart_context_enabled: self.args.smart_context,
            presidio_redaction_enabled: self.presidio_enabled,
            model_context_window_tokens: self.model_context_window_tokens,
            gemini_thinking_budget_tokens: self.gemini_thinking_budget_tokens,
            force_runtime_proxy: false,
            model_provider_override: self.model_provider_override.as_deref(),
            profile_v2_name: self.profile_v2_name.as_deref(),
            external_provider: self
                .args
                .external_provider
                .map(SuperExternalProvider::as_str),
            external_provider_api_key: self.args.external_provider_api_key.as_deref(),
        }
    }

    fn build_plan(
        &mut self,
        prepared: &PreparedRuntimeLaunch,
        runtime_proxy: Option<&RuntimeProxyEndpoint>,
    ) -> Result<RuntimeLaunchPlan> {
        if self.goal_usage_limit_monitor.is_none() {
            self.goal_usage_limit_monitor = prepare_goal_usage_limit_monitor(
                &self.codex_args,
                self.args.dry_run || self.args.no_auto_rotate,
            )?;
        }
        overlay::build_plan(self, prepared, runtime_proxy)
    }

    fn child_exit_requested(&mut self) -> Result<bool> {
        Self::observe_child_exit_request(self)
    }

    fn monitors_child_exit(&self) -> bool {
        self.goal_usage_limit_monitor.is_some()
    }

    fn session_affinity_release(&self) -> Option<&str> {
        self.goal_resume_session_affinity_release.as_deref()
    }

    fn relaunch_after_child_exit(&mut self, status: &std::process::ExitStatus) -> Result<bool> {
        Self::relaunch_after_usage_limit(self, status)
    }

    fn after_child_exit(
        &mut self,
        _status: &std::process::ExitStatus,
        plan: &RuntimeLaunchPlan,
    ) -> Result<()> {
        if let Some(session_file) = self.resume_session_path.as_deref() {
            crate::app_commands::runtime_launch::maintain_shared_codex_session_after_child_exit(
                &plan.child,
                session_file,
            );
        } else {
            crate::app_commands::runtime_launch::maintain_shared_codex_sessions_after_child_exit(
                &plan.child,
            );
        }
        Ok(())
    }
}

impl RuntimeToolLaunchStrategy {
    fn prepare_runtime_codex_args(
        &self,
        overlay_home: &std::path::Path,
        paths: &AppPaths,
        runtime_proxy: Option<&RuntimeProxyEndpoint>,
    ) -> Result<Vec<OsString>> {
        let trusted_args;
        let codex_args = if self.args.super_mode {
            trusted_args = trusted_super_resume_codex_args(
                &env::current_dir()?,
                self.resume_session_path.as_deref(),
                paths,
                &self.codex_args,
            )?;
            &trusted_args
        } else {
            &self.codex_args
        };
        let codex_args = profile_openai_compatible_codex_args(overlay_home, codex_args)?;
        let local_discovery = (!self.args.dry_run
            && self.model_provider_override.as_deref()
                == Some(prodex_cli::SUPER_LOCAL_PROVIDER_ID))
        .then_some(crate::LocalModelDiscovery {
            cached: self.local_metadata,
            api_key: self.args.external_provider_api_key.as_deref(),
            no_proxy: self.args.no_proxy,
        });
        let codex_args =
            prepare_provider_capability_codex_args(overlay_home, &codex_args, local_discovery)?;
        Ok(runtime_proxy_codex_passthrough_args(
            runtime_proxy,
            &codex_args,
        ))
    }

    fn build_child_plan(
        &self,
        overlay_home: &std::path::Path,
        runtime_args: &[OsString],
    ) -> ChildProcessPlan {
        if session_app_server_companion_eligible(self, runtime_args) {
            let mut child = codex_child_plan(overlay_home.to_path_buf(), runtime_args.to_vec());
            child.reset_terminal_keyboard_enhancement = true;
            return child;
        }
        codex_tui_child_plan(overlay_home.to_path_buf(), runtime_args.to_vec())
    }

    fn finalize_child_plan(
        &self,
        child: &mut ChildProcessPlan,
        overlay_home: &std::path::Path,
        runtime_proxy: Option<&RuntimeProxyEndpoint>,
    ) {
        if self.provider_runtime_uses_local_proxy_auth() {
            force_codex_api_key_auth_for_provider_runtime(child);
            remove_provider_secret_env(child);
        } else if self.args.external_provider == Some(SuperExternalProvider::OpenCode) {
            remove_provider_secret_env(child);
            crate::runtime_opencode_auth::apply_opencode_key_to_child(
                child,
                self.args.external_provider_api_key.as_deref(),
            );
        }
        prepend_child_path(child, overlay_home.join("bin"));
        if self.rtk_enabled {
            clear_rtk_auto_wrap_control_env(child);
        }
        if self.args.no_proxy && runtime_proxy.is_none() {
            remove_upstream_proxy_env(child);
        }
        if self.presidio_enabled {
            child.extra_env.push((
                OsString::from("PRODEX_PRESIDIO_ENABLED"),
                OsString::from("1"),
            ));
        }
        apply_sub_agent_recursion_marker(child, self.sub_agent.as_ref());
    }
}

impl RuntimeToolLaunchStrategy {
    fn provider_runtime_uses_local_proxy_auth(&self) -> bool {
        self.args
            .external_provider
            .is_some_and(|provider| provider != SuperExternalProvider::OpenCode)
            || self.model_provider_override.as_deref() == Some(SUPER_LOCAL_PROVIDER_ID)
    }
}

pub(crate) fn handle_super_runtime_tools(
    args: RuntimeToolArgs,
    sub_agent: Option<ResolvedSuperSubAgent>,
    local_metadata: Option<LocalModelMetadata>,
) -> Result<()> {
    if let Some(base_url) = args.base_url.as_deref() {
        validate_credential_free_http_url(base_url, "runtime upstream base URL")?;
    }
    let mut strategy = RuntimeToolLaunchStrategy::new_with_sub_agent(args, sub_agent)?;
    strategy.local_metadata = local_metadata;
    execute_runtime_launch(strategy)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn super_as_caveman_args(args: &[&str]) -> RuntimeToolArgs {
        let command =
            parse_cli_command_from(args.iter().copied()).expect("super command should parse");
        let Commands::Super(args) = command else {
            panic!("expected super command");
        };
        args.into_runtime_tool_args_with_presidio(true)
            .expect("Codex feature plan should succeed")
    }

    #[test]
    fn rex_resume_excludes_selected_and_required_presidio() {
        for (args, allowed) in [
            (vec!["prodex", "super", "--presidio"], false),
            (vec!["prodex", "super", "--require-tool", "presidio"], false),
            (vec!["prodex", "super", "--no-presidio"], true),
        ] {
            let strategy =
                RuntimeToolLaunchStrategy::new_with_sub_agent(super_as_caveman_args(&args), None)
                    .unwrap();
            let options = crate::rex_resume::RestoreOptions::from_request(
                &strategy.runtime_request(),
                strategy.codex_args(),
            );
            assert_eq!(options.is_some(), allowed, "{args:?}");
        }
    }

    fn assert_super_optional_stack(strategy: &RuntimeToolLaunchStrategy) {
        assert!(strategy.rtk_enabled);
        assert!(strategy.presidio_enabled);
        assert!(
            strategy
                .args
                .selected_tool_set()
                .contains(prodex_optional_tools::OptionalToolId::Ponytail)
        );
        assert!(strategy.args.smart_context);
        assert!(strategy.args.super_mode);
        assert!(strategy.runtime_request().smart_context_enabled);
        assert!(strategy.args.full_access);
        assert!(strategy.codex_args.contains(&OsString::from(
            "--dangerously-bypass-approvals-and-sandbox"
        )));
        for extracted_prefix in ["rtk", "ponytail", "presidio"] {
            assert!(
                !strategy
                    .codex_args
                    .contains(&OsString::from(extracted_prefix)),
                "{extracted_prefix} should be consumed before Codex launch"
            );
        }
    }

    #[cfg(unix)]
    #[test]
    fn explicit_transport_skips_private_app_server_companion() {
        for argv in [
            &["prodex", "s", "--remote=unix:///tmp/user-selected.sock"][..],
            &["prodex", "s", "agents", "--no-daemon"],
        ] {
            let strategy =
                RuntimeToolLaunchStrategy::new_with_sub_agent(super_as_caveman_args(argv), None)
                    .expect("Codex feature plan should succeed");
            assert!(!session_app_server_companion_eligible(
                &strategy,
                &strategy.codex_args
            ));
        }
    }

    #[cfg(unix)]
    #[test]
    fn resumed_super_launch_retains_one_owned_companion_for_native_recovery() {
        let strategy = RuntimeToolLaunchStrategy::new_with_sub_agent(
            super_as_caveman_args(&[
                "prodex",
                "s",
                "resume",
                "00000000-0000-7000-8000-000000000042",
            ]),
            None,
        )
        .expect("Codex feature plan should succeed");
        assert!(session_app_server_companion_eligible(
            &strategy,
            &strategy.codex_args
        ));
        let exec = ["exec", "resume", "00000000-0000-7000-8000-000000000042"].map(OsString::from);
        assert!(!session_app_server_companion_eligible(&strategy, &exec));
    }

    #[cfg(unix)]
    #[test]
    fn plain_super_launch_has_one_persisted_app_server_companion() {
        let strategy = RuntimeToolLaunchStrategy::new_with_sub_agent(
            super_as_caveman_args(&["prodex", "s"]),
            None,
        )
        .expect("Codex feature plan should succeed");
        let root = crate::test_temp_root()
            .join(format!("prodex-session-server-plan-{}", std::process::id()));
        std::fs::create_dir_all(&root).unwrap();
        let (companion, socket) = build_session_app_server_companion(&strategy, &root, &[], false)
            .expect("plain Super needs the session app server");
        assert_eq!(
            companion.args.first().and_then(|arg| arg.to_str()),
            Some("app-server")
        );
        assert!(
            !companion
                .args
                .iter()
                .any(|arg| arg == "--dangerously-bypass-hook-trust")
        );
        assert!(companion.args.iter().any(|arg| arg == "--listen"));
        assert!(
            companion
                .args
                .iter()
                .any(|arg| arg.to_string_lossy().contains("unix://"))
        );
        assert_eq!(
            socket.file_name().and_then(|name| name.to_str()),
            Some(".s")
        );
        assert!(companion.args.iter().any(|arg| {
            arg.to_string_lossy().starts_with("unix://") && arg.to_string_lossy().ends_with("/.s")
        }));
        assert!(
            !companion
                .args
                .iter()
                .any(|arg| { arg == "--dangerously-bypass-approvals-and-sandbox" })
        );
        std::fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn super_default_enables_optimizer_stack_with_yolo_access() {
        let strategy = RuntimeToolLaunchStrategy::new_with_sub_agent(
            super_as_caveman_args(&["prodex", "super", "exec", "hi"]),
            None,
        )
        .expect("Codex feature plan should succeed");

        assert!(strategy.rtk_enabled);
        assert!(strategy.presidio_enabled);
        assert!(
            strategy
                .args
                .selected_tool_set()
                .contains(prodex_optional_tools::OptionalToolId::CodebaseMemoryMcp)
        );
        assert_eq!(
            strategy.codex_args,
            vec![
                OsString::from("--dangerously-bypass-approvals-and-sandbox"),
                OsString::from("-c"),
                OsString::from("features.apps=false"),
                OsString::from("exec"),
                OsString::from("hi")
            ]
        );
    }

    #[test]
    fn super_trusts_workspace_without_dangerous_hook_bypass() {
        let args = trusted_workspace_codex_args(
            Path::new("/tmp/project"),
            &[OsString::from("--dangerously-bypass-approvals-and-sandbox")],
        );
        assert_eq!(
            args,
            vec![
                OsString::from("-c"),
                OsString::from("projects={\"/tmp/project\"={trust_level=\"trusted\"}}"),
                OsString::from("--dangerously-bypass-approvals-and-sandbox"),
            ]
        );
        let config: toml::Value =
            toml::from_str(args[1].to_str().expect("config override should be UTF-8"))
                .expect("config override should be valid TOML");
        assert_eq!(
            config["projects"]["/tmp/project"]["trust_level"].as_str(),
            Some("trusted")
        );
    }

    #[test]
    fn super_alias_enables_optimizer_stack() {
        let strategy = RuntimeToolLaunchStrategy::new_with_sub_agent(
            super_as_caveman_args(&["prodex", "s", "exec", "hi"]),
            None,
        )
        .expect("Codex feature plan should succeed");

        assert!(strategy.rtk_enabled);
        assert!(strategy.presidio_enabled);
        assert!(
            strategy
                .args
                .selected_tool_set()
                .contains(prodex_optional_tools::OptionalToolId::Ponytail)
        );
    }

    #[test]
    fn super_alias_keeps_optional_stack_for_default_openai_provider() {
        let strategy = RuntimeToolLaunchStrategy::new_with_sub_agent(
            super_as_caveman_args(&["prodex", "s", "exec", "hi"]),
            None,
        )
        .expect("Codex feature plan should succeed");

        assert_super_optional_stack(&strategy);
        assert!(!strategy.args.skip_quota_check);
        assert_eq!(strategy.args.external_provider, None);
        assert_eq!(strategy.model_provider_override, None);
    }

    #[test]
    fn super_alias_keeps_optional_stack_for_deepseek_provider() {
        let strategy = RuntimeToolLaunchStrategy::new_with_sub_agent(
            super_as_caveman_args(&[
                "prodex",
                "s",
                "--provider",
                "deepseek",
                "--api-key",
                "deepseek-key",
                "exec",
                "hi",
            ]),
            None,
        )
        .expect("Codex feature plan should succeed");

        assert_super_optional_stack(&strategy);
        assert!(strategy.args.skip_quota_check);
        assert_eq!(
            strategy.args.external_provider,
            Some(SuperExternalProvider::DeepSeek)
        );
        assert_eq!(
            strategy.args.external_provider_api_key.as_deref(),
            Some("deepseek-key")
        );
        assert_eq!(
            strategy.model_provider_override.as_deref(),
            Some("prodex-deepseek")
        );
        assert!(strategy.provider_runtime_uses_local_proxy_auth());
    }

    #[test]
    fn super_alias_keeps_optional_stack_for_gemini_provider() {
        let strategy = RuntimeToolLaunchStrategy::new_with_sub_agent(
            super_as_caveman_args(&[
                "prodex",
                "s",
                "--provider",
                "gemini",
                "--api-key",
                "gemini-key",
                "exec",
                "hi",
            ]),
            None,
        )
        .expect("Codex feature plan should succeed");

        assert_super_optional_stack(&strategy);
        assert!(strategy.args.skip_quota_check);
        assert_eq!(
            strategy.args.external_provider,
            Some(SuperExternalProvider::Gemini)
        );
        assert_eq!(
            strategy.args.external_provider_api_key.as_deref(),
            Some("gemini-key")
        );
        assert_eq!(
            strategy.model_provider_override.as_deref(),
            Some("prodex-gemini")
        );
        assert!(strategy.provider_runtime_uses_local_proxy_auth());
    }

    #[test]
    fn super_alias_keeps_optional_stack_for_copilot_provider() {
        let strategy = RuntimeToolLaunchStrategy::new_with_sub_agent(
            super_as_caveman_args(&[
                "prodex",
                "s",
                "--provider",
                "copilot",
                "--api-key",
                "copilot-key",
                "exec",
                "hi",
            ]),
            None,
        )
        .expect("Codex feature plan should succeed");

        assert_super_optional_stack(&strategy);
        assert!(strategy.args.skip_quota_check);
        assert_eq!(
            strategy.args.external_provider,
            Some(SuperExternalProvider::Copilot)
        );
        assert_eq!(
            strategy.args.external_provider_api_key.as_deref(),
            Some("copilot-key")
        );
        assert_eq!(
            strategy.model_provider_override.as_deref(),
            Some("prodex-copilot")
        );
        assert!(strategy.provider_runtime_uses_local_proxy_auth());
        assert!(
            strategy
                .codex_args
                .iter()
                .any(|arg| arg.to_string_lossy() == "web_search=\"live\"")
        );
    }

    #[test]
    fn super_provider_normalizes_bare_session_id_after_provider_config() {
        let strategy = RuntimeToolLaunchStrategy::new_with_sub_agent(
            super_as_caveman_args(&[
                "prodex",
                "s",
                "--provider",
                "gemini",
                "--api-key",
                "gemini-key",
                "019c9e3d-45a0-7ad0-a6ee-b194ac2d44f9",
            ]),
            None,
        )
        .expect("Codex feature plan should succeed");

        let rendered = strategy
            .codex_args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        let resume_index = rendered
            .iter()
            .position(|arg| arg == "resume")
            .expect("bare session id should be normalized to resume");
        assert_eq!(
            rendered.get(resume_index + 1).map(String::as_str),
            Some("019c9e3d-45a0-7ad0-a6ee-b194ac2d44f9")
        );
        assert_eq!(
            prodex_runtime_launch::codex_resume_session_id(&strategy.codex_args),
            Some("019c9e3d-45a0-7ad0-a6ee-b194ac2d44f9")
        );
        assert!(
            rendered[..resume_index]
                .iter()
                .any(|arg| arg == "model_provider=\"prodex-gemini\"")
        );
    }

    #[cfg(unix)]
    #[test]
    fn provider_runtime_codex_auth_is_written_private() {
        use std::os::unix::fs::PermissionsExt;

        let codex_home = env::temp_dir().join(format!(
            "prodex-caveman-auth-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        create_codex_home_if_missing(&codex_home).expect("codex home should exist");

        write_provider_runtime_codex_auth(&codex_home).expect("provider auth should write");

        let auth_path = codex_home.join("auth.json");
        let mode = std::fs::metadata(&auth_path).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600);
        let _ = std::fs::remove_dir_all(codex_home);
    }

    #[test]
    fn super_alias_keeps_optional_stack_for_local_provider() {
        let strategy = RuntimeToolLaunchStrategy::new_with_sub_agent(
            super_as_caveman_args(&[
                "prodex",
                "s",
                "--url",
                "http://127.0.0.1:11434",
                "exec",
                "hi",
            ]),
            None,
        )
        .expect("Codex feature plan should succeed");

        assert_super_optional_stack(&strategy);
        assert!(strategy.args.skip_quota_check);
        assert_eq!(strategy.args.external_provider, None);
        assert_eq!(
            strategy.model_provider_override.as_deref(),
            Some("prodex-local")
        );
    }

    #[test]
    fn rtk_launch_clears_auto_wrap_control_env() {
        let mut child = ChildProcessPlan {
            binary: OsString::from("codex"),
            args: Vec::new(),
            codex_home: PathBuf::from("/tmp/prodex-caveman-test"),
            extra_env: Vec::new(),
            removed_env: vec![OsString::from("CODEX_SANDBOX")],
            reset_terminal_keyboard_enhancement: false,
        };

        clear_rtk_auto_wrap_control_env(&mut child);

        assert!(
            child
                .removed_env
                .contains(&OsString::from("PRODEX_RTK_AUTO_WRAP_DEPTH"))
        );
        assert!(
            child
                .removed_env
                .contains(&OsString::from("PRODEX_RTK_DISABLE_AUTO_WRAP"))
        );
        assert!(child.removed_env.contains(&OsString::from("CODEX_SANDBOX")));
    }
}
