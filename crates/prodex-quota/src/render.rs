use chrono::{Local, TimeZone};
use terminal_ui::{
    current_cli_width, format_field_lines_with_layout, panel_label_width,
    section_header_with_width, wrap_text,
};

#[cfg(test)]
use super::ExternalQuotaDetail;
use super::{
    AdditionalRateLimit, BlockedLimit, CopilotQuotaInfo, ExternalQuotaInfo, GeminiQuotaBucket,
    GeminiQuotaInfo, MainWindowSnapshot, ProviderQuotaSnapshot, QuotaReport, QuotaReportSort,
    RenderedQuotaReportWindow, RuntimeQuotaPressureBand, RuntimeQuotaSummary,
    RuntimeQuotaWindowStatus, RuntimeQuotaWindowSummary, UsageResponse, UsageWindow, WindowPair,
};
mod copilot;
mod gemini;
mod model_capacity;
mod panels;
mod pool;
mod quota_policy;
mod remaining_percent;
mod reports;
mod time;
mod windows;

pub use copilot::*;
pub use gemini::*;
pub use model_capacity::*;
pub use panels::*;
pub use pool::*;
pub use quota_policy::*;
pub use remaining_percent::*;
pub use reports::*;
pub use time::*;
pub use windows::*;

fn round_f64(value: f64) -> i64 {
    // Match quota display's existing addition and truncation at half boundaries.
    if value >= 0.0 {
        (value + 0.5) as i64
    } else {
        (value - 0.5) as i64
    }
}

#[cfg(test)]
#[path = "../tests/src/render.rs"]
mod tests;

#[cfg(test)]
#[path = "../tests/src/render/quota_policy.rs"]
mod quota_policy_tests;

#[cfg(test)]
#[path = "../tests/src/render/quota_reset_message.rs"]
mod quota_reset_message_tests;

#[cfg(all(test, feature = "mojo"))]
#[path = "../tests/src/render/mojo.rs"]
mod mojo_tests;

#[cfg(all(test, feature = "mojo"))]
#[test]
fn mojo_feature_requires_real_compiled_core() {
    if prodex_mojo_core::MOJO_REQUIRED && !prodex_mojo_core::MOJO_ACTIVE {
        panic!("strict Mojo mode did not activate the compiled Mojo core");
    }
}
