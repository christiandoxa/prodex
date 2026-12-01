use super::MAX_UPDATE_NOTICE_TEXT_BYTES;
use anyhow::Result;
use semver::Version;
use std::fmt;

#[derive(Debug)]
pub(super) struct InvalidUpdateNoticeVersion;

impl fmt::Display for InvalidUpdateNoticeVersion {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("invalid update notice version input")
    }
}

impl std::error::Error for InvalidUpdateNoticeVersion {}

pub(super) fn validate_version_length(version: &str) -> Result<()> {
    if version.len() > MAX_UPDATE_NOTICE_TEXT_BYTES {
        return Err(InvalidUpdateNoticeVersion.into());
    }
    Ok(())
}

pub(super) fn parse_release_version(version: &str) -> Result<Option<Version>> {
    validate_version_length(version)?;
    let version = version.trim();
    Ok(Version::parse(version.strip_prefix('v').unwrap_or(version)).ok())
}

pub fn version_is_newer(candidate: &str, current: &str) -> Result<bool> {
    let candidate = parse_release_version(candidate)?;
    let current = parse_release_version(current)?;
    Ok(candidate
        .zip(current)
        .is_some_and(|(candidate, current)| candidate > current))
}
