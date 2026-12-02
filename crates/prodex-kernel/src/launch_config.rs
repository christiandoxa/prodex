//! Child environment and proxy bypass input handling.
#[path = "launch_config/child_env.rs"]
mod child_env;
pub use child_env::{ChildEnvironmentRemovalPlan, child_environment_removal_plan};

#[path = "launch_config/proxy_bypass.rs"]
mod proxy_bypass;
pub use proxy_bypass::normalize_proxy_bypass_candidates;
