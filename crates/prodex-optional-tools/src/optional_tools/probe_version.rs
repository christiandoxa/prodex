use super::OptionalToolId;
use crate::version_policy::{OptionalToolProbeVersion, optional_tool_probe_version};
use anyhow::{Result, bail};

pub(super) fn validate_minimum_probe_version(
    id: OptionalToolId,
    version_line: &str,
) -> Result<String> {
    match optional_tool_probe_version(
        version_line,
        crate::optional_tool_minimum_supported_version(id),
    )
    .map_err(|error| anyhow::anyhow!("optional tool version policy failed: {error:?}"))?
    {
        OptionalToolProbeVersion::Missing => {
            bail!("{id} did not report a recognizable semantic version: {version_line}")
        }
        OptionalToolProbeVersion::TooOld(found) => bail!(
            "{id} {found} is too old; Prodex requires {} or newer. Update {id} to the latest stable release (release-qualified reference: {})",
            crate::optional_tool_minimum_supported_version(id),
            crate::optional_tool_recommended_version(id),
        ),
        OptionalToolProbeVersion::Supported(found) => Ok(found.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn probe_reports_version_compatibility_for_the_selected_tool() {
        assert_eq!(
            validate_minimum_probe_version(OptionalToolId::Rtk, "rtk 999.0.0").unwrap(),
            "999.0.0",
        );
        assert!(
            validate_minimum_probe_version(OptionalToolId::Rtk, "rtk 0.0.1")
                .unwrap_err()
                .to_string()
                .contains("too old")
        );
        assert!(
            validate_minimum_probe_version(OptionalToolId::Rtk, "rtk unavailable")
                .unwrap_err()
                .to_string()
                .contains("recognizable semantic version")
        );
    }

    #[test]
    fn oversized_probe_reports_invalid_input() {
        let error = validate_minimum_probe_version(OptionalToolId::Rtk, &"x".repeat(1_048_577))
            .unwrap_err();
        assert_eq!(
            error.to_string(),
            "optional tool version policy failed: InvalidInput"
        );
    }
}
