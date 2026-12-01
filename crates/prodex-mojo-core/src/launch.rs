//! Launch recovery, reporting, and terminal prompt policy.
#[path = "launch/runtime_feature_plan.rs"]
mod runtime_feature_plan;
pub use runtime_feature_plan::{
    RuntimeFeatureClockSource, RuntimeFeatureConfigInput, RuntimeFeatureConfigPlan,
    RuntimeFeatureWebSearchMode, plan_runtime_feature_config,
};

#[path = "launch/menu_policy.rs"]
mod menu_policy;
pub use menu_policy::{
    SuperPromptChoiceKey, SuperPromptLabelKind, SuperPromptTextAction, SuperPromptTextKey,
    super_choice_initial_index, super_choice_key_plan, super_choice_visible_range,
    super_prompt_choice_event_plan, super_prompt_choice_index, super_prompt_format_label,
    super_prompt_text_event_plan, super_prompt_text_prefix_length, super_prompt_value_index,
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
