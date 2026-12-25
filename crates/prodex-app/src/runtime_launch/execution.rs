use super::{
    PreparedRuntimeLaunch, RuntimeLaunchPlan, RuntimeLaunchRequest, RuntimeProxyEndpoint,
    cleanup_runtime_launch_plan, exit_with_status, run_runtime_launch_plan,
};
use crate::app_commands::runtime_launch::runtime_exit_status_is_cancelled;
use crate::print_launch_status;
use crate::rex_resume::Reporter;
use anyhow::Result;
use std::process::ExitStatus;
use std::time::Instant;

pub(crate) trait RuntimeLaunchStrategy {
    fn runtime_request(&self) -> RuntimeLaunchRequest<'_>;
    fn build_plan(
        &mut self,
        prepared: &PreparedRuntimeLaunch,
        runtime_proxy: Option<&RuntimeProxyEndpoint>,
    ) -> Result<RuntimeLaunchPlan>;
    fn child_exit_requested(&mut self) -> Result<bool> {
        Ok(false)
    }
    fn monitors_child_exit(&self) -> bool {
        false
    }
    fn session_affinity_release(&self) -> Option<&str> {
        None
    }
    fn relaunch_after_child_exit(&mut self, _status: &ExitStatus) -> Result<bool> {
        Ok(false)
    }
    fn after_child_exit(&mut self, _status: &ExitStatus, _plan: &RuntimeLaunchPlan) -> Result<()> {
        Ok(())
    }
}

#[derive(Debug)]
struct RuntimeLaunchExecution {
    plan: RuntimeLaunchPlan,
    runtime_proxy: Option<RuntimeProxyEndpoint>,
}

struct RuntimeLaunchCompleted {
    status: ExitStatus,
    plan: RuntimeLaunchPlan,
}

impl Drop for RuntimeLaunchCompleted {
    fn drop(&mut self) {
        let started = Instant::now();
        cleanup_runtime_launch_plan(&self.plan);
        emit_runtime_timing("shutdown.overlay_cleanup_ms", started);
    }
}

pub(crate) fn execute_runtime_launch<S>(mut strategy: S) -> Result<()>
where
    S: RuntimeLaunchStrategy,
{
    loop {
        let preparation_started = Instant::now();
        let (execution, mut resume) = build_runtime_launch_execution(&mut strategy)?;
        emit_runtime_timing("startup.prepare_and_plan_ms", preparation_started);
        emit_runtime_timing("startup.total_ms", preparation_started);
        let monitor = strategy.monitors_child_exit();
        let completed = if monitor || resume.is_some() {
            run_runtime_launch_execution(
                execution,
                Some(&mut || {
                    if let Some(reporter) = &mut resume {
                        reporter.poll();
                    }
                    if monitor {
                        strategy.child_exit_requested()
                    } else {
                        Ok(false)
                    }
                }),
            )?
        } else {
            run_runtime_launch_execution(execution, None)?
        };
        let shutdown_started = Instant::now();
        let relaunch = strategy.relaunch_after_child_exit(&completed.status)?;
        let after_result = strategy.after_child_exit(&completed.status, &completed.plan);
        if !relaunch {
            if let Some(reporter) = resume
                && (completed.status.success()
                    || runtime_exit_status_is_cancelled(&completed.status))
            {
                reporter.clear();
            }
            // No inline viewport after the native TUI; preserve its exit output.
            crate::app_commands::print_saved_session_guidance(&completed.plan);
        }
        let status = completed.status;
        drop(completed);
        emit_runtime_timing("shutdown.post_child_ms", shutdown_started);
        emit_runtime_timing("shutdown.total_ms", shutdown_started);
        after_result?;
        if relaunch {
            continue;
        }
        return exit_with_status(status);
    }
}

fn build_runtime_launch_execution<S>(
    strategy: &mut S,
) -> Result<(RuntimeLaunchExecution, Option<Reporter>)>
where
    S: RuntimeLaunchStrategy,
{
    let request = strategy.runtime_request();
    emit_runtime_launch_progress(&request);
    let can_resume = request.base_url.is_none() && request.external_provider_api_key.is_none();
    let allow_auto_rotate = request.allow_auto_rotate;
    let prepared = crate::app_commands::runtime_launch::prepare_runtime_launch(request)?;
    if let (Some(runtime_proxy), Some(session_id)) = (
        prepared.runtime_proxy.as_ref(),
        strategy.session_affinity_release(),
    ) {
        runtime_proxy.release_session_affinity(session_id)?;
    }
    let plan = strategy.build_plan(&prepared, prepared.runtime_proxy.as_ref())?;
    let resume = if can_resume {
        Reporter::new(
            &plan,
            prepared.selected_profile.as_deref(),
            allow_auto_rotate,
        )
    } else {
        None
    };
    Ok((
        RuntimeLaunchExecution {
            plan,
            runtime_proxy: prepared.runtime_proxy,
        },
        resume,
    ))
}

fn emit_runtime_launch_progress(request: &RuntimeLaunchRequest<'_>) {
    print_launch_status("preparing runtime launch...");
    if request.presidio_redaction_enabled {
        print_launch_status("Presidio redaction requested; preparing local redaction proxy.");
    }
    if request.smart_context_enabled {
        print_launch_status("Smart Context runtime proxy requested.");
    }
    let proxied_external_provider = request.external_provider.is_some();
    if request.model_provider_override.is_some() || proxied_external_provider {
        print_launch_status("local provider bridge requested.");
    }
}

fn run_runtime_launch_execution(
    execution: RuntimeLaunchExecution,
    child_exit_requested: Option<&mut dyn FnMut() -> Result<bool>>,
) -> Result<RuntimeLaunchCompleted> {
    let RuntimeLaunchExecution {
        plan,
        runtime_proxy,
    } = execution;
    print_launch_status("starting child process...");
    let child_wait_started = Instant::now();
    let status = run_runtime_launch_plan(&plan, runtime_proxy.as_ref(), child_exit_requested);
    emit_runtime_timing("shutdown.child_wait_ms", child_wait_started);
    let runtime_proxy_shutdown_started = Instant::now();
    drop(runtime_proxy);
    emit_runtime_timing(
        "shutdown.runtime_proxy_shutdown_ms",
        runtime_proxy_shutdown_started,
    );
    match status {
        Ok(status) => Ok(RuntimeLaunchCompleted { status, plan }),
        Err(err) => {
            cleanup_runtime_launch_plan(&plan);
            Err(err)
        }
    }
}

pub(crate) fn emit_runtime_timing(stage: &str, started: Instant) {
    if std::env::var_os("PRODEX_RUNTIME_TIMINGS").is_some() {
        eprintln!(
            "prodex_runtime_timing stage={stage} duration_ms={}",
            started.elapsed().as_secs_f64() * 1000.0
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ChildProcessPlan;
    use std::ffi::OsString;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn run_runtime_launch_execution_defers_cleanup_until_after_child_exit_work() {
        let root = crate::test_support::TestTempDir::new("prodex-runtime-execution");
        let cleanup_path = root.path().join("overlay-home");
        fs::create_dir_all(&cleanup_path).unwrap();

        let (shell, shell_arg) = if cfg!(windows) {
            (
                std::env::var_os("COMSPEC").unwrap_or_else(|| OsString::from("cmd.exe")),
                OsString::from("/C"),
            )
        } else {
            (OsString::from("/bin/sh"), OsString::from("-c"))
        };
        let plan = RuntimeLaunchPlan::new(
            ChildProcessPlan::new(shell, root.path().join("codex-home"))
                .with_args(vec![shell_arg, OsString::from("exit 0")]),
        )
        .with_cleanup_path(cleanup_path.clone());

        let completed = run_runtime_launch_execution(
            RuntimeLaunchExecution {
                plan,
                runtime_proxy: None,
            },
            None,
        )
        .expect("child should run");

        assert!(completed.status.success());
        assert!(
            cleanup_path.exists(),
            "cleanup path must remain available for after_child_exit maintenance"
        );

        drop(completed);
        assert!(
            !cleanup_path.exists(),
            "dropping the completed launch must remove its overlay even on early return"
        );
    }

    #[cfg(unix)]
    #[test]
    fn run_runtime_launch_execution_stops_a_live_child_when_requested() {
        let root = std::env::temp_dir().join(format!(
            "prodex-runtime-execution-monitor-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let plan = RuntimeLaunchPlan::new(
            ChildProcessPlan::new(OsString::from("/bin/sh"), root.join("codex-home")).with_args(
                vec![
                    OsString::from("-c"),
                    OsString::from("trap 'exit 42' TERM; while :; do sleep 1; done"),
                ],
            ),
        );
        let mut polls = 0;

        let completed = run_runtime_launch_execution(
            RuntimeLaunchExecution {
                plan,
                runtime_proxy: None,
            },
            Some(&mut || {
                polls += 1;
                Ok(polls >= 3)
            }),
        )
        .expect("monitored child should stop");

        assert!(!completed.status.success());
        assert!(polls >= 3);
        drop(completed);
        let _ = fs::remove_dir_all(root);
    }
}
