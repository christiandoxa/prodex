use std::net::SocketAddr;
use std::path::PathBuf;

pub struct RuntimeLaunchRequest<'a> {
    pub profile: Option<&'a str>,
    pub allow_auto_rotate: bool,
    pub auto_redeem: bool,
    pub skip_quota_check: bool,
    pub base_url: Option<&'a str>,
    pub upstream_no_proxy: bool,
    pub include_code_review: bool,
    pub requested_model: Option<String>,
    pub smart_context_enabled: bool,
    pub presidio_redaction_enabled: bool,
    pub model_context_window_tokens: Option<u64>,
    pub gemini_thinking_budget_tokens: Option<u64>,
    pub force_runtime_proxy: bool,
    pub model_provider_override: Option<&'a str>,
    pub profile_v2_name: Option<&'a str>,
    pub external_provider: Option<&'a str>,
    pub external_provider_api_key: Option<&'a str>,
}

pub struct PreparedRuntimeLaunch<P, E> {
    /// Profile selected after preflight, absent for profileless local launches.
    pub selected_profile: Option<String>,
    pub paths: P,
    pub codex_home: PathBuf,
    pub managed: bool,
    pub runtime_proxy: Option<E>,
}

#[derive(Debug, Clone, Copy)]
pub struct RuntimeProxyCodexEndpoint<'a> {
    pub listen_addr: SocketAddr,
    pub openai_mount_path: &'a str,
    pub local_model_provider_id: Option<&'a str>,
    pub force_http_responses: bool,
    pub realtime_ws_base_url: Option<&'a str>,
    pub realtime_ws_model: Option<&'a str>,
}
