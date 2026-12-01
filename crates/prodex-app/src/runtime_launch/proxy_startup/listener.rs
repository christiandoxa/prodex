use crate::runtime_core_shared::runtime_proxy_log_to_path;
use anyhow::{Context, Result, anyhow};
use std::{net::SocketAddr, path::Path, sync::Arc};
use tiny_http::Server as TinyServer;

pub(crate) enum RuntimeRotationProxyListen<'a> {
    Preferred(&'a str),
    Required(SocketAddr),
}

pub(super) fn bind_runtime_rotation_proxy(
    listen: Option<RuntimeRotationProxyListen<'_>>,
    log_path: &Path,
) -> Result<(Arc<TinyServer>, SocketAddr)> {
    let ephemeral = SocketAddr::from(([127, 0, 0, 1], 0));
    let (address, can_fallback) = match listen {
        Some(RuntimeRotationProxyListen::Required(address)) => (address, false),
        Some(RuntimeRotationProxyListen::Preferred(address)) => match address.parse::<SocketAddr>()
        {
            Ok(address) if address.ip().is_loopback() => (address, true),
            _ => (ephemeral, false),
        },
        None => (ephemeral, false),
    };

    let server = match TinyServer::http(address) {
        Ok(server) => server,
        Err(err) if can_fallback => {
            runtime_proxy_log_to_path(
                log_path,
                &format!(
                    "runtime proxy preferred_listen_addr_unavailable requested={address} error={err}"
                ),
            );
            TinyServer::http(ephemeral).map_err(|fallback_err| {
                anyhow!(
                    "failed to bind runtime auto-rotate proxy on {address}: {err}; fallback bind also failed: {fallback_err}"
                )
            })?
        }
        Err(err) => {
            return Err(anyhow!(
                "failed to bind runtime auto-rotate proxy on {address}: {err}"
            ));
        }
    };
    let actual_address = server
        .server_addr()
        .to_ip()
        .context("runtime auto-rotate proxy did not expose a TCP listen address")?;
    Ok((Arc::new(server), actual_address))
}
