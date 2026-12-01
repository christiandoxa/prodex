use semver::Version;

const MAX_TEXT_BYTES: usize = 1_048_576;
const MAX_NAMES: usize = 1_048_576;
const MAX_NAME_BYTES_TOTAL: usize = 67_108_864;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct InvalidInput;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OptionalToolStableVersion {
    Malformed,
    Incompatible,
    Supported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OptionalToolProbeVersion<'a> {
    Missing,
    TooOld(&'a str),
    Supported(&'a str),
}

fn check_input_size(value: &str) -> Result<(), InvalidInput> {
    if value.len() > MAX_TEXT_BYTES {
        return Err(InvalidInput);
    }
    Ok(())
}

pub(crate) fn optional_tool_version_at_least(
    version: &str,
    minimum: &str,
) -> Result<bool, InvalidInput> {
    check_input_size(version)?;
    check_input_size(minimum)?;
    let minimum = Version::parse(minimum).map_err(|_| InvalidInput)?;
    Ok(Version::parse(version).is_ok_and(|version| version >= minimum))
}

pub(crate) fn codebase_memory_version_supported(
    line: &str,
    minimum: &str,
) -> Result<bool, InvalidInput> {
    check_input_size(line)?;
    check_input_size(minimum)?;
    let Some(version) = line.strip_prefix("codebase-memory-mcp ") else {
        return Ok(false);
    };
    if version == "dev" {
        return Ok(true);
    }
    match (Version::parse(version), Version::parse(minimum)) {
        (Ok(version), Ok(minimum)) => Ok(version >= minimum),
        _ => Ok(false),
    }
}

pub(crate) fn codebase_memory_daemon_status_supported(
    success: bool,
    line: &str,
) -> Result<bool, InvalidInput> {
    check_input_size(line)?;
    Ok((success && line.starts_with("daemon: active")) || line.starts_with("daemon: not running"))
}

pub(crate) fn optional_tool_stable_version(
    version: &str,
    minimum: &str,
) -> Result<OptionalToolStableVersion, InvalidInput> {
    check_input_size(version)?;
    check_input_size(minimum)?;
    let Ok(version) = Version::parse(version) else {
        return Ok(OptionalToolStableVersion::Malformed);
    };
    let minimum = Version::parse(minimum).map_err(|_| InvalidInput)?;
    Ok(if version.pre.is_empty() && version >= minimum {
        OptionalToolStableVersion::Supported
    } else {
        OptionalToolStableVersion::Incompatible
    })
}

pub(crate) fn optional_tool_newest_stable_version(
    names: &[&str],
) -> Result<Option<usize>, InvalidInput> {
    if names.len() > MAX_NAMES {
        return Err(InvalidInput);
    }
    let mut total = 0;
    let mut selected: Option<(usize, Version)> = None;
    for (index, name) in names.iter().enumerate() {
        check_input_size(name)?;
        total += name.len();
        if total > MAX_NAME_BYTES_TOTAL {
            return Err(InvalidInput);
        }
        if let Ok(version) = Version::parse(name)
            && version.pre.is_empty()
            && selected
                .as_ref()
                .is_none_or(|(_, current)| &version > current)
        {
            selected = Some((index, version));
        }
    }
    Ok(selected.map(|(index, _)| index))
}

pub(crate) fn optional_tool_probe_version<'a>(
    text: &'a str,
    minimum: &str,
) -> Result<OptionalToolProbeVersion<'a>, InvalidInput> {
    check_input_size(text)?;
    check_input_size(minimum)?;
    for token in text.split_whitespace() {
        let candidate = token
            .trim_matches(|ch: char| !ch.is_ascii_alphanumeric() && !matches!(ch, '.' | '-' | '+'))
            .trim_start_matches('v');
        let Ok(version) = Version::parse(candidate) else {
            continue;
        };
        // Parse the minimum only when the probe actually reported a version.
        let minimum = minimum.trim();
        let minimum = Version::parse(minimum.strip_prefix('v').unwrap_or(minimum))
            .map_err(|_| InvalidInput)?;
        return Ok(if version < minimum {
            OptionalToolProbeVersion::TooOld(candidate)
        } else {
            OptionalToolProbeVersion::Supported(candidate)
        });
    }
    Ok(OptionalToolProbeVersion::Missing)
}

#[cfg(test)]
mod tests;
