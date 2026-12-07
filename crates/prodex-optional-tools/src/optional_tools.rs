use crate::discovery::{
    managed_optimizer_command_candidates, managed_optimizer_roots, path_dirs_from_env,
};
use anyhow::{Context, Result};
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io::{BufReader, Read as _};
use std::path::{Path, PathBuf};
use std::str::FromStr;
use std::time::{Duration, Instant};

#[path = "codebase_memory.rs"]
mod codebase_memory;
#[path = "launch_resolution.rs"]
mod launch_resolution;
#[path = "optional_tools/ponytail.rs"]
mod ponytail;

const MAX_EXECUTABLE_DIGEST_BYTES: u64 = 512 * 1024 * 1024;
const TOOL_PROBE_TIMEOUT: Duration = Duration::from_secs(5);
// --no-install alone may still refresh registry metadata and stall an otherwise
// usable cached package. Prefer its cache while preserving cold-cache bootstrap.
const PLAYWRIGHT_MCP_PROBE_ARGS: [&str; 4] = [
    "--prefer-offline",
    "--no-install",
    crate::PLAYWRIGHT_MCP_PACKAGE,
    "--version",
];

#[path = "optional_tools/probe_version.rs"]
mod probe_version;
use crate::version_policy::{OptionalToolProbeVersion, optional_tool_probe_version};
use probe_version::validate_minimum_probe_version;

fn probe_version_line(program: &Path, args: &[&str]) -> Result<String> {
    let output = crate::process::probe_command(program, args, TOOL_PROBE_TIMEOUT)?;
    anyhow::ensure!(
        output.status.success(),
        "version check exited with {}: {}",
        output.status,
        probe_first_line(&output).unwrap_or_else(|_| "invalid UTF-8 diagnostic".to_string())
    );
    probe_first_line(&output)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OptionalToolId {
    Rtk,
    CodebaseMemoryMcp,
    PlaywrightMcp,
    Ponytail,
    Presidio,
}

impl OptionalToolId {
    pub const ALL: [Self; 5] = [
        Self::Rtk,
        Self::CodebaseMemoryMcp,
        Self::PlaywrightMcp,
        Self::Ponytail,
        Self::Presidio,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Rtk => "rtk",
            Self::CodebaseMemoryMcp => "codebase-memory-mcp",
            Self::PlaywrightMcp => "playwright-mcp",
            Self::Ponytail => "ponytail",
            Self::Presidio => "presidio",
        }
    }
}

impl fmt::Display for OptionalToolId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl FromStr for OptionalToolId {
    type Err = String;

    fn from_str(value: &str) -> std::result::Result<Self, Self::Err> {
        let name = value.trim();
        if name.eq_ignore_ascii_case("cbm") || name.eq_ignore_ascii_case("codebase-memory") {
            return Ok(Self::CodebaseMemoryMcp);
        }
        if name.eq_ignore_ascii_case("playwright") {
            return Ok(Self::PlaywrightMcp);
        }
        Self::ALL
            .into_iter()
            .find(|id| name.eq_ignore_ascii_case(id.as_str()))
            .ok_or_else(|| format!("unknown optional tool {value}"))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolKind {
    Command,
    CodexPlugin,
    McpServer,
    Service,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ToolCapability {
    ShellCompression,
    StructuralNavigation,
    BrowserAutomation,
    SimplicityReview,
    Redaction,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ToolDescriptor {
    pub id: OptionalToolId,
    pub kind: ToolKind,
    pub capabilities: &'static [ToolCapability],
}

pub fn optional_tool_descriptor(id: OptionalToolId) -> ToolDescriptor {
    use ToolCapability as Capability;
    use ToolKind as Kind;

    let (kind, capability) = match id {
        OptionalToolId::Rtk => (Kind::Command, &[Capability::ShellCompression]),
        OptionalToolId::CodebaseMemoryMcp => (Kind::McpServer, &[Capability::StructuralNavigation]),
        OptionalToolId::PlaywrightMcp => (Kind::McpServer, &[Capability::BrowserAutomation]),
        OptionalToolId::Ponytail => (Kind::CodexPlugin, &[Capability::SimplicityReview]),
        OptionalToolId::Presidio => (Kind::Service, &[Capability::Redaction]),
    };
    ToolDescriptor {
        id,
        kind,
        capabilities: capability,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolDiscoverySource {
    ManagedRoot,
    Path,
    LocalService,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub struct ResolvedTool {
    pub descriptor: ToolDescriptor,
    pub source: ToolDiscoverySource,
    pub path: Option<PathBuf>,
    pub version: Option<String>,
    pub digest: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToolHealthStatus {
    Installed,
    Missing,
    Invalid,
    Degraded,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolHealth {
    pub id: OptionalToolId,
    pub status: ToolHealthStatus,
    pub source: Option<ToolDiscoverySource>,
    pub path: Option<PathBuf>,
    pub version: Option<String>,
    pub digest: Option<String>,
    pub can_activate: bool,
    pub detail: String,
}

impl ToolHealth {
    pub(crate) fn installed(tool: ResolvedTool) -> Self {
        Self {
            id: tool.descriptor.id,
            status: ToolHealthStatus::Installed,
            source: Some(tool.source),
            path: tool.path,
            version: tool.version,
            digest: tool.digest,
            can_activate: true,
            detail: "installed and validated".to_string(),
        }
    }

    pub(crate) fn missing(id: OptionalToolId, detail: impl Into<String>) -> Self {
        Self {
            id,
            status: ToolHealthStatus::Missing,
            source: None,
            path: None,
            version: None,
            digest: None,
            can_activate: false,
            detail: detail.into(),
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OptionalToolSet(BTreeSet<OptionalToolId>);

impl OptionalToolSet {
    pub fn super_defaults() -> Self {
        Self(
            OptionalToolId::ALL
                .into_iter()
                .filter(|id| *id != OptionalToolId::Presidio)
                .collect(),
        )
    }

    pub fn insert(&mut self, id: OptionalToolId) -> bool {
        self.0.insert(id)
    }

    pub fn remove(&mut self, id: OptionalToolId) -> bool {
        self.0.remove(&id)
    }

    pub fn contains(&self, id: OptionalToolId) -> bool {
        self.0.contains(&id)
    }

    pub fn iter(&self) -> impl Iterator<Item = OptionalToolId> + '_ {
        self.0.iter().copied()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl FromIterator<OptionalToolId> for OptionalToolSet {
    fn from_iter<T: IntoIterator<Item = OptionalToolId>>(iter: T) -> Self {
        Self(iter.into_iter().collect())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolActivation {
    pub tool: ResolvedTool,
    pub required: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolActivationPlan {
    pub activations: Vec<ToolActivation>,
    pub unavailable: Vec<ToolHealth>,
}

pub fn resolve_optional_tools(
    selected: &OptionalToolSet,
    required: &OptionalToolSet,
) -> ToolActivationPlan {
    resolve_optional_tool_plan(selected, required, ToolCheck::Full)
}

#[derive(Clone, Copy)]
enum ToolCheck {
    Full,
    Launch,
}

fn resolve_optional_tool_plan(
    selected: &OptionalToolSet,
    required: &OptionalToolSet,
    check: ToolCheck,
) -> ToolActivationPlan {
    let mut plan = ToolActivationPlan::default();
    for id in selected.iter() {
        let started = Instant::now();
        let required = required.contains(id);
        let check = if required { ToolCheck::Full } else { check };
        let health = tool_status(id, check);
        if health.status == ToolHealthStatus::Installed {
            plan.activations.push(ToolActivation {
                tool: ResolvedTool {
                    descriptor: optional_tool_descriptor(id),
                    source: health.source.unwrap_or(ToolDiscoverySource::ManagedRoot),
                    path: health.path,
                    version: health.version,
                    digest: health.digest,
                },
                required,
            });
        } else {
            plan.unavailable.push(health);
        }
        emit_optional_tool_timing(id, started);
    }
    plan
}

pub use launch_resolution::resolve_optional_tools_for_launch;

fn emit_optional_tool_timing(id: OptionalToolId, started: Instant) {
    if std::env::var_os("PRODEX_RUNTIME_TIMINGS").is_some() {
        eprintln!(
            "prodex_runtime_timing stage=startup.optional_tool.{id}_ms duration_ms={}",
            started.elapsed().as_secs_f64() * 1000.0
        );
    }
}

pub fn optional_tool_status(id: OptionalToolId) -> ToolHealth {
    tool_status(id, ToolCheck::Full)
}

fn tool_status(id: OptionalToolId, check: ToolCheck) -> ToolHealth {
    match id {
        OptionalToolId::Rtk => command_tool_status(id, "rtk", check),
        OptionalToolId::CodebaseMemoryMcp => command_tool_status(id, "codebase-memory-mcp", check),
        OptionalToolId::PlaywrightMcp => playwright_tool_status(),
        OptionalToolId::Ponytail => ponytail::tool_status(find_path_command("node")),
        OptionalToolId::Presidio => ToolHealth {
            id,
            status: ToolHealthStatus::Degraded,
            source: Some(ToolDiscoverySource::LocalService),
            path: None,
            version: None,
            digest: None,
            can_activate: false,
            detail: "service health is resolved by prodex doctor".to_string(),
        },
    }
}

fn command_tool_status(id: OptionalToolId, command: &str, check: ToolCheck) -> ToolHealth {
    let roots = managed_optimizer_roots();
    for root in &roots {
        for candidate in managed_optimizer_command_candidates(root, command) {
            if candidate.is_file() {
                return resolved_managed_command(id, root, candidate, check)
                    .map(ToolHealth::installed)
                    .unwrap_or_else(|error| invalid_tool(id, error));
            }
        }
    }
    for root in path_dirs_from_env() {
        let candidate = root.join(command);
        if candidate.is_file() {
            return check
                .resolve_command(id, candidate, ToolDiscoverySource::Path)
                .map(ToolHealth::installed)
                .unwrap_or_else(|error| invalid_tool(id, error));
        }
        #[cfg(windows)]
        for suffix in ["exe", "cmd", "bat"] {
            let candidate = root.join(format!("{command}.{suffix}"));
            if candidate.is_file() {
                return check
                    .resolve_command(id, candidate, ToolDiscoverySource::Path)
                    .map(ToolHealth::installed)
                    .unwrap_or_else(|error| invalid_tool(id, error));
            }
        }
    }
    ToolHealth::missing(
        id,
        format!("{command} was not found in managed roots or PATH"),
    )
}

impl ToolCheck {
    fn resolve_command(
        self,
        id: OptionalToolId,
        path: PathBuf,
        source: ToolDiscoverySource,
    ) -> Result<ResolvedTool> {
        match self {
            Self::Full => resolved_command_tool(id, path, source, &["--version"]),
            Self::Launch => resolved_command_tool_for_launch(id, path, source),
        }
    }
}

fn playwright_tool_status() -> ToolHealth {
    let id = OptionalToolId::PlaywrightMcp;
    let Some(node) = find_path_command("node") else {
        return ToolHealth::missing(id, "Node.js 18+ was not found on PATH");
    };
    let node_output = match crate::process::probe_command(&node, &["--version"], TOOL_PROBE_TIMEOUT)
    {
        Ok(output) if output.status.success() => output,
        Ok(output) => {
            return invalid_tool(
                id,
                anyhow::anyhow!("Node.js version check exited with {}", output.status),
            );
        }
        Err(error) => return invalid_tool(id, error),
    };
    let node_version = match probe_first_line(&node_output) {
        Ok(version) => version,
        Err(error) => return invalid_tool(id, error),
    };
    let major = node_version
        .trim_start_matches('v')
        .split('.')
        .next()
        .and_then(|value| value.parse::<u64>().ok());
    let Some(major) = major.filter(|major| *major >= 18) else {
        return ToolHealth::missing(id, format!("Node.js 18+ is required; found {node_version}"));
    };
    let Some(npx) = find_path_command("npx") else {
        return ToolHealth::missing(id, "npx was not found on PATH");
    };
    match resolved_command_tool(
        id,
        npx,
        ToolDiscoverySource::Path,
        &PLAYWRIGHT_MCP_PROBE_ARGS,
    ) {
        Ok(tool) => {
            if major < 20
                && let Some(version) = tool.version.as_deref()
                && matches!(
                    optional_tool_probe_version(version, "0.0.86")
                        .expect("validated Playwright MCP version can be compared"),
                    OptionalToolProbeVersion::Supported(_)
                )
            {
                return invalid_tool(
                    id,
                    anyhow::anyhow!(
                        "Playwright MCP {version} requires Node.js 20+; found {node_version}"
                    ),
                );
            }
            ToolHealth::installed(tool)
        }
        Err(error) => playwright_probe_failure(error),
    }
}

pub(super) fn playwright_probe_failure(error: anyhow::Error) -> ToolHealth {
    let detail = error.to_string();
    let incompatible = b" is too old";
    if detail
        .as_bytes()
        .windows(incompatible.len())
        .any(|part| part.eq_ignore_ascii_case(incompatible))
    {
        return invalid_tool(OptionalToolId::PlaywrightMcp, error);
    }
    ToolHealth::missing(
        OptionalToolId::PlaywrightMcp,
        format!(
            "Playwright MCP is not installed or is currently unavailable; install/update @playwright/mcp {} or newer (latest stable reference: {}, requires Node.js 20+)",
            crate::PLAYWRIGHT_MCP_MINIMUM_SUPPORTED_VERSION,
            crate::PLAYWRIGHT_MCP_LATEST_STABLE_REFERENCE,
        ),
    )
}

fn find_path_command(command: &str) -> Option<PathBuf> {
    for root in path_dirs_from_env() {
        #[cfg(windows)]
        for suffix in ["exe", "cmd", "bat"] {
            let candidate = root.join(format!("{command}.{suffix}"));
            if candidate.is_file() {
                return Some(candidate);
            }
        }
        let candidate = root.join(command);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    None
}

fn resolved_managed_command(
    id: OptionalToolId,
    root: &Path,
    path: PathBuf,
    check: ToolCheck,
) -> Result<ResolvedTool> {
    let program = validated_managed_tool_file(root, &path)?;
    check.resolve_command(id, program, ToolDiscoverySource::ManagedRoot)
}

// Confinement is checked before executing version/health probes. A rejected
// symlink must never run code outside the managed installation root.
fn validated_managed_tool_file(root: &Path, path: &Path) -> Result<PathBuf> {
    let metadata = fs::symlink_metadata(root)
        .with_context(|| format!("failed to inspect {}", root.display()))?;
    anyhow::ensure!(
        metadata.is_dir() && !metadata.file_type().is_symlink(),
        "optional-tool root {} must be a real directory",
        root.display()
    );
    let root = root.canonicalize()?;
    let program = validated_tool_file(path)?;
    anyhow::ensure!(
        program.starts_with(&root) && program != root,
        "managed optional-tool command escapes {}",
        root.display()
    );
    Ok(program)
}

fn resolved_command_tool(
    id: OptionalToolId,
    path: PathBuf,
    source: ToolDiscoverySource,
    args: &[&str],
) -> Result<ResolvedTool> {
    let program = validated_tool_file(&path)?;
    let output = crate::process::probe_command(&program, args, TOOL_PROBE_TIMEOUT)?;
    anyhow::ensure!(
        output.status.success(),
        "{} health check exited with {}: {}",
        id,
        output.status,
        probe_first_line(&output).unwrap_or_else(|_| "invalid UTF-8 diagnostic".to_string())
    );
    let version = probe_first_line(&output)?;
    match id {
        OptionalToolId::Rtk => {
            validate_minimum_probe_version(id, &version)?;
        }
        OptionalToolId::CodebaseMemoryMcp => {
            codebase_memory::validate_version(&version)?;
            codebase_memory::validate_daemon(&program)?;
        }
        OptionalToolId::PlaywrightMcp => {
            validate_minimum_probe_version(id, &version)?;
        }
        _ => {}
    }
    let digest = sha256_file(&program, MAX_EXECUTABLE_DIGEST_BYTES)?;
    Ok(ResolvedTool {
        descriptor: optional_tool_descriptor(id),
        source,
        path: Some(program),
        version: Some(version),
        digest: Some(digest),
    })
}

fn resolved_command_tool_for_launch(
    id: OptionalToolId,
    path: PathBuf,
    source: ToolDiscoverySource,
) -> Result<ResolvedTool> {
    let program = validated_tool_file(&path)?;
    let version = match id {
        OptionalToolId::Rtk | OptionalToolId::CodebaseMemoryMcp => {
            let line = probe_version_line(&program, &["--version"])?;
            if id == OptionalToolId::CodebaseMemoryMcp {
                codebase_memory::validate_version(&line)?;
            } else {
                validate_minimum_probe_version(id, &line)?;
            }
            Some(line)
        }
        _ => None,
    };
    Ok(ResolvedTool {
        descriptor: optional_tool_descriptor(id),
        source,
        path: Some(program),
        version,
        digest: None,
    })
}

fn probe_first_line(output: &crate::process::ProbeOutput) -> Result<String> {
    let stdout = std::str::from_utf8(&output.stdout).context("probe stdout was not UTF-8")?;
    let stderr = std::str::from_utf8(&output.stderr).context("probe stderr was not UTF-8")?;
    let line = stdout
        .lines()
        .chain(stderr.lines())
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("available");
    let suffix = if output.truncated {
        " (output truncated)"
    } else {
        ""
    };
    Ok(format!("{line}{suffix}"))
}

fn validated_tool_file(path: &Path) -> Result<PathBuf> {
    let path = path
        .canonicalize()
        .with_context(|| format!("failed to canonicalize {}", path.display()))?;
    let metadata = fs::metadata(&path)?;
    if !metadata.is_file() || metadata.len() > MAX_EXECUTABLE_DIGEST_BYTES {
        anyhow::bail!("{} is not a bounded regular file", path.display());
    }
    Ok(path)
}

fn invalid_tool(id: OptionalToolId, error: anyhow::Error) -> ToolHealth {
    ToolHealth {
        id,
        status: ToolHealthStatus::Invalid,
        source: None,
        path: None,
        version: None,
        digest: None,
        can_activate: false,
        detail: error.to_string(),
    }
}

fn sha256_file(path: &Path, limit: u64) -> Result<String> {
    let file =
        fs::File::open(path).with_context(|| format!("failed to read {}", path.display()))?;
    let mut reader = BufReader::new(file).take(limit.saturating_add(1));
    let mut hasher = Sha256::new();
    let mut buffer = [0_u8; 64 * 1024];
    let mut total = 0_u64;
    loop {
        let read = reader
            .read(&mut buffer)
            .with_context(|| format!("failed to read {}", path.display()))?;
        if read == 0 {
            break;
        }
        total += read as u64;
        anyhow::ensure!(total <= limit, "{} is too large", path.display());
        hasher.update(&buffer[..read]);
    }
    Ok(hex_digest(&hasher.finalize()))
}

pub(crate) fn hex_digest(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut encoded = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        encoded.push(char::from(HEX[usize::from(byte >> 4)]));
        encoded.push(char::from(HEX[usize::from(byte & 0xf)]));
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_playwright_package_is_optional_but_incompatible_install_is_invalid() {
        let missing = playwright_probe_failure(anyhow::anyhow!(
            "playwright-mcp health check exited with exit status: 1: npm error npx canceled due to missing packages and no YES option"
        ));
        assert_eq!(missing.status, ToolHealthStatus::Missing);
        assert!(missing.detail.contains("Playwright MCP is not installed"));

        let incompatible =
            playwright_probe_failure(anyhow::anyhow!("playwright-mcp 0.0.78 IS TOO OLD"));
        assert_eq!(incompatible.status, ToolHealthStatus::Invalid);
    }

    #[test]
    fn command_version_policy_accepts_minimum_and_future_stable_releases() {
        assert!(validate_minimum_probe_version(OptionalToolId::Rtk, "rtk 0.46.0").is_ok());
        assert!(validate_minimum_probe_version(OptionalToolId::Rtk, "rtk 9.1.0").is_ok());
        assert!(
            validate_minimum_probe_version(OptionalToolId::PlaywrightMcp, "Version 3.4.5").is_ok()
        );
        let error = validate_minimum_probe_version(OptionalToolId::Rtk, "rtk 0.45.9").unwrap_err();
        assert!(
            error
                .to_string()
                .contains("Update rtk to the latest stable release")
        );
    }

    #[test]
    fn digest_formatting_uses_lowercase_hex_at_the_optional_tools_boundary() {
        assert_eq!(hex_digest(&[0, 1, 0xab, 0xff]), "0001abff");
        let every_byte = (0..=255).map(|n| n as u8).collect::<Vec<_>>();
        let encoded = hex_digest(&every_byte);
        assert_eq!(encoded.len(), 512);
        let (pairs, remainder) = encoded.as_bytes().as_chunks::<2>();
        assert!(
            remainder.is_empty(),
            "each digest byte must occupy two hex digits"
        );
        for (i, chunk) in pairs.iter().enumerate() {
            assert_eq!(
                chunk,
                format!("{:02x}", every_byte[i]).as_bytes(),
                "byte index={i}"
            );
        }
        assert_eq!(hex_digest(&[]), "");
        assert_eq!(hex_digest(&[0xff; 32]), "ff".repeat(32));
    }
}
