use crate::KernelError;

/// Parsed command family used by the app startup policy kernel.
#[repr(i64)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum AppCommandClass {
    #[default]
    Other = 0,
    RuntimeBroker = 1,
    Info = 2,
    Log = 3,
    Update = 4,
    Ping = 5,
    SuperExpose = 6,
    McpBridge = 7,
    SubAgentExec = 8,
    ProfileRemove = 9,
    Doctor = 10,
    Super = 11,
}

/// Host-observed command facts passed to the startup policy kernel.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AppCommandStartupInput {
    pub command_class: AppCommandClass,
    pub super_direct_dry_run: bool,
    pub super_codex_dry_run: bool,
    pub super_expose_direct_dry_run: bool,
    pub super_expose_codex_dry_run: bool,
    pub native_agy: bool,
}

/// Startup effects selected for one parsed command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AppCommandStartupPlan {
    pub super_dry_run: bool,
    pub show_update_notice: bool,
    pub run_profile_lifecycle_recovery: bool,
    pub run_auto_housekeeping: bool,
    pub minimal_startup: bool,
}

/// Resolve app startup effects from parsed command facts.
pub fn startup_plan(input: AppCommandStartupInput) -> Result<AppCommandStartupPlan, KernelError> {
    use AppCommandClass::*;

    let command = input.command_class;
    let super_dry_run = match command {
        Super => input.super_direct_dry_run || input.super_codex_dry_run,
        SuperExpose => input.super_expose_direct_dry_run || input.super_expose_codex_dry_run,
        _ => false,
    };
    let run_startup_effects = !super_dry_run && !input.native_agy;
    Ok(AppCommandStartupPlan {
        super_dry_run,
        show_update_notice: run_startup_effects
            && !matches!(
                command,
                RuntimeBroker | Info | Log | Update | Ping | SuperExpose | McpBridge | SubAgentExec
            ),
        run_profile_lifecycle_recovery: run_startup_effects
            && !matches!(
                command,
                ProfileRemove | Info | Log | Doctor | Ping | McpBridge | SubAgentExec
            ),
        run_auto_housekeeping: run_startup_effects
            && !matches!(command, RuntimeBroker | Info | Log | Update | Ping),
        minimal_startup: input.native_agy || matches!(command, Ping | McpBridge),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_policy_preserves_native_and_dry_run_boundaries() {
        let dry_run = startup_plan(AppCommandStartupInput {
            command_class: AppCommandClass::Super,
            super_codex_dry_run: true,
            ..AppCommandStartupInput::default()
        })
        .unwrap();
        assert_eq!(
            dry_run,
            AppCommandStartupPlan {
                super_dry_run: true,
                show_update_notice: false,
                run_profile_lifecycle_recovery: false,
                run_auto_housekeeping: false,
                minimal_startup: false,
            }
        );

        let native = startup_plan(AppCommandStartupInput {
            command_class: AppCommandClass::Super,
            native_agy: true,
            ..AppCommandStartupInput::default()
        })
        .unwrap();
        assert!(!native.show_update_notice);
        assert!(!native.run_profile_lifecycle_recovery);
        assert!(!native.run_auto_housekeeping);
        assert!(native.minimal_startup);
    }

    #[test]
    fn startup_policy_keeps_command_exclusion_matrix() {
        let profile_remove = startup_plan(AppCommandStartupInput {
            command_class: AppCommandClass::ProfileRemove,
            ..AppCommandStartupInput::default()
        })
        .unwrap();
        assert!(profile_remove.show_update_notice);
        assert!(!profile_remove.run_profile_lifecycle_recovery);
        assert!(profile_remove.run_auto_housekeeping);

        let info = startup_plan(AppCommandStartupInput {
            command_class: AppCommandClass::Info,
            ..AppCommandStartupInput::default()
        })
        .unwrap();
        assert!(!info.show_update_notice);
        assert!(!info.run_profile_lifecycle_recovery);
        assert!(!info.run_auto_housekeeping);

        let ping = startup_plan(AppCommandStartupInput {
            command_class: AppCommandClass::Ping,
            ..AppCommandStartupInput::default()
        })
        .unwrap();
        assert!(ping.minimal_startup);
        assert!(!ping.run_auto_housekeeping);
    }
}
