use super::usage_limit_recovery::{
    GoalResumeRelaunchPlan, GoalUsageLimitMonitor, RuntimeUsageLimitResumeOptions,
    next_observed_runtime_recovery_plan, next_runtime_usage_limit_plan,
    plan_runtime_usage_limit_relaunch, runtime_goal_monitor_dir, runtime_goal_session_offset_path,
};
#[cfg(test)]
use super::usage_limit_recovery::{goal_database_has_thread_goals, goal_database_is_file};
use super::{
    RunCommandStrategy, clear_codex_session_binding, codex_cli_config_override_value,
    remove_first_codex_config_override_pair, restore_resume_session_settings,
    resume_provider_codex_args, runtime_launch_cli_model,
    runtime_resume_external_provider_from_codex_args,
    runtime_resume_session_settings_from_codex_args,
};
use crate::app_state::AppStateIoExt;
use crate::{
    AppPaths, AppState, CodexConfigError, codex_cli_config_override_exact_value,
    codex_config_file_toml_value, codex_profile_v2_config_path,
};
use anyhow::{Context, Result, bail};
use prodex_kernel::rich::ascii_casefold_equal_exact;
#[cfg(test)]
use rusqlite::OptionalExtension;
use sha2::{Digest, Sha256};
#[cfg(test)]
use std::collections::VecDeque;
use std::env;
use std::ffi::{OsStr, OsString};
use std::fs;
#[cfg(test)]
use std::fs::File;
use std::io::Read;
#[cfg(test)]
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
#[cfg(test)]
use std::sync::atomic::{AtomicU64, Ordering};

pub(super) const RUNTIME_GOAL_SESSION_NOTIFY_COMMAND: &str = "__runtime-goal-session-notify";
const RUNTIME_GOAL_SESSION_HOOK_TIMEOUT_SECS: u64 = 5;
const RUNTIME_GOAL_SESSION_NOTIFY_MAX_PAYLOAD_BYTES: u64 = 64 * 1024;
#[cfg(not(windows))]
const RUNTIME_GOAL_SESSION_HOOK_KEY: &str = "/<session-flags>/config.toml:session_start:0:0";
#[cfg(windows)]
const RUNTIME_GOAL_SESSION_HOOK_KEY: &str = r"C:\<session-flags>\config.toml:session_start:0:0";
#[cfg(test)]
static RUNTIME_GOAL_MONITOR_SEQUENCE: AtomicU64 = AtomicU64::new(0);

impl RunCommandStrategy {
    #[cfg(test)]
    pub(super) fn resume_session_id(&self) -> Option<&str> {
        prodex_runtime_launch::codex_resume_session_id(&self.codex_args)
    }

    pub(super) fn plan_goal_resume_relaunch(
        &mut self,
        status: &std::process::ExitStatus,
    ) -> Result<Option<GoalResumeRelaunchPlan>> {
        let requested_model = self.recovery_model.clone().or_else(|| {
            runtime_launch_cli_model(&self.codex_args)
                .or_else(|| codex_cli_config_override_value(&self.codex_args, "model"))
        });
        let Some(monitor) = self.goal_usage_limit_monitor.as_mut() else {
            return Ok(None);
        };
        let resume_goal = monitor.has_session_goal();
        plan_runtime_usage_limit_relaunch(
            monitor,
            status,
            &RuntimeUsageLimitResumeOptions {
                requested_profile: self.args.profile.as_deref(),
                no_auto_rotate: self.args.no_auto_rotate,
                skip_quota_check: self.args.skip_quota_check,
                base_url: self.args.base_url.as_deref(),
                include_code_review: self.include_code_review,
                no_proxy: self.args.no_proxy,
                requested_model: requested_model.as_deref(),
                failure_class: "usage_limit",
                allow_failed_profile: self.allow_failed_profile_recovery,
                resume_goal,
                attempted_profiles: &self.auto_goal_resume_attempted_profiles,
            },
        )
    }

    pub(super) fn next_observed_goal_resume_relaunch(
        &mut self,
    ) -> Result<Option<GoalResumeRelaunchPlan>> {
        let requested_model = self.recovery_model.clone().or_else(|| {
            runtime_launch_cli_model(&self.codex_args)
                .or_else(|| codex_cli_config_override_value(&self.codex_args, "model"))
        });
        let Some(monitor) = self.goal_usage_limit_monitor.as_ref() else {
            return Ok(None);
        };
        next_observed_runtime_recovery_plan(
            monitor,
            &RuntimeUsageLimitResumeOptions {
                requested_profile: self.args.profile.as_deref(),
                no_auto_rotate: self.args.no_auto_rotate,
                skip_quota_check: self.args.skip_quota_check,
                base_url: self.args.base_url.as_deref(),
                include_code_review: self.include_code_review,
                no_proxy: self.args.no_proxy,
                requested_model: requested_model.as_deref(),
                failure_class: monitor.recovery_failure_class(),
                allow_failed_profile: self.allow_failed_profile_recovery,
                resume_goal: monitor.has_session_goal(),
                attempted_profiles: &self.auto_goal_resume_attempted_profiles,
            },
        )
    }

    fn next_goal_resume_plan(
        &self,
        state: &AppState,
        session_id: &str,
    ) -> Option<GoalResumeRelaunchPlan> {
        let requested_model = self.recovery_model.clone().or_else(|| {
            runtime_launch_cli_model(&self.codex_args)
                .or_else(|| codex_cli_config_override_value(&self.codex_args, "model"))
        });
        next_runtime_usage_limit_plan(
            state,
            session_id,
            &RuntimeUsageLimitResumeOptions {
                requested_profile: self.args.profile.as_deref(),
                no_auto_rotate: self.args.no_auto_rotate,
                skip_quota_check: self.args.skip_quota_check,
                base_url: self.args.base_url.as_deref(),
                include_code_review: self.include_code_review,
                no_proxy: self.args.no_proxy,
                requested_model: requested_model.as_deref(),
                failure_class: "usage_limit",
                allow_failed_profile: self.allow_failed_profile_recovery,
                resume_goal: self
                    .goal_usage_limit_monitor
                    .as_ref()
                    .is_some_and(GoalUsageLimitMonitor::has_session_goal),
                attempted_profiles: &self.auto_goal_resume_attempted_profiles,
            },
        )
    }

    pub(super) fn apply_goal_resume_relaunch(
        &mut self,
        plan: GoalResumeRelaunchPlan,
    ) -> Result<()> {
        let requested_model = runtime_launch_cli_model(&self.codex_args)
            .or_else(|| codex_cli_config_override_value(&self.codex_args, "model"));
        let effective_model = self
            .recovery_model
            .clone()
            .or_else(|| requested_model.clone());
        let session_settings = runtime_resume_session_settings_from_codex_args(&self.codex_args);
        let model_is_explicit = runtime_launch_cli_model(&self.codex_args).is_some()
            || codex_cli_config_override_value(&self.codex_args, "model").is_some();
        let effort_is_explicit =
            codex_cli_config_override_value(&self.codex_args, "model_reasoning_effort").is_some();
        let exec_mode = prodex_runtime_launch::is_codex_exec_invocation(&self.codex_args);
        clear_codex_session_binding(&plan.session_id)?;
        self.goal_resume_session_affinity_release = Some(plan.session_id.clone());
        self.codex_args = if exec_mode {
            prodex_runtime_launch::retarget_codex_exec_resume_args(
                &self.codex_args,
                &plan.session_id,
            )
        } else {
            prodex_runtime_launch::retarget_codex_tui_resume_args(
                &self.codex_args,
                &plan.session_id,
            )
        };
        let session_settings = session_settings
            .or_else(|| runtime_resume_session_settings_from_codex_args(&self.codex_args));
        restore_resume_session_settings(
            &mut self.codex_args,
            session_settings.as_ref(),
            model_is_explicit,
            effort_is_explicit,
        );

        if self.model_provider_override.is_none()
            && let Some(provider) =
                runtime_resume_external_provider_from_codex_args(&self.codex_args)?
        {
            let base_url = self
                .args
                .base_url
                .as_deref()
                .unwrap_or_else(|| provider.default_base_url());
            let mut provider_args = resume_provider_codex_args(
                provider,
                base_url,
                &self.codex_args,
                self.args.no_proxy,
                self.dry_run,
            );
            remove_first_codex_config_override_pair(&mut provider_args, "model");
            let mut next_args = Vec::with_capacity(provider_args.len() + self.codex_args.len());
            next_args.extend(provider_args);
            next_args.extend(std::mem::take(&mut self.codex_args));
            self.codex_args = next_args;
            self.auto_external_provider = Some(provider);
            self.auto_external_provider_base_url = Some(base_url.to_string());
            self.model_provider_override = Some(provider.model_provider_id().to_string());
            self.model_context_window_tokens =
                super::runtime_launch_cli_model_context_window_tokens(&self.codex_args);
            self.gemini_thinking_budget_tokens =
                super::runtime_launch_cli_gemini_thinking_budget_tokens(&self.codex_args);
        }
        self.auto_goal_resume_attempted_profiles
            .insert(plan.failed_profile_name.clone());
        self.auto_goal_resume_attempted_profiles
            .insert(plan.profile_name.clone());
        self.recovery_generation = self.recovery_generation.saturating_add(1);
        if let Some(target) = self.runtime_recovery_log_target.as_ref() {
            target.log(&super::runtime_session_recovery_message(
                &plan,
                self.recovery_generation,
                requested_model.as_deref(),
                effective_model.as_deref(),
            ));
        }
        let resume_goal = plan.resume_goal;
        self.args.profile = Some(plan.profile_name);
        self.allow_failed_profile_recovery = false;
        if let Some(monitor) = self.goal_usage_limit_monitor.as_mut() {
            monitor.prepare_for_resume();
        }
        if exec_mode || !resume_goal {
            self.codex_args
                .push(OsString::from(super::RUNTIME_SESSION_CONTINUATION_PROMPT));
        } else if !codex_args_include_goal_resume(&self.codex_args) {
            self.codex_args.push(OsString::from("/goal resume"));
        }
        Ok(())
    }

    pub(super) fn plan_live_goal_resume_relaunch(
        &self,
        session_id: &str,
    ) -> Result<Option<GoalResumeRelaunchPlan>> {
        let paths = AppPaths::discover()?;
        let state = AppState::load_and_repair(&paths)?;
        Ok(self.next_goal_resume_plan(&state, session_id))
    }
}

#[cfg(test)]
#[derive(Debug, Default)]
pub(super) struct GoalResumeSessionAnalysis {
    pub(super) thread_id: Option<String>,
    pub(super) saw_usage_limit: bool,
}

fn codex_notify_is_configured(
    codex_home: &Path,
    profile_v2_name: Option<&str>,
    codex_args: &[OsString],
) -> Result<bool> {
    if codex_cli_config_override_exact_value(codex_args, "notify").is_some() {
        return Ok(true);
    }
    let config_has_notify = |path: &Path| -> Result<bool> {
        let value = codex_config_file_toml_value(path, "notify").map_err(|error| match error {
            CodexConfigError::Read { source, .. } => {
                anyhow::Error::new(source).context(format!("failed to read {}", path.display()))
            }
            CodexConfigError::Parse { source, .. } => {
                anyhow::Error::new(source).context(format!("failed to parse {}", path.display()))
            }
        })?;
        Ok(value.is_some())
    };
    Ok(profile_v2_name
        .and_then(|name| codex_profile_v2_config_path(codex_home, name))
        .map(|path| config_has_notify(&path))
        .transpose()?
        .unwrap_or(false)
        || config_has_notify(&codex_home.join("config.toml"))?)
}

pub(crate) fn add_runtime_goal_session_tracking(
    codex_home: &Path,
    profile_v2_name: Option<&str>,
    codex_args: &mut Vec<OsString>,
    marker_path: &Path,
) -> Result<()> {
    let current_exe = env::current_exe().context("failed to resolve current executable")?;
    let command_argv = [
        current_exe.to_string_lossy().into_owned(),
        RUNTIME_GOAL_SESSION_NOTIFY_COMMAND.to_string(),
        marker_path.to_string_lossy().into_owned(),
    ];
    let mut injected = Vec::new();

    if codex_cli_config_override_value(codex_args, "hooks.SessionStart").is_none() {
        let command = runtime_goal_session_hook_command(&command_argv);
        let command_literal = serde_json::to_string(&command).expect("string serialization");
        let hook_hash = runtime_goal_session_hook_hash(&command);
        let hook_key_literal =
            serde_json::to_string(RUNTIME_GOAL_SESSION_HOOK_KEY).expect("string serialization");
        let hook_hash_literal = serde_json::to_string(&hook_hash).expect("string serialization");
        injected.extend([
            OsString::from("-c"),
            OsString::from(format!(
                "hooks.SessionStart=[{{hooks=[{{type=\"command\",command={command_literal},timeout={RUNTIME_GOAL_SESSION_HOOK_TIMEOUT_SECS}}}]}}]"
            )),
            OsString::from("-c"),
            OsString::from(format!(
                "hooks.state={{{hook_key_literal}={{trusted_hash={hook_hash_literal}}}}}"
            )),
        ]);
    }

    if !codex_notify_is_configured(codex_home, profile_v2_name, codex_args)? {
        let command = serde_json::to_string(&command_argv)
            .context("failed to serialize goal session hook")?;
        injected.extend([
            OsString::from("-c"),
            OsString::from(format!("notify={command}")),
        ]);
    }

    codex_args.splice(0..0, injected);
    Ok(())
}

fn runtime_goal_session_hook_command(argv: &[String]) -> String {
    #[cfg(not(windows))]
    {
        argv.iter()
            .map(|arg| format!("'{}'", arg.replace('\'', "'\"'\"'")))
            .collect::<Vec<_>>()
            .join(" ")
    }
    #[cfg(windows)]
    {
        argv.iter()
            .map(|arg| format!(r#""{}""#, arg.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" ")
    }
}

pub(super) fn runtime_goal_session_hook_hash(command: &str) -> String {
    // Match Codex's normalized unmanaged-hook identity so only this generated hook is trusted.
    let command = serde_json::to_string(command).expect("string serialization");
    let identity = format!(
        "{{\"event_name\":\"session_start\",\"hooks\":[{{\"async\":false,\"command\":{command},\"timeout\":{RUNTIME_GOAL_SESSION_HOOK_TIMEOUT_SECS},\"type\":\"command\"}}]}}"
    );
    let digest = Sha256::digest(identity.as_bytes());
    let hex = digest
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    format!("sha256:{hex}")
}

pub(crate) fn handle_runtime_goal_session_notify_if_requested() -> Result<bool> {
    let mut args = env::args_os().skip(1);
    if args.next().as_deref() != Some(OsStr::new(RUNTIME_GOAL_SESSION_NOTIFY_COMMAND)) {
        return Ok(false);
    }
    let marker_path = args
        .next()
        .map(PathBuf::from)
        .context("runtime goal session notify requires a marker path")?;
    let payload_arg = args.next();
    if args.next().is_some() {
        bail!("runtime goal session notify accepts at most one payload argument");
    }
    let payload = match payload_arg {
        Some(payload) => payload,
        None => {
            let mut payload = String::new();
            std::io::stdin()
                .lock()
                .take(RUNTIME_GOAL_SESSION_NOTIFY_MAX_PAYLOAD_BYTES + 1)
                .read_to_string(&mut payload)
                .context("failed to read runtime goal session notify payload")?;
            if payload.len() as u64 > RUNTIME_GOAL_SESSION_NOTIFY_MAX_PAYLOAD_BYTES {
                bail!("runtime goal session notify payload exceeds 64 KiB");
            }
            OsString::from(payload)
        }
    };
    write_runtime_goal_session_marker(&marker_path, &payload)?;
    Ok(true)
}

pub(super) fn write_runtime_goal_session_marker(marker_path: &Path, payload: &OsStr) -> Result<()> {
    let paths = AppPaths::discover()?;
    if marker_path.parent() != Some(runtime_goal_monitor_dir(&paths).as_path()) {
        bail!("invalid runtime goal session marker path");
    }
    let payload: serde_json::Value = serde_json::from_str(&payload.to_string_lossy())?;
    // SessionStart's session_id is the root agent-tree identity. Legacy notify
    // carries a concrete thread-id and may run for an inherited child thread.
    let canonical_session = payload.get("session_id");
    let session_id = canonical_session
        .or_else(|| payload.get("thread-id"))
        .and_then(serde_json::Value::as_str)
        .context("runtime goal session payload is missing a session id")?;
    let requested_id =
        uuid::Uuid::parse_str(session_id).context("invalid runtime goal session id")?;
    // Serialize inherited writers and reject established-root no-ops before
    // reading ancestry. Publish the offset before the atomic ID replacement.
    let _lock = crate::runtime_store::acquire_json_file_lock(marker_path)?;
    let existing_id = match fs::read_to_string(marker_path) {
        Ok(raw) => uuid::Uuid::parse_str(raw.trim()).ok(),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error).context("failed to read runtime goal session marker"),
    };
    let should_update = |incoming| {
        prodex_kernel::launch::session_marker_should_update(
            canonical_session.is_some(),
            existing_id.is_some(),
            existing_id == Some(incoming),
        )
        .expect("native session marker identity facts must agree")
    };
    if !should_update(requested_id) {
        return Ok(());
    }
    // The first legacy notify may belong to an inherited child. Read only
    // persisted headers, never the full conversation inside the hook deadline.
    let root = prodex_session_store::resolve_session_root(
        &paths.shared_codex_root,
        &requested_id.to_string(),
    )?;
    let incoming_id = match root.as_ref() {
        Some(root) => {
            uuid::Uuid::parse_str(&root.id).context("invalid persisted root session id")?
        }
        None => requested_id,
    };
    // A concrete child can resolve back to the existing canonical root.
    if !should_update(incoming_id) {
        return Ok(());
    }
    let offset = root
        .as_ref()
        .and_then(|root| prodex_session_store::session_file_logical_len(&root.path).ok())
        .unwrap_or(0);
    crate::runtime_store::write_private_file_atomic(
        &runtime_goal_session_offset_path(marker_path),
        format!("{offset}\n").as_bytes(),
    )?;
    crate::runtime_store::write_private_file_atomic(
        marker_path,
        format!("{incoming_id}\n").as_bytes(),
    )?;
    Ok(())
}

pub(super) fn codex_args_include_goal_resume(codex_args: &[OsString]) -> bool {
    codex_args.iter().any(|arg| {
        ascii_casefold_equal_exact(arg.to_string_lossy().trim(), "/goal resume")
            .expect("kernel goal-resume command comparison failed")
    })
}

#[cfg(test)]
pub(super) fn analyze_goal_resume_session(path: &Path) -> Result<GoalResumeSessionAnalysis> {
    let file = File::open(path).with_context(|| format!("failed to read {}", path.display()))?;
    let mut analysis = GoalResumeSessionAnalysis::default();
    let mut tail = VecDeque::with_capacity(200);
    for (line_number, line) in BufReader::new(file).lines().enumerate() {
        let line = line.with_context(|| format!("failed to read {}", path.display()))?;
        let value = serde_json::from_str::<serde_json::Value>(&line).with_context(|| {
            format!(
                "failed to parse {} line {}",
                path.display(),
                line_number + 1
            )
        })?;
        if analysis.thread_id.is_none() {
            analysis.thread_id = prodex_session_store::first_string_value(
                &value,
                &[&["payload", "thread_id"], &["thread_id"], &["threadId"]],
            );
        }
        if tail.len() == 200 {
            tail.pop_front();
        }
        tail.push_back(line);
    }
    analysis.saw_usage_limit = tail
        .iter()
        .any(|line| runtime_proxy_crate::runtime_usage_limit_text_message(line));
    Ok(analysis)
}

#[cfg(test)]
pub(super) fn shared_goal_needs_resume(shared_codex_root: &Path, thread_id: &str) -> Result<bool> {
    let db_path = shared_codex_root.join("goals_1.sqlite");
    if !goal_database_is_file(&db_path)? {
        return Ok(false);
    }
    let conn = rusqlite::Connection::open_with_flags(
        &db_path,
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY | rusqlite::OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .with_context(|| format!("failed to open {}", db_path.display()))?;
    if !goal_database_has_thread_goals(&conn)? {
        return Ok(false);
    }
    let status = conn
        .query_row(
            "SELECT status FROM thread_goals WHERE thread_id = ? ORDER BY updated_at_ms DESC LIMIT 1",
            [thread_id],
            |row| row.get::<_, String>(0),
        )
        .optional()?;
    Ok(status.is_some_and(|status| {
        let status = status.trim();
        !ascii_casefold_equal_exact(status, "complete")
            .expect("kernel goal-status comparison failed")
            && !ascii_casefold_equal_exact(status, "completed")
                .expect("kernel goal-status comparison failed")
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn goal_resume_read_parse_and_validation_errors_are_propagated() {
        let root = std::env::temp_dir().join(format!(
            "prodex-goal-resume-errors-{}-{}",
            std::process::id(),
            RUNTIME_GOAL_MONITOR_SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();

        let missing = analyze_goal_resume_session(&root.join("missing.jsonl")).unwrap_err();
        assert!(missing.to_string().contains("failed to read"));

        let session_path = root.join("session.jsonl");
        fs::write(&session_path, "not-json\n").unwrap();
        let parse_error = analyze_goal_resume_session(&session_path).unwrap_err();
        assert!(parse_error.to_string().contains("failed to parse"));

        let marker_path = root.join("session.id");
        fs::write(&marker_path, "not-a-uuid\n").unwrap();
        let mut monitor = GoalUsageLimitMonitor::new(
            AppPaths::discover().unwrap(),
            Some(root.join("goals.sqlite")),
            marker_path,
            None,
        );
        let validation_error = monitor.take_usage_limit_signal().unwrap_err();
        assert!(
            validation_error
                .to_string()
                .contains("invalid runtime goal session id")
        );

        let _ = fs::remove_dir_all(root);
    }
}
