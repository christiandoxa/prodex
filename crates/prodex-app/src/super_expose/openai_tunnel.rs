use anyhow::{Context, Result, bail};
use reqwest::blocking::Client;
use std::ffi::OsString;
use std::fmt;
use std::fs;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};
use zeroize::Zeroizing;

const OPENAI_TUNNEL_CLIENT_MINIMUM_VERSION: &str = "0.0.13";
const OPENAI_TUNNEL_CLIENT_LATEST_STABLE_REFERENCE: &str = "0.0.23";
const OPENAI_TUNNEL_CLIENT_RELEASE_URL: &str =
    "https://github.com/openai/tunnel-client/releases/latest";
const OPENAI_TUNNEL_CLIENT_READY_TIMEOUT: Duration = if cfg!(all(test, windows)) {
    Duration::from_secs(10)
} else if cfg!(test) {
    Duration::from_secs(3)
} else {
    Duration::from_secs(20)
};
const OPENAI_TUNNEL_CLIENT_READY_POLL: Duration = Duration::from_millis(100);
const OPENAI_TUNNEL_CLIENT_SHUTDOWN_TIMEOUT: Duration = Duration::from_secs(2);
const OPENAI_TUNNEL_HEALTH_REQUEST_TIMEOUT: Duration = Duration::from_millis(750);
const OPENAI_TUNNEL_HEALTH_URL_MAX_BYTES: u64 = 4096;
const OPENAI_TUNNEL_API_KEY_MAX_BYTES: usize = 4096;
static NEXT_OPENAI_TUNNEL_CONFIG_ID: AtomicU64 = AtomicU64::new(1);

/// The process probe admits only a Kernel-validated canonical stable version.
pub(super) struct ValidatedTunnelClientVersion(String);

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct OpenAiTunnelStatus {
    pub(super) tunnel_id: String,
    pub(super) client_version: String,
}

pub(super) struct OpenAiTunnelCredentials {
    tunnel_id: String,
    api_key: Zeroizing<String>,
}

impl fmt::Debug for OpenAiTunnelCredentials {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("OpenAiTunnelCredentials")
            .field("tunnel_id", &self.tunnel_id)
            .field("api_key", &"<redacted>")
            .finish()
    }
}

impl OpenAiTunnelCredentials {
    pub(super) fn new(tunnel_id: impl Into<String>, api_key: impl Into<String>) -> Result<Self> {
        let tunnel_id = tunnel_id.into().trim().to_owned();
        validate_openai_tunnel_id(&tunnel_id)?;
        let api_key = Zeroizing::new(api_key.into());
        if api_key.is_empty()
            || api_key.len() > OPENAI_TUNNEL_API_KEY_MAX_BYTES
            || api_key.chars().any(char::is_control)
        {
            bail!("OpenAI Secure MCP Tunnel API key is invalid")
        }
        Ok(Self { tunnel_id, api_key })
    }

    pub(super) fn tunnel_id(&self) -> &str {
        &self.tunnel_id
    }

    pub(super) fn api_key(&self) -> &str {
        &self.api_key
    }
}

pub(super) struct OpenAiTunnel {
    child: std::process::Child,
    pub(super) status: OpenAiTunnelStatus,
    files: OpenAiTunnelFiles,
    shut_down: bool,
}

struct OpenAiTunnelFiles {
    directory: PathBuf,
    config: PathBuf,
    mcp_url: PathBuf,
    health_url: PathBuf,
    cleaned: bool,
}

impl OpenAiTunnelFiles {
    fn create(local_mcp_url: &str, tunnel_id: &str) -> Result<Self> {
        let local_mcp_url = validate_local_mcp_url(local_mcp_url)?;
        validate_openai_tunnel_id(tunnel_id)?;
        let unique_id = NEXT_OPENAI_TUNNEL_CONFIG_ID.fetch_add(1, Ordering::Relaxed);
        let mut directory = None;
        for attempt in 0..16 {
            let candidate = std::env::temp_dir().join(format!(
                "prodex-openai-tunnel-{}-{unique_id}-{attempt}",
                std::process::id()
            ));
            match fs::create_dir(&candidate) {
                Ok(()) => {
                    directory = Some(candidate);
                    break;
                }
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(error) => {
                    return Err(error).context("failed to create private OpenAI tunnel directory");
                }
            }
        }
        let directory = directory.context("failed to create private OpenAI tunnel directory")?;
        let files = Self {
            config: directory.join("config.yaml"),
            mcp_url: directory.join("mcp-url"),
            health_url: directory.join("health-url"),
            directory,
            cleaned: false,
        };
        secret_store::ensure_private_directory(&files.directory)
            .context("failed to secure private OpenAI tunnel directory")?;
        for path in [&files.config, &files.mcp_url, &files.health_url] {
            if path
                .to_str()
                .is_none_or(|value| value.chars().any(char::is_control))
            {
                bail!("private OpenAI tunnel path is not safe for configuration")
            }
            secret_store::write_private_file_create_new(path, &[])
                .context("failed to create private OpenAI tunnel file")?;
        }
        secret_store::write_private_file_atomic(&files.mcp_url, local_mcp_url.as_bytes())
            .context("failed to write private MCP endpoint reference")?;
        secret_store::write_private_file_atomic(
            &files.config,
            openai_tunnel_config(&files.mcp_url).as_bytes(),
        )
        .context("failed to write private OpenAI tunnel configuration")?;
        Ok(files)
    }

    fn cleanup(&mut self) {
        if self.cleaned {
            return;
        }
        self.cleaned = true;
        let _ = fs::remove_dir_all(&self.directory);
    }
}

impl Drop for OpenAiTunnelFiles {
    fn drop(&mut self) {
        self.cleanup();
    }
}

pub(super) fn resolve_openai_tunnel_id(explicit: Option<&str>) -> Result<String> {
    let value = explicit
        .map(str::to_owned)
        .or_else(|| std::env::var("CONTROL_PLANE_TUNNEL_ID").ok())
        .context(
            "OpenAI Secure MCP Tunnel requires CONTROL_PLANE_TUNNEL_ID or --openai-tunnel-id",
        )?;
    let value = value.trim();
    if value.is_empty() {
        bail!(
            "OpenAI Secure MCP Tunnel requires a non-empty CONTROL_PLANE_TUNNEL_ID or --openai-tunnel-id"
        )
    }
    validate_openai_tunnel_id(value)?;
    Ok(value.to_owned())
}

pub(super) fn ensure_openai_tunnel_available(
    tunnel_id: &str,
) -> Result<ValidatedTunnelClientVersion> {
    validate_openai_tunnel_id(tunnel_id)?;
    let mut command = openai_tunnel_client_command()?;
    command.arg("--version");
    remove_inherited_tunnel_configuration(&mut command);
    let output = crate::command_probe_output(&mut command, "tunnel-client version probe")
        .map_err(|_| openai_tunnel_install_error())?;
    if !output.status.success() {
        bail!(
            "tunnel-client --version failed; update the official openai/tunnel-client to the latest stable release from {OPENAI_TUNNEL_CLIENT_RELEASE_URL}"
        )
    }
    let version = safe_client_version(&output)?.ok_or_else(|| {
        anyhow::anyhow!(
            "tunnel-client did not report a compatible official stable build; Prodex requires {OPENAI_TUNNEL_CLIENT_MINIMUM_VERSION} or newer. Update to the latest stable release (release-qualified reference: {OPENAI_TUNNEL_CLIENT_LATEST_STABLE_REFERENCE}) from {OPENAI_TUNNEL_CLIENT_RELEASE_URL}"
        )
    })?;
    let mut capability = openai_tunnel_client_command()?;
    capability.args(["run", "--help"]);
    remove_inherited_tunnel_configuration(&mut capability);
    let output = crate::command_probe_output(&mut capability, "tunnel-client run capability probe")
        .map_err(|_| openai_tunnel_install_error())?;
    if !output.status.success() {
        bail!(
            "tunnel-client {} does not expose the required run capability; update to the latest stable release from {OPENAI_TUNNEL_CLIENT_RELEASE_URL}",
            version.0
        )
    }
    Ok(version)
}

pub(super) fn openai_tunnel_credentials_from_env(
    tunnel_id: &str,
) -> Result<OpenAiTunnelCredentials> {
    let api_key = std::env::var("CONTROL_PLANE_API_KEY").map_err(|_| {
        anyhow::anyhow!(
            "OpenAI Secure MCP Tunnel requires CONTROL_PLANE_API_KEY in noninteractive mode"
        )
    })?;
    OpenAiTunnelCredentials::new(tunnel_id.to_owned(), api_key)
}

pub(super) fn openai_tunnel_client_command() -> Result<Command> {
    let configured = std::env::var_os("PRODEX_TUNNEL_CLIENT_BIN")
        .unwrap_or_else(|| OsString::from("tunnel-client"));
    let binary =
        prodex_core::resolve_binary_path(&configured).ok_or_else(openai_tunnel_install_error)?;
    Ok(Command::new(binary))
}

pub(super) fn spawn_openai_tunnel(
    client_mcp_url: &str,
    credentials: OpenAiTunnelCredentials,
    client_version: ValidatedTunnelClientVersion,
) -> Result<OpenAiTunnel> {
    let tunnel_id = credentials.tunnel_id().to_owned();
    validate_openai_tunnel_id(&tunnel_id)?;
    let files = OpenAiTunnelFiles::create(client_mcp_url, &tunnel_id)?;
    let config_path = files
        .config
        .to_str()
        .context("OpenAI tunnel configuration path is not UTF-8")?;
    let health_url_path = files
        .health_url
        .to_str()
        .context("OpenAI tunnel health URL path is not UTF-8")?;
    let mut command = openai_tunnel_client_command()?;
    remove_inherited_tunnel_configuration(&mut command);
    command
        .args(["run", "--config", config_path])
        .args(["--control-plane.base-url", "https://api.openai.com"])
        .args(["--control-plane.tunnel-id", tunnel_id.as_str()])
        .args(["--control-plane.api-key", "env:CONTROL_PLANE_API_KEY"])
        .args(["--health.listen-addr", "127.0.0.1:0"])
        .args(["--health.url-file", health_url_path])
        // Pinned client can log capability URLs; keep output disconnected and use the opaque relay.
        .args(["--log.level", "warn"])
        .args(["--log.format", "struct-text"])
        .env("CONTROL_PLANE_API_KEY", credentials.api_key())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    crate::configure_child_process_group(&mut command, true);
    crate::configure_child_parent_death(&mut command);
    let child = command.spawn().context("failed to spawn tunnel-client")?;
    Ok(OpenAiTunnel {
        child,
        status: OpenAiTunnelStatus {
            tunnel_id,
            client_version: client_version.0,
        },
        files,
        shut_down: false,
    })
}

pub(super) fn wait_openai_tunnel_ready(
    mut tunnel: OpenAiTunnel,
    cancelled: &dyn Fn() -> bool,
) -> Result<OpenAiTunnel> {
    let health_url_path = tunnel.files.health_url.clone();
    wait_for_openai_tunnel_ready(&mut tunnel.child, &health_url_path, cancelled)?;
    let status = tunnel
        .child
        .try_wait()
        .context("failed to inspect tunnel-client after readiness")?;
    if let Some(status) = status {
        bail!(
            "tunnel-client exited before local readiness completed (status {})",
            exit_status_label(status)
        )
    }
    Ok(tunnel)
}

impl OpenAiTunnel {
    pub(super) fn exited(&mut self) -> Option<std::process::ExitStatus> {
        self.child.try_wait().ok().flatten()
    }

    pub(super) fn shutdown(&mut self) {
        if self.shut_down {
            return;
        }
        self.shut_down = true;
        stop_child(&mut self.child);
        self.files.cleanup();
    }
}

impl Drop for OpenAiTunnel {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn openai_tunnel_install_error() -> anyhow::Error {
    anyhow::anyhow!(
        "tunnel-client is required for OpenAI Secure MCP Tunnel mode; install or update the official openai/tunnel-client to the latest stable release from {OPENAI_TUNNEL_CLIENT_RELEASE_URL} (minimum supported: {OPENAI_TUNNEL_CLIENT_MINIMUM_VERSION}; release-qualified reference: {OPENAI_TUNNEL_CLIENT_LATEST_STABLE_REFERENCE}), or set PRODEX_TUNNEL_CLIENT_BIN"
    )
}

fn remove_inherited_tunnel_configuration(command: &mut Command) {
    for variable in [
        "OPENAI_API_KEY",
        "OPENAI_API_KEYS",
        "OPENAI_ADMIN_KEY",
        "CONTROL_PLANE_API_KEY",
        // The wrapper explicitly selects static-key authentication. Upstream
        // 0.0.18 rejects combining it with ambient AWS workload identity.
        "CONTROL_PLANE_AWS_IDENTITY_PROVIDER_ID",
        "CONTROL_PLANE_AWS_SERVICE_ACCOUNT_ID",
        "TUNNEL_CLIENT_CONFIG",
        "TUNNEL_CLIENT_PROFILE",
        "TUNNEL_CLIENT_PROFILE_FILE",
        "TUNNEL_CLIENT_PROFILE_DIR",
        "CONTROL_PLANE_BASE_URL",
        // Keep the managed endpoint, startup behavior, and OAuth discovery isolated.
        "CONTROL_PLANE_RESIDENCY",
        "CONTROL_PLANE_TUNNEL_BASE_PATH",
        "CONTROL_PLANE_EXIT_ON_REQUIRED_UPGRADE",
        "MCP_OAUTH_DISCOVERY",
        // Keep the managed relay headless when the native dashboard is opt-in.
        "ADMIN_UI_ENABLED",
        "OPEN_WEB_UI",
        "ALLOW_REMOTE_UI",
        "ADMIN_UI_BASE_PATH",
        "ADMIN_UI_PUBLIC_ORIGIN",
        "CONTROL_PLANE_URL_PATH",
        "CONTROL_PLANE_TUNNEL_ID",
        "CONTROL_PLANE_POLL_CHANNELS",
        "MCP_SERVER_URL",
        "MCP_COMMAND",
        // This wrapper selects HTTP; unrelated stdio policies must not affect it.
        "MCP_STDIO_FAILURE_POLICY",
        // Keep ambient OAuth forwarding permissions out of the managed tunnel.
        "HARPOON_OAUTH_FORWARD_ORIGINS",
        "HEALTH_LISTEN_ADDR",
        "HEALTH_UNIX_SOCKET",
        "HEALTH_URL_FILE",
        "LOG_FILE",
        "LOG_HTTP_RAW_UNSAFE",
        "CLOUDFLARED_TUNNEL_TOKEN",
        "CLOUDFLARED_MANAGED",
        "CLOUDFLARED_PATH",
        "CLOUDFLARED_READY_TIMEOUT",
        "TUNNEL_CONFIG",
        "TUNNEL_CERT",
        "TUNNEL_ORIGIN_CERT",
        "TUNNEL_CRED_FILE",
        "TUNNEL_HOSTNAME",
        "TUNNEL_NAME",
        "TUNNEL_TOKEN",
        "TUNNEL_TRANSPORT_PROTOCOL",
    ] {
        command.env_remove(variable);
    }
}

fn validate_openai_tunnel_id(value: &str) -> Result<()> {
    let valid = value.strip_prefix("tunnel_").is_some_and(|suffix| {
        suffix.len() == 32
            && suffix
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    });
    if !valid {
        bail!("OpenAI tunnel id must match tunnel_<32 lowercase letters or digits>")
    }
    Ok(())
}

fn validate_local_mcp_url(value: &str) -> Result<String> {
    let value = value.trim();
    if value.is_empty()
        || value
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
    {
        bail!("OpenAI tunnel MCP endpoint must be a loopback HTTP URL")
    }
    let parsed = url::Url::parse(value)
        .map_err(|_| anyhow::anyhow!("OpenAI tunnel MCP endpoint must be a loopback HTTP URL"))?;
    let host = parsed
        .host_str()
        .context("OpenAI tunnel MCP endpoint must have a loopback host")?;
    let ip = host
        .parse::<IpAddr>()
        .map_err(|_| anyhow::anyhow!("OpenAI tunnel MCP endpoint must use a loopback IP"))?;
    if !ip.is_loopback()
        || !matches!(parsed.scheme(), "http" | "https")
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || parsed.port().is_none_or(|port| port == 0)
    {
        bail!("OpenAI tunnel MCP endpoint must be a loopback HTTP URL")
    }
    Ok(value.to_owned())
}

fn openai_tunnel_config(mcp_url: &Path) -> String {
    format!(
        "config_version: 1\nmcp:\n  server_urls:\n    - channel: main\n      url: '{}'\n",
        yaml_quote(&format!("file:{}", mcp_url.to_string_lossy())),
    )
}

fn yaml_quote(value: &str) -> String {
    value.replace('\'', "''")
}

fn safe_client_version(output: &Output) -> Result<Option<ValidatedTunnelClientVersion>> {
    let text = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let version = prodex_kernel::rich::super_expose_tunnel_supported_version(
        &text,
        OPENAI_TUNNEL_CLIENT_MINIMUM_VERSION,
    )
    .map_err(|error| {
        anyhow::anyhow!("failed to validate tunnel-client version output: {error:?}")
    })?;
    Ok(version.map(|version| ValidatedTunnelClientVersion(version.to_owned())))
}

fn wait_for_openai_tunnel_ready(
    child: &mut std::process::Child,
    health_url_path: &Path,
    cancelled: &dyn Fn() -> bool,
) -> Result<String> {
    let deadline = Instant::now() + OPENAI_TUNNEL_CLIENT_READY_TIMEOUT;
    let mut health = None;
    loop {
        if cancelled() {
            bail!("OpenAI Secure MCP Tunnel startup cancelled")
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                bail!(
                    "tunnel-client exited before local readiness (status {})",
                    exit_status_label(status)
                )
            }
            Ok(None) => {}
            Err(error) => return Err(error).context("failed to inspect tunnel-client startup"),
        }
        if health.is_none()
            && let Some(base_url) = read_health_base_url(health_url_path)?
        {
            let client = Client::builder()
                .no_proxy()
                .timeout(OPENAI_TUNNEL_HEALTH_REQUEST_TIMEOUT)
                .redirect(reqwest::redirect::Policy::none())
                .build()
                .context("failed to initialize tunnel-client health probe")?;
            health = Some((client, base_url));
        }
        if let Some((client, base_url)) = health.as_ref()
            && tunnel_health_ready(client, base_url)
        {
            ensure_openai_tunnel_child_alive(
                child,
                "failed to inspect tunnel-client after readiness",
                " completed",
            )?;
            return Ok(base_url.clone());
        }
        if Instant::now() >= deadline {
            ensure_openai_tunnel_child_alive(
                child,
                "failed to inspect tunnel-client after readiness deadline",
                "",
            )?;
            bail!(
                "tunnel-client did not become locally ready within {} seconds; verify outbound HTTPS/TCP 443, tunnel permissions, and the configured MCP endpoint",
                OPENAI_TUNNEL_CLIENT_READY_TIMEOUT.as_secs()
            )
        }
        thread::sleep(OPENAI_TUNNEL_CLIENT_READY_POLL);
    }
}

fn ensure_openai_tunnel_child_alive(
    child: &mut std::process::Child,
    context: &'static str,
    completed_suffix: &str,
) -> Result<()> {
    if let Some(status) = child.try_wait().context(context)? {
        bail!(
            "tunnel-client exited before local readiness{completed_suffix} (status {})",
            exit_status_label(status)
        )
    }
    Ok(())
}

fn read_health_base_url(path: &Path) -> Result<Option<String>> {
    let Some(bytes) =
        secret_store::read_private_file_bounded(path, OPENAI_TUNNEL_HEALTH_URL_MAX_BYTES)
            .context("failed to read tunnel-client health URL file")?
    else {
        return Ok(None);
    };
    let value = std::str::from_utf8(&bytes)
        .map_err(|_| anyhow::anyhow!("tunnel-client health URL file is not valid UTF-8"))?;
    if value.trim().is_empty() {
        return Ok(None);
    }
    parse_health_base_url(value).map(Some)
}

fn parse_health_base_url(raw: &str) -> Result<String> {
    let value = raw.trim().trim_end_matches('/');
    if value.is_empty()
        || value
            .chars()
            .any(|character| character.is_control() || character.is_whitespace())
    {
        bail!("tunnel-client health URL must be a loopback HTTP base URL")
    }
    let parsed = url::Url::parse(value).map_err(|_| {
        anyhow::anyhow!("tunnel-client health URL must be a loopback HTTP base URL")
    })?;
    let host = parsed
        .host_str()
        .context("tunnel-client health URL must have a loopback host")?;
    let ip = host
        .parse::<IpAddr>()
        .map_err(|_| anyhow::anyhow!("tunnel-client health URL must use a loopback IP"))?;
    if !ip.is_loopback()
        || parsed.scheme() != "http"
        || !parsed.username().is_empty()
        || parsed.password().is_some()
        || parsed.query().is_some()
        || parsed.fragment().is_some()
        || !matches!(parsed.path(), "" | "/")
        || parsed.port().is_none_or(|port| port == 0)
    {
        bail!("tunnel-client health URL must be a loopback HTTP base URL")
    }
    Ok(value.to_owned())
}

fn tunnel_health_ready(client: &Client, base_url: &str) -> bool {
    ["/healthz", "/readyz"].into_iter().all(|path| {
        client
            .get(format!("{base_url}{path}"))
            .send()
            .is_ok_and(|response| response.status().is_success())
    })
}

fn exit_status_label(status: std::process::ExitStatus) -> String {
    status
        .code()
        .map_or_else(|| "signal".to_string(), |code| code.to_string())
}

fn stop_child(child: &mut std::process::Child) {
    let _ = crate::terminate_child_process_tree(child, true);
    let deadline = Instant::now() + OPENAI_TUNNEL_CLIENT_SHUTDOWN_TIMEOUT;
    while Instant::now() < deadline {
        if child.try_wait().ok().flatten().is_some() {
            return;
        }
        thread::sleep(Duration::from_millis(20));
    }
    if child.try_wait().ok().flatten().is_none() {
        let _ = child.kill();
        let _ = child.wait();
    }
}

#[cfg(test)]
mod version_policy_tests {
    use super::*;

    #[test]
    fn accepts_minimum_latest_and_future_stable_official_builds() {
        for (value, expected) in [
            (
                "0.0.13+4b5267f823be0b046bb883aacb51603cfde3a0ea (git sha: 4b5267f823be0b046bb883aacb51603cfde3a0ea)",
                "0.0.13",
            ),
            (
                "0.0.15+a390c168ff1b2d14e73a95991c186c6aba3ff5a0 (git sha: a390c168ff1b2d14e73a95991c186c6aba3ff5a0)",
                "0.0.15",
            ),
            (
                "0.0.16+5f99daabd4aa4a77049e6d81d54a0d8c18335397 (git sha: 5f99daabd4aa4a77049e6d81d54a0d8c18335397)",
                "0.0.16",
            ),
            (
                "0.0.17+1111111111111111111111111111111111111111 (git sha: 1111111111111111111111111111111111111111)",
                "0.0.17",
            ),
            (
                "0.0.18+274a5588414819f063d27100a4fb1096aae3830f (git sha: 274a5588414819f063d27100a4fb1096aae3830f)",
                "0.0.18",
            ),
            (
                "0.0.19+01d67bb4da0d8359b808b4761f8db171ab682cd7 (git sha: 01d67bb4da0d8359b808b4761f8db171ab682cd7)",
                "0.0.19",
            ),
            (
                "0.0.20+c2144b0904980bcbae2636cdca4f4167e9818e0b (git sha: c2144b0904980bcbae2636cdca4f4167e9818e0b)",
                "0.0.20",
            ),
            (
                "0.0.21+714f2d67844b660af25754f1d19b0360b346b13b (git sha: 714f2d67844b660af25754f1d19b0360b346b13b)",
                "0.0.21",
            ),
            (
                "0.0.22+a6b1820911559da47f763c0b5e3651eb63702288 (git sha: a6b1820911559da47f763c0b5e3651eb63702288)",
                "0.0.22",
            ),
            (
                "0.0.23+72a71696e39463b60e1b9a9eb87fe98d75c3aec1 (git sha: 72a71696e39463b60e1b9a9eb87fe98d75c3aec1)",
                "0.0.23",
            ),
        ] {
            assert_eq!(
                prodex_kernel::rich::super_expose_tunnel_supported_version(
                    value,
                    OPENAI_TUNNEL_CLIENT_MINIMUM_VERSION
                ),
                Ok(Some(expected))
            );
        }
    }

    #[test]
    fn static_key_tunnel_child_does_not_inherit_aws_identity_configuration() {
        let mut command = Command::new("tunnel-client-not-launched");
        let identity_variables = [
            "CONTROL_PLANE_AWS_IDENTITY_PROVIDER_ID",
            "CONTROL_PLANE_AWS_SERVICE_ACCOUNT_ID",
        ];
        for variable in identity_variables {
            command.env(variable, "synthetic-inherited-identity");
        }
        command.env("PATH", "synthetic-search-path");
        remove_inherited_tunnel_configuration(&mut command);
        let overrides = command
            .get_envs()
            .collect::<std::collections::BTreeMap<_, _>>();
        for variable in identity_variables {
            assert_eq!(
                overrides.get(std::ffi::OsStr::new(variable)),
                Some(&None),
                "static-key startup must explicitly remove conflicting {variable}",
            );
        }
        assert_eq!(
            overrides.get(std::ffi::OsStr::new("PATH")),
            Some(&Some(std::ffi::OsStr::new("synthetic-search-path"))),
            "identity isolation must not clear unrelated process configuration",
        );
    }

    #[test]
    fn http_tunnel_child_does_not_inherit_other_transport_configuration() {
        let mut command = Command::new("tunnel-client-not-launched");
        let variables = [
            ("MCP_STDIO_FAILURE_POLICY", "unrelated-stdio-policy"),
            ("HARPOON_OAUTH_FORWARD_ORIGINS", "https://auth.example.com"),
            ("CONTROL_PLANE_RESIDENCY", "eu"),
            ("CONTROL_PLANE_TUNNEL_BASE_PATH", "/unrelated-tunnels"),
            ("CONTROL_PLANE_EXIT_ON_REQUIRED_UPGRADE", "true"),
            ("MCP_OAUTH_DISCOVERY", "disabled"),
            ("ADMIN_UI_ENABLED", "true"),
            ("OPEN_WEB_UI", "true"),
            ("ALLOW_REMOTE_UI", "true"),
            ("ADMIN_UI_BASE_PATH", "/unrelated-tunnel"),
            ("ADMIN_UI_PUBLIC_ORIGIN", "https://admin.example.com"),
        ];
        for (variable, value) in variables {
            command.env(variable, value);
        }
        command.env("PATH", "synthetic-search-path");
        command.env("HTTPS_PROXY", "http://proxy.example.com:8080");
        command.env("NO_PROXY", "localhost,127.0.0.1");
        remove_inherited_tunnel_configuration(&mut command);
        let overrides = command
            .get_envs()
            .collect::<std::collections::BTreeMap<_, _>>();
        for (variable, _) in variables {
            assert_eq!(
                overrides.get(std::ffi::OsStr::new(variable)),
                Some(&None),
                "the HTTP tunnel must isolate inherited {variable}",
            );
        }
        assert_eq!(
            overrides.get(std::ffi::OsStr::new("HTTPS_PROXY")),
            Some(&Some(std::ffi::OsStr::new("http://proxy.example.com:8080")))
        );
        assert_eq!(
            overrides.get(std::ffi::OsStr::new("NO_PROXY")),
            Some(&Some(std::ffi::OsStr::new("localhost,127.0.0.1")))
        );
        assert_eq!(
            overrides.get(std::ffi::OsStr::new("PATH")),
            Some(&Some(std::ffi::OsStr::new("synthetic-search-path"))),
        );
    }

    #[test]
    fn tunnel_id_requires_32_lowercase_ascii_letters_or_digits() {
        assert!(validate_openai_tunnel_id(&format!("tunnel_{}", "a0".repeat(16))).is_ok());
        for suffix in [
            "a".repeat(31),
            "A".repeat(32),
            "é".repeat(16),
            "a".repeat(129),
        ] {
            assert!(validate_openai_tunnel_id(&format!("tunnel_{suffix}")).is_err());
        }
    }

    #[test]
    fn rejects_old_prerelease_or_malformed_tunnel_client_versions() {
        for value in [
            "0.0.12+1111111111111111111111111111111111111111 (git sha: 1111111111111111111111111111111111111111)",
            "0.0.15-rc.1+1111111111111111111111111111111111111111 (git sha: 1111111111111111111111111111111111111111)",
            "0.0.15+1111111111111111111111111111111111111111 (git sha: 2222222222222222222222222222222222222222)",
            "0.0.15",
        ] {
            assert_eq!(
                prodex_kernel::rich::super_expose_tunnel_supported_version(
                    value,
                    OPENAI_TUNNEL_CLIENT_MINIMUM_VERSION
                ),
                Ok(None),
                "{value}"
            );
        }
    }
}
