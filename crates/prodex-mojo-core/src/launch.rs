//! Launch recovery and reporting.
#[path = "launch/runtime_feature_plan.rs"]
mod runtime_feature_plan;
pub use runtime_feature_plan::{
    RuntimeFeatureClockSource, RuntimeFeatureConfigInput, RuntimeFeatureConfigPlan,
    RuntimeFeatureWebSearchMode, plan_runtime_feature_config,
};

#[path = "launch/recovery.rs"]
mod recovery;
pub use recovery::{
    InPlaceRecoveryAction, NativeGoalStatus, NativeRecoveryWireInput, NativeThreadStatus,
    RecoveryObservationAction, RecoveryObservationKind, in_place_recovery_action,
    in_place_recovery_action_from_wire, recovery_observation_action, recovery_retry_delay_ms,
    runtime_exit_status_cancelled, session_marker_should_update,
};

#[path = "launch/report.rs"]
mod report;
#[cfg(feature = "mojo-runtime")]
pub use report::{
    RuntimeLaunchReportCompletion, RuntimeLaunchReportInput, RuntimeLaunchReportProxy,
    complete_runtime_launch_report, render_runtime_launch_report,
};

#[cfg(feature = "mojo-runtime")]
#[path = "launch/report_tui.rs"]
mod report_tui;
#[cfg(feature = "mojo-runtime")]
pub use report_tui::{
    RuntimeLaunchTuiColor, RuntimeLaunchTuiLine, runtime_launch_tui_height,
    runtime_launch_tui_line_plan,
};
