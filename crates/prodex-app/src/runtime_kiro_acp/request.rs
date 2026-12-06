use anyhow::{Context, Result};
use prodex_provider_core::{
    kiro_provider_core_acp_initialize_request, kiro_provider_core_acp_session_new_request,
};
use std::io::Write;
use std::path::Path;

pub(crate) fn write_runtime_kiro_acp_bootstrap_requests(
    stdin: &mut impl Write,
    cwd: &Path,
) -> Result<()> {
    writeln!(
        stdin,
        "{}",
        kiro_provider_core_acp_initialize_request(0, "prodex", "Prodex", env!("CARGO_PKG_VERSION")),
    )
    .context("failed to write Kiro ACP initialize request")?;
    writeln!(
        stdin,
        "{}",
        kiro_provider_core_acp_session_new_request(1, &cwd.to_string_lossy()),
    )
    .context("failed to write Kiro ACP session/new request")
}

pub(crate) use prodex_provider_core::kiro_provider_core_acp_session_prompt_request as runtime_kiro_acp_session_prompt_request;
