use super::{
    GatewayArgs, RuntimeLaunchRequest, SuperExternalProvider, print_user_stdout_panel,
    runtime_launch,
};
use anyhow::bail;
use anyhow::{Context, Result};
use std::net::SocketAddr;

pub(crate) fn handle_gateway(args: GatewayArgs) -> Result<()> {
    let listen_addr = args
        .listen
        .as_deref()
        .map(|value| {
            value
                .parse::<SocketAddr>()
                .ok()
                .filter(|address| address.ip().is_loopback())
                .context("--listen requires a loopback IP and port, such as 127.0.0.1:4000 or [::1]:4000")
        })
        .transpose()?;
    let provider = args.provider.map(SuperExternalProvider::as_str);
    let presidio = args.presidio && !args.no_presidio;
    let request = RuntimeLaunchRequest {
        profile: None,
        allow_auto_rotate: false,
        auto_redeem: false,
        skip_quota_check: true,
        base_url: args.base_url.as_deref(),
        upstream_no_proxy: false,
        include_code_review: false,
        requested_model: None,
        smart_context_enabled: args.smart_context,
        presidio_redaction_enabled: presidio,
        model_context_window_tokens: None,
        gemini_thinking_budget_tokens: None,
        force_runtime_proxy: true,
        model_provider_override: None,
        profile_v2_name: None,
        external_provider: None,
        external_provider_api_key: args.api_key.as_deref(),
    };
    let prepared = runtime_launch::prepare_gateway_runtime(request, args.provider, listen_addr)?;
    let Some(endpoint) = prepared.runtime_proxy.as_ref() else {
        bail!("gateway provider does not expose an OpenAI-compatible proxy");
    };
    let gateway_url = format!(
        "http://{}{}",
        endpoint.listen_addr, endpoint.openai_mount_path
    );
    print_user_stdout_panel(
        "Prodex Gateway",
        &[
            ("Status".to_string(), "listening".to_string()),
            ("Endpoint".to_string(), gateway_url.clone()),
            (
                "Provider".to_string(),
                provider.unwrap_or("openai").to_string(),
            ),
            ("Stop".to_string(), "Ctrl-C".to_string()),
        ],
        &[format!("Prodex gateway listening on {gateway_url}")],
    )?;
    wait_for_gateway_signal()?;
    drop(prepared);
    Ok(())
}

fn wait_for_gateway_signal() -> Result<()> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .context("failed to initialize gateway signal runtime")?
        .block_on(wait_for_signal())
}

#[cfg(unix)]
async fn wait_for_signal() -> Result<()> {
    let mut terminate = tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate())
        .context("failed to register gateway SIGTERM handler")?;
    tokio::select! {
        result = tokio::signal::ctrl_c() => result.context("failed to wait for gateway SIGINT"),
        _ = terminate.recv() => Ok(()),
    }
}

#[cfg(not(unix))]
async fn wait_for_signal() -> Result<()> {
    tokio::signal::ctrl_c()
        .await
        .context("failed to wait for gateway shutdown signal")
}
