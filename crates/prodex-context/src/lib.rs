mod critical_signal;

pub use critical_signal::{
    CriticalSignalCounts, CriticalSignalLineRange, CriticalSignalLineRangeOptions,
    CriticalSignalSelfCheck, MAX_CRITICAL_SIGNAL_INPUT_BYTES, count_critical_signals,
    critical_signal_lost_line_ranges, critical_signal_lost_line_ranges_with_options,
    critical_signal_self_check, normalize_command_output,
    try_critical_signal_lost_line_ranges_with_options,
};
