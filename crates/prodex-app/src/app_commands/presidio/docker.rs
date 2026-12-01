use anyhow::{Context, Result, bail};
use semver::Version;
use serde_json::Value;
use std::env;
use std::process::Command;
use std::time::Duration;

#[cfg(test)]
#[path = "docker_policy_tests.rs"]
mod policy_tests;

pub(super) const PRESIDIO_ANALYZER_CONTAINER: &str = "presidio-analyzer";
pub(super) const PRESIDIO_ANONYMIZER_CONTAINER: &str = "presidio-anonymizer";
pub(super) const PRESIDIO_ANALYZER_IMAGE: &str = "ghcr.io/data-privacy-stack/presidio-analyzer:2.2.366@sha256:036d2f9b3c274fb36497383acef8f2d5aea528a014801c2c3040fb067990c79c";
pub(super) const PRESIDIO_ANONYMIZER_IMAGE: &str = "ghcr.io/data-privacy-stack/presidio-anonymizer:2.2.366@sha256:b4d9ec900135c694b84353e03e1abd5127ccdfcd916d32db73002c28f0eaddc7";
pub(super) const PRESIDIO_ANALYZER_IMAGE_ENV: &str = "PRODEX_PRESIDIO_ANALYZER_IMAGE";
pub(super) const PRESIDIO_ANONYMIZER_IMAGE_ENV: &str = "PRODEX_PRESIDIO_ANONYMIZER_IMAGE";
const PRESIDIO_MANAGED_LABEL: &str = "com.prodex.presidio.managed";
const PRESIDIO_SERVICE_LABEL: &str = "com.prodex.presidio.service";
const PRESIDIO_DOCKER_TIMEOUT: Duration = Duration::from_secs(300);
const PRESIDIO_DOCKER_OUTPUT_MAX_BYTES: usize = 1024 * 1024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PresidioContainerChange {
    Started,
    Created,
}

pub(super) fn presidio_analyzer_image() -> Result<String> {
    resolve_presidio_image(
        PRESIDIO_ANALYZER_IMAGE_ENV,
        "analyzer",
        PRESIDIO_ANALYZER_IMAGE,
    )
}

pub(super) fn presidio_anonymizer_image() -> Result<String> {
    resolve_presidio_image(
        PRESIDIO_ANONYMIZER_IMAGE_ENV,
        "anonymizer",
        PRESIDIO_ANONYMIZER_IMAGE,
    )
}

fn resolve_presidio_image(variable: &str, service: &str, default: &str) -> Result<String> {
    let image = env::var(variable).unwrap_or_else(|_| default.to_string());
    validate_presidio_image(&image, service)?;
    Ok(image)
}

fn validate_presidio_image(image: &str, service: &str) -> Result<()> {
    let prefix = format!("ghcr.io/data-privacy-stack/presidio-{service}:");
    let tagged = image.strip_prefix(&prefix).with_context(|| {
        format!("Presidio {service} image must use the official {prefix}<version> image")
    })?;
    let (version_text, digest) = tagged
        .split_once('@')
        .map_or((tagged, None), |(version, digest)| (version, Some(digest)));
    let version = Version::parse(version_text).map_err(|_| {
        anyhow::anyhow!("Presidio {service} image has invalid version {version_text}")
    })?;
    let minimum_text = prodex_optional_tools::PRESIDIO_MINIMUM_SUPPORTED_VERSION;
    let minimum = Version::parse(minimum_text)
        .ok()
        .filter(|version| version.pre.is_empty() && version.build.is_empty())
        .context("invalid Prodex Presidio minimum supported version")?;
    if !version.pre.is_empty() || version.cmp_precedence(&minimum).is_lt() {
        let latest = prodex_optional_tools::PRESIDIO_LATEST_STABLE_REFERENCE;
        bail!(
            "Presidio {service} {version_text} is incompatible; Prodex requires {minimum_text} or newer. Update Presidio to the latest stable release (release-qualified reference: {latest})"
        );
    }
    if let Some(digest) = digest {
        let Some(hex) = digest.strip_prefix("sha256:") else {
            bail!("Presidio {service} image digest must use sha256");
        };
        if hex.len() != 64 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
            bail!("Presidio {service} image digest must be a 64-character SHA-256");
        }
    }
    Ok(())
}

pub(super) fn docker_available() -> bool {
    let mut command = Command::new("docker");
    command.arg("version");
    crate::command_probe_output(&mut command, "Docker version probe")
        .is_ok_and(|output| output.status.success())
}

pub(super) fn ensure_presidio_container(
    name: &str,
    image: &str,
    host_port: &str,
) -> Result<Option<PresidioContainerChange>> {
    if let Some(container) = inspect_presidio_container(name)? {
        validate_presidio_container(&container, name, host_port)?;
        if container
            .pointer("/State/Running")
            .and_then(serde_json::Value::as_bool)
            .unwrap_or(false)
        {
            return Ok(None);
        }
        let mut command = Command::new("docker");
        command.args(["start", name]);
        let output = crate::command_output_with_timeout(
            &mut command,
            PRESIDIO_DOCKER_TIMEOUT,
            PRESIDIO_DOCKER_OUTPUT_MAX_BYTES,
            "Presidio docker start",
        )
        .with_context(|| format!("failed to start Presidio container {name}"))?;
        if !output.status.success() {
            bail!("docker start {name} failed with {}", output.status);
        }
        return Ok(Some(PresidioContainerChange::Started));
    }

    let published_port = format!("127.0.0.1:{host_port}:3000");
    let managed_label = format!("{PRESIDIO_MANAGED_LABEL}=true");
    let service_label = format!("{PRESIDIO_SERVICE_LABEL}={name}");
    let mut command = Command::new("docker");
    command.args([
        "run",
        "-d",
        "--name",
        name,
        "--label",
        &managed_label,
        "--label",
        &service_label,
        "-p",
        &published_port,
        image,
    ]);
    let output = crate::command_output_with_timeout(
        &mut command,
        PRESIDIO_DOCKER_TIMEOUT,
        PRESIDIO_DOCKER_OUTPUT_MAX_BYTES,
        "Presidio docker run",
    )
    .with_context(|| format!("failed to run Presidio container {name}"))?;
    if !output.status.success() {
        bail!("docker run {name} failed with {}", output.status);
    }
    Ok(Some(PresidioContainerChange::Created))
}

pub(super) fn cleanup_presidio_container(
    name: &str,
    change: PresidioContainerChange,
) -> Result<()> {
    let args = cleanup_presidio_container_args(name, change);
    let action = match change {
        PresidioContainerChange::Started => "stop",
        PresidioContainerChange::Created => "remove",
    };
    let mut command = Command::new("docker");
    command.args(&args);
    let output = crate::command_output_with_timeout(
        &mut command,
        PRESIDIO_DOCKER_TIMEOUT,
        PRESIDIO_DOCKER_OUTPUT_MAX_BYTES,
        &format!("Presidio docker {action}"),
    )
    .with_context(|| format!("failed to {action} Presidio container {name}"))?;
    if !output.status.success() {
        bail!("docker {action} {name} failed with {}", output.status);
    }
    Ok(())
}

fn cleanup_presidio_container_args(name: &str, change: PresidioContainerChange) -> Vec<&str> {
    match change {
        PresidioContainerChange::Started => vec!["stop", name],
        PresidioContainerChange::Created => vec!["rm", "--force", name],
    }
}

fn inspect_presidio_container(name: &str) -> Result<Option<serde_json::Value>> {
    let mut command = Command::new("docker");
    command.args(["container", "inspect", "--format", "{{json .}}", name]);
    let output = crate::command_probe_output(&mut command, "Presidio docker inspect")
        .with_context(|| format!("failed to inspect Presidio container {name}"))?;
    if output.status.success() {
        return serde_json::from_slice(&output.stdout)
            .map(Some)
            .with_context(|| {
                format!("failed to parse Docker inspection for Presidio container {name}")
            });
    }
    let error = String::from_utf8_lossy(&output.stderr);
    if error.contains("No such object") || error.contains("No such container") {
        return Ok(None);
    }
    bail!("docker inspect {name} failed with {}", output.status);
}

fn validate_presidio_container(container: &Value, name: &str, host_port: &str) -> Result<()> {
    let service = match name {
        PRESIDIO_ANALYZER_CONTAINER => "analyzer",
        PRESIDIO_ANONYMIZER_CONTAINER => "anonymizer",
        _ => bail!("unknown Prodex-managed Presidio container {name}"),
    };
    let config = &container["Config"];
    let labels = &config["Labels"];
    let owned = labels[PRESIDIO_MANAGED_LABEL].as_str() == Some("true")
        && labels[PRESIDIO_SERVICE_LABEL].as_str() == Some(name)
        && config["Image"]
            .as_str()
            .is_some_and(|image| validate_presidio_image(image, service).is_ok());
    let port_matches = container["HostConfig"]["PortBindings"]
        .as_object()
        .filter(|bindings| bindings.len() == 1)
        .and_then(|bindings| bindings.get("3000/tcp"))
        .and_then(Value::as_array)
        .is_some_and(|bindings| {
            matches!(bindings.as_slice(), [binding]
                if binding["HostPort"].as_str() == Some(host_port)
                    && binding["HostIp"].as_str() == Some("127.0.0.1"))
        });
    if !owned || !port_matches {
        bail!(
            "refusing existing Presidio container {name}: Prodex ownership, compatible official image version, or port configuration does not match"
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn container_changes_distinguish_restore_from_remove() {
        assert_eq!(
            cleanup_presidio_container_args("presidio-analyzer", PresidioContainerChange::Started),
            ["stop", "presidio-analyzer"],
        );
        assert_eq!(
            cleanup_presidio_container_args("presidio-analyzer", PresidioContainerChange::Created),
            ["rm", "--force", "presidio-analyzer"],
        );
    }
}
