use crate::{MojoError, abi_status as validate_status};
#[path = "runtime_overlay_policy/hook_trust.rs"]
mod hook_trust;
pub use hook_trust::{hook_config_write_succeeded, untrusted_hook_indices};

#[path = "runtime_overlay_policy/path_alias.rs"]
mod path_alias;
pub use path_alias::lexical_workspace_component_indices;

#[path = "runtime_overlay_policy/trust_entries.rs"]
mod trust_entries;
pub use trust_entries::workspace_trust_entry_indices;

const ABI_VERSION: i64 = 1;
const MAX_OPTIONAL_TOOLS: usize = 6;

#[repr(C)]
#[derive(Clone, Copy)]
struct ArgumentView {
    address: u64,
    length: u64,
    valid_utf8: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayConfigAssignmentViolation {
    MissingValue,
    ValueNotUtf8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlayTransportFlags {
    pub remote: bool,
    pub no_daemon: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppServerConfigAction {
    Keep(usize),
    KeepPair(usize),
    ModelPair { flag: usize, value: usize },
    ModelInline { index: usize, value_start: usize },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FreshProjectionAction {
    Keep(usize),
    ConfigArg(usize),
    Feature { index: usize, enabled: bool },
}

#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OverlayToolAvailability {
    Installed = 0,
    Missing = 1,
    Invalid = 2,
    Degraded = 3,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum OverlayToolPlanDecision {
    Ready,
    RequiredUnavailable(usize),
    SkipIncompatible(u8),
}

unsafe extern "C" {
    fn prodex_runtime_overlay_config_assignments_v1(
        abi_version: i64,
        arguments_address: u64,
        count: i64,
        records_address: u64,
        record_capacity: i64,
        result_address: u64,
    ) -> i64;
    fn prodex_runtime_overlay_workspace_trust_indices_v1(
        abi_version: i64,
        arguments_address: u64,
        count: i64,
        indices_address: u64,
        index_capacity: i64,
        written_address: u64,
    ) -> i64;
}

fn views(arguments: &[Option<&str>]) -> Result<Vec<ArgumentView>, MojoError> {
    arguments
        .iter()
        .map(|argument| match argument {
            Some(value) => Ok(ArgumentView {
                address: value.as_ptr() as usize as u64,
                length: u64::try_from(value.len()).map_err(|_| MojoError::InvalidInput)?,
                valid_utf8: 1,
            }),
            None => Ok(ArgumentView {
                address: 0,
                length: 0,
                valid_utf8: 0,
            }),
        })
        .collect()
}

fn argument_slice(
    arguments: &[Option<&str>],
    index: i64,
    offset: i64,
    length: i64,
) -> Result<String, MojoError> {
    let index = usize::try_from(index).map_err(|_| MojoError::InvalidOutput)?;
    let value = arguments
        .get(index)
        .and_then(|value| *value)
        .ok_or(MojoError::InvalidOutput)?;
    let offset = usize::try_from(offset).map_err(|_| MojoError::InvalidOutput)?;
    let length = usize::try_from(length).map_err(|_| MojoError::InvalidOutput)?;
    let end = offset.checked_add(length).ok_or(MojoError::InvalidOutput)?;
    value
        .get(offset..end)
        .map(str::to_string)
        .ok_or(MojoError::InvalidOutput)
}

pub fn config_assignments(
    arguments: &[Option<&str>],
) -> Result<Result<Vec<String>, OverlayConfigAssignmentViolation>, MojoError> {
    let views = views(arguments)?;
    let capacity = arguments.len();
    let mut records = vec![-1_i64; capacity.saturating_mul(3)];
    let mut result = [0_i64, -1_i64];
    let status = unsafe {
        prodex_runtime_overlay_config_assignments_v1(
            ABI_VERSION,
            views.as_ptr() as usize as u64,
            i64::try_from(views.len()).map_err(|_| MojoError::InvalidInput)?,
            records.as_mut_ptr() as usize as u64,
            i64::try_from(capacity).map_err(|_| MojoError::InvalidInput)?,
            result.as_mut_ptr() as usize as u64,
        )
    };
    validate_status(status)?;
    match result[0] {
        1 => return Ok(Err(OverlayConfigAssignmentViolation::MissingValue)),
        2 => return Ok(Err(OverlayConfigAssignmentViolation::ValueNotUtf8)),
        0 => {}
        _ => return Err(MojoError::InvalidOutput),
    }
    let written = usize::try_from(result[1]).map_err(|_| MojoError::InvalidOutput)?;
    if written > capacity {
        return Err(MojoError::InvalidOutput);
    }
    (0..written)
        .map(|index| {
            let base = index * 3;
            argument_slice(
                arguments,
                records[base],
                records[base + 1],
                records[base + 2],
            )
        })
        .collect::<Result<Vec<_>, _>>()
        .map(Ok)
}

pub fn workspace_trust_indices(arguments: &[Option<&str>]) -> Result<Vec<usize>, MojoError> {
    let views = views(arguments)?;
    let mut indices = vec![-1_i64; arguments.len()];
    let mut written = -1_i64;
    let status = unsafe {
        prodex_runtime_overlay_workspace_trust_indices_v1(
            ABI_VERSION,
            views.as_ptr() as usize as u64,
            i64::try_from(views.len()).map_err(|_| MojoError::InvalidInput)?,
            indices.as_mut_ptr() as usize as u64,
            i64::try_from(indices.len()).map_err(|_| MojoError::InvalidInput)?,
            (&mut written as *mut i64) as usize as u64,
        )
    };
    validate_status(status)?;
    let written = usize::try_from(written).map_err(|_| MojoError::InvalidOutput)?;
    if written > indices.len() {
        return Err(MojoError::InvalidOutput);
    }
    indices.truncate(written);
    indices
        .into_iter()
        .map(|index| usize::try_from(index).map_err(|_| MojoError::InvalidOutput))
        .collect()
}

pub fn transport_flags(arguments: &[Option<&str>]) -> Result<OverlayTransportFlags, MojoError> {
    let mut flags = OverlayTransportFlags {
        remote: false,
        no_daemon: false,
    };
    for &argument in arguments.iter().flatten() {
        if argument == "--" {
            break;
        }
        flags.remote |= argument == "--remote" || argument.starts_with("--remote=");
        flags.no_daemon |= argument == "--no-daemon";
    }
    Ok(flags)
}

/// Plans the app-server-safe subset of runtime arguments; Rust materializes the returned args.
pub fn app_server_config_plan(
    arguments: &[Option<&str>],
    include_inline_config: bool,
) -> Result<Vec<AppServerConfigAction>, MojoError> {
    const INLINE_MODEL: &str = "--model=";
    let mut actions = Vec::new();
    let mut arguments = arguments.iter().copied().enumerate();
    while let Some((index, argument)) = arguments.next() {
        let Some(argument) = argument else { continue };
        match argument {
            "-c" | "--config" | "--enable" | "--disable" | "--code-mode-host" => {
                if arguments.next().is_some() {
                    actions.push(AppServerConfigAction::KeepPair(index));
                }
            }
            "--strict-config" => actions.push(AppServerConfigAction::Keep(index)),
            "-m" | "--model" => {
                if let Some((value, Some(_))) = arguments.next() {
                    actions.push(AppServerConfigAction::ModelPair { flag: index, value });
                }
            }
            argument if argument.starts_with(INLINE_MODEL) => {
                actions.push(AppServerConfigAction::ModelInline {
                    index,
                    value_start: INLINE_MODEL.len(),
                });
            }
            argument
                if include_inline_config
                    && (argument.starts_with("--config=") || argument.starts_with("-c=")) =>
            {
                actions.push(AppServerConfigAction::Keep(index));
            }
            _ => {}
        }
    }
    Ok(actions)
}

pub fn fresh_projection(
    arguments: &[Option<&str>],
) -> Result<Vec<FreshProjectionAction>, MojoError> {
    if arguments.iter().any(Option::is_none) {
        return Err(MojoError::InvalidInput);
    }
    let mut actions = Vec::with_capacity(arguments.len());
    let mut arguments = arguments.iter().flatten().copied().enumerate();
    while let Some((index, argument)) = arguments.next() {
        match argument {
            "-c" | "--config" => {
                if let Some((value, _)) = arguments.next() {
                    actions.extend([
                        FreshProjectionAction::ConfigArg(index),
                        FreshProjectionAction::ConfigArg(value),
                    ]);
                    continue;
                }
            }
            "--enable" | "--disable" => {
                if let Some((value, _)) = arguments.next() {
                    actions.push(FreshProjectionAction::Feature {
                        index: value,
                        enabled: argument == "--enable",
                    });
                    continue;
                }
            }
            "--dangerously-bypass-approvals-and-sandbox" => continue,
            argument
                if argument.starts_with("--config=")
                    || (argument.starts_with("-c") && argument.len() > 2) =>
            {
                actions.push(FreshProjectionAction::ConfigArg(index));
                continue;
            }
            _ => {}
        }
        actions.push(FreshProjectionAction::Keep(index));
    }
    Ok(actions)
}

/// Plans required-tool failure precedence and optional-incompatible notices for one launch.
/// Status entries follow the unavailable-tool order and are bounded by the six known tools.
pub fn optional_tool_plan_decision(
    statuses: &[(OverlayToolAvailability, bool)],
) -> Result<OverlayToolPlanDecision, MojoError> {
    if statuses.len() > MAX_OPTIONAL_TOOLS
        || statuses
            .iter()
            .any(|&(status, _)| status == OverlayToolAvailability::Installed)
    {
        return Err(MojoError::InvalidInput);
    }
    let mut incompatible = 0_u8;
    for (index, &(availability, required)) in statuses.iter().enumerate() {
        if required {
            return Ok(OverlayToolPlanDecision::RequiredUnavailable(index));
        }
        if availability == OverlayToolAvailability::Invalid {
            incompatible |= 1_u8 << index;
        }
    }
    Ok(if incompatible == 0 {
        OverlayToolPlanDecision::Ready
    } else {
        OverlayToolPlanDecision::SkipIncompatible(incompatible)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_overlay_policy_preserves_cli_scanning_contracts() {
        let args = [
            Some("-c"),
            Some("model='first'"),
            Some("--config=projects={a=1}"),
            Some("-cdisable_paste_burst=true"),
        ];
        assert_eq!(
            config_assignments(&args).unwrap().unwrap(),
            vec![
                "model='first'".to_string(),
                "projects={a=1}".to_string(),
                "disable_paste_burst=true".to_string(),
            ]
        );
        assert_eq!(
            config_assignments(&[Some("-c")]).unwrap(),
            Err(OverlayConfigAssignmentViolation::MissingValue)
        );
        assert_eq!(
            config_assignments(&[Some("-c"), None]).unwrap(),
            Err(OverlayConfigAssignmentViolation::ValueNotUtf8)
        );

        let trust = [
            Some("-c"),
            Some(" projects={one=1}"),
            Some("--config= projects={two=2}"),
            Some("-c==  projects={three=3}"),
            Some("-c"),
            Some("model='ignored'"),
        ];
        assert_eq!(workspace_trust_indices(&trust).unwrap(), vec![0, 1, 2, 3]);

        let flags = [
            Some("--remote=unix:///tmp/x.sock"),
            Some("resume"),
            Some("--no-daemon"),
        ];
        assert_eq!(
            transport_flags(&flags).unwrap(),
            OverlayTransportFlags {
                remote: true,
                no_daemon: true,
            }
        );

        assert_eq!(
            transport_flags(&[Some("--"), Some("--no-daemon"), Some("--remote=x")]).unwrap(),
            OverlayTransportFlags {
                remote: false,
                no_daemon: false,
            }
        );

        let fresh = [
            Some("-c"),
            Some("model='x'"),
            Some("--enable"),
            Some("foo"),
            Some("--dangerously-bypass-approvals-and-sandbox"),
            Some("--dangerously-bypass-hook-trust"),
            Some("--config=bar=true"),
            Some("resume"),
        ];
        assert_eq!(
            fresh_projection(&fresh).unwrap(),
            vec![
                FreshProjectionAction::ConfigArg(0),
                FreshProjectionAction::ConfigArg(1),
                FreshProjectionAction::Feature {
                    index: 3,
                    enabled: true,
                },
                FreshProjectionAction::Keep(5),
                FreshProjectionAction::ConfigArg(6),
                FreshProjectionAction::Keep(7),
            ]
        );

        let app_server = [
            Some("--model"),
            Some("gpt-6.1-sol"),
            Some("--config=projects={a=1}"),
            Some("--strict-config"),
            Some("--enable"),
            Some("web_search"),
        ];
        assert_eq!(
            app_server_config_plan(&app_server, true).unwrap(),
            vec![
                AppServerConfigAction::ModelPair { flag: 0, value: 1 },
                AppServerConfigAction::Keep(2),
                AppServerConfigAction::Keep(3),
                AppServerConfigAction::KeepPair(4),
            ]
        );
        assert_eq!(
            app_server_config_plan(&app_server, false).unwrap(),
            vec![
                AppServerConfigAction::ModelPair { flag: 0, value: 1 },
                AppServerConfigAction::Keep(3),
                AppServerConfigAction::KeepPair(4),
            ]
        );
        assert_eq!(
            app_server_config_plan(&[Some("--model=gpt-6.1-sol")], true).unwrap(),
            vec![AppServerConfigAction::ModelInline {
                index: 0,
                value_start: 8,
            }]
        );
    }

    #[test]
    fn app_server_and_fresh_projection_preserve_non_utf8_input_controls() {
        let args = [
            Some("--model"),
            None,
            Some("--config"),
            None,
            Some("--strict-config"),
        ];
        assert_eq!(
            app_server_config_plan(&args, false),
            Ok(vec![
                AppServerConfigAction::KeepPair(2),
                AppServerConfigAction::Keep(4),
            ])
        );
        assert_eq!(fresh_projection(&args), Err(MojoError::InvalidInput));
    }

    #[test]
    fn optional_tool_plan_decision_keeps_required_failure_precedence() {
        let outcomes = [
            (OverlayToolAvailability::Invalid, false),
            (OverlayToolAvailability::Missing, false),
            (OverlayToolAvailability::Degraded, true),
            (OverlayToolAvailability::Invalid, true),
        ];
        assert_eq!(
            optional_tool_plan_decision(&outcomes).unwrap(),
            OverlayToolPlanDecision::RequiredUnavailable(2)
        );

        let outcomes = [
            (OverlayToolAvailability::Invalid, false),
            (OverlayToolAvailability::Missing, false),
            (OverlayToolAvailability::Invalid, false),
        ];
        assert_eq!(
            optional_tool_plan_decision(&outcomes).unwrap(),
            OverlayToolPlanDecision::SkipIncompatible(0b101)
        );
        assert_eq!(
            optional_tool_plan_decision(&[]).unwrap(),
            OverlayToolPlanDecision::Ready
        );
        assert_eq!(
            optional_tool_plan_decision(&[(OverlayToolAvailability::Missing, false); 6]).unwrap(),
            OverlayToolPlanDecision::Ready
        );
        assert_eq!(
            optional_tool_plan_decision(&[(OverlayToolAvailability::Installed, false)]),
            Err(MojoError::InvalidInput)
        );
        assert_eq!(
            optional_tool_plan_decision(&[
                (OverlayToolAvailability::Missing, true),
                (OverlayToolAvailability::Installed, false),
            ]),
            Err(MojoError::InvalidInput)
        );
        assert_eq!(
            optional_tool_plan_decision(&[(OverlayToolAvailability::Missing, false); 7]),
            Err(MojoError::InvalidInput)
        );
    }
}
