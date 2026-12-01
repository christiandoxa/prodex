use crate::{MojoError, rich::ensure_rich_abi};

const PROFILE_IMPORT_PLAN_ABI_VERSION: i64 = 1;
const PROFILE_IMPORT_PLAN_OUTPUT_STRIDE: usize = 5;
const PROFILE_IMPORT_PLAN_SCRATCH_STRIDE: usize = 3;

#[path = "profile_export/copilot.rs"]
mod copilot;
pub use copilot::{
    CopilotCandidate, CopilotImportStateAction, CopilotImportStatePlan,
    copilot_import_candidate_indices, copilot_import_state_plan, copilot_models_api_url,
    copilot_platform_label, copilot_user_api_origin, copilot_version_triplet,
    strip_copilot_json_line_comments,
};

unsafe extern "C" {
    fn prodex_profile_import_plan_v1(
        abi_version: i64,
        profile_count: i64,
        names_address: u64,
        identity_keys_address: u64,
        lookup_names_address: u64,
        flags_address: u64,
        scratch_address: u64,
        scratch_capacity: i64,
        output_address: u64,
        output_capacity: i64,
        written_address: u64,
    ) -> i64;
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct ProfileImportStringView {
    ptr: u64,
    len: u64,
}

impl ProfileImportStringView {
    pub(crate) fn from(value: Option<&str>) -> Result<Self, MojoError> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        Ok(Self {
            ptr: u64::try_from(value.as_ptr() as usize).map_err(|_| MojoError::InvalidInput)?,
            len: u64::try_from(value.len()).map_err(|_| MojoError::InvalidInput)?,
        })
    }
}

/// Lookup state supplied by the filesystem or profile-state adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileImportIdentityLookup<'a> {
    NotRequested,
    Pending,
    Missing,
    Found(&'a str),
}

/// One profile record consumed by the Mojo-owned import planner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileImportPlanInput<'a> {
    pub profile_name: &'a str,
    pub identity_key: Option<&'a str>,
    pub supports_codex_runtime: bool,
    pub existing_profile_supports_codex_runtime: Option<bool>,
    pub identity_lookup: ProfileImportIdentityLookup<'a>,
}

/// Target reference returned by the profile import planner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileImportPlanTarget {
    SourceProfile(usize),
    ExistingProfileLookup(usize),
}

/// Action selected by the Mojo-owned profile import planner.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileImportPlanAction {
    UpdateExisting {
        source_index: usize,
        target: ProfileImportPlanTarget,
    },
    StageNew {
        source_index: usize,
        staged_index: usize,
    },
    RewriteStagedAuth {
        source_index: usize,
        staged_index: usize,
        target_source_index: usize,
    },
}

/// Next deterministic result from the profile import planner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProfileImportPlanStep {
    Empty,
    DuplicateName(usize),
    ProviderMismatch(usize),
    LookupIdentity(usize),
    Complete(Vec<ProfileImportPlanAction>),
}

fn profile_import_lookup_parts(lookup: ProfileImportIdentityLookup<'_>) -> (i64, Option<&str>) {
    match lookup {
        ProfileImportIdentityLookup::NotRequested => (0, None),
        ProfileImportIdentityLookup::Pending => (1, None),
        ProfileImportIdentityLookup::Missing => (2, None),
        ProfileImportIdentityLookup::Found(name) => (3, Some(name)),
    }
}

fn profile_import_status_step(
    status: i64,
    output: &[i64],
    written: i64,
    inputs: &[ProfileImportPlanInput<'_>],
) -> Result<Option<ProfileImportPlanStep>, MojoError> {
    let step = match status {
        5 if inputs.is_empty() && written == 0 => ProfileImportPlanStep::Empty,
        6 => ProfileImportPlanStep::DuplicateName(profile_import_status_index(
            output,
            written,
            inputs.len(),
        )?),
        7 => ProfileImportPlanStep::ProviderMismatch(profile_import_status_index(
            output,
            written,
            inputs.len(),
        )?),
        8 => {
            let index = profile_import_status_index(output, written, inputs.len())?;
            if !matches!(
                inputs[index].identity_lookup,
                ProfileImportIdentityLookup::Pending
            ) {
                return Err(MojoError::InvalidOutput);
            }
            ProfileImportPlanStep::LookupIdentity(index)
        }
        0 => return Ok(None),
        1 => return Err(MojoError::InvalidInput),
        2 => return Err(MojoError::Capacity),
        4 => return Err(MojoError::AbiMismatch),
        _ => return Err(MojoError::InvalidOutput),
    };
    Ok(Some(step))
}

fn profile_import_decode_action(
    inputs: &[ProfileImportPlanInput<'_>],
    output: &[i64],
    source_index: usize,
    staged_sources: &mut Vec<usize>,
) -> Result<ProfileImportPlanAction, MojoError> {
    let offset = source_index
        .checked_mul(PROFILE_IMPORT_PLAN_OUTPUT_STRIDE)
        .ok_or(MojoError::InvalidOutput)?;
    let source = usize::try_from(*output.get(offset).ok_or(MojoError::InvalidOutput)?)
        .map_err(|_| MojoError::InvalidOutput)?;
    let action = *output.get(offset + 1).ok_or(MojoError::InvalidOutput)?;
    let staged = *output.get(offset + 2).ok_or(MojoError::InvalidOutput)?;
    let target_kind = *output.get(offset + 3).ok_or(MojoError::InvalidOutput)?;
    let target_index = usize::try_from(*output.get(offset + 4).ok_or(MojoError::InvalidOutput)?)
        .map_err(|_| MojoError::InvalidOutput)?;
    if source != source_index || target_index >= inputs.len() {
        return Err(MojoError::InvalidOutput);
    }

    match action {
        0 if staged == -1 && target_kind == 0 => Ok(ProfileImportPlanAction::UpdateExisting {
            source_index,
            target: ProfileImportPlanTarget::SourceProfile(target_index),
        }),
        0 if staged == -1 && target_kind == 1 => {
            if !matches!(
                inputs[target_index].identity_lookup,
                ProfileImportIdentityLookup::Found(_)
            ) {
                return Err(MojoError::InvalidOutput);
            }
            Ok(ProfileImportPlanAction::UpdateExisting {
                source_index,
                target: ProfileImportPlanTarget::ExistingProfileLookup(target_index),
            })
        }
        1 if target_kind == 0 && target_index == source_index => {
            let staged_index = usize::try_from(staged).map_err(|_| MojoError::InvalidOutput)?;
            if staged_index != staged_sources.len() {
                return Err(MojoError::InvalidOutput);
            }
            staged_sources.push(source_index);
            Ok(ProfileImportPlanAction::StageNew {
                source_index,
                staged_index,
            })
        }
        2 if target_kind == 0 => {
            let staged_index = usize::try_from(staged).map_err(|_| MojoError::InvalidOutput)?;
            let target_source_index = *staged_sources
                .get(staged_index)
                .ok_or(MojoError::InvalidOutput)?;
            if target_index != target_source_index {
                return Err(MojoError::InvalidOutput);
            }
            Ok(ProfileImportPlanAction::RewriteStagedAuth {
                source_index,
                staged_index,
                target_source_index,
            })
        }
        _ => Err(MojoError::InvalidOutput),
    }
}

fn profile_import_decode_actions(
    inputs: &[ProfileImportPlanInput<'_>],
    output: &[i64],
) -> Result<Vec<ProfileImportPlanAction>, MojoError> {
    let mut actions = Vec::with_capacity(inputs.len());
    let mut staged_sources = Vec::with_capacity(inputs.len());
    for source_index in 0..inputs.len() {
        actions.push(profile_import_decode_action(
            inputs,
            output,
            source_index,
            &mut staged_sources,
        )?);
    }
    Ok(actions)
}

/// Ask Mojo to advance the deterministic import plan using caller-owned lookup results.
pub fn profile_import_plan_step(
    inputs: &[ProfileImportPlanInput<'_>],
) -> Result<ProfileImportPlanStep, MojoError> {
    ensure_rich_abi()?;

    let names = inputs
        .iter()
        .map(|input| ProfileImportStringView::from(Some(input.profile_name)))
        .collect::<Result<Vec<_>, _>>()?;
    let identity_keys = inputs
        .iter()
        .map(|input| ProfileImportStringView::from(input.identity_key))
        .collect::<Result<Vec<_>, _>>()?;
    let lookup_names = inputs
        .iter()
        .map(|input| {
            ProfileImportStringView::from(profile_import_lookup_parts(input.identity_lookup).1)
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mut flags = Vec::with_capacity(inputs.len() * 3);
    for input in inputs {
        let (lookup_status, _) = profile_import_lookup_parts(input.identity_lookup);
        flags.extend([
            i64::from(input.supports_codex_runtime),
            input
                .existing_profile_supports_codex_runtime
                .map(i64::from)
                .unwrap_or(-1),
            lookup_status,
        ]);
    }

    let scratch_capacity = inputs
        .len()
        .checked_mul(PROFILE_IMPORT_PLAN_SCRATCH_STRIDE)
        .ok_or(MojoError::InvalidInput)?;
    let output_capacity = inputs
        .len()
        .checked_mul(PROFILE_IMPORT_PLAN_OUTPUT_STRIDE)
        .ok_or(MojoError::InvalidInput)?;
    let mut scratch = vec![0_i64; scratch_capacity.max(1)];
    let mut output = vec![-1_i64; output_capacity.max(1)];
    let mut written = 0_i64;
    let status = unsafe {
        prodex_profile_import_plan_v1(
            PROFILE_IMPORT_PLAN_ABI_VERSION,
            i64::try_from(inputs.len()).map_err(|_| MojoError::InvalidInput)?,
            names.as_ptr() as usize as u64,
            identity_keys.as_ptr() as usize as u64,
            lookup_names.as_ptr() as usize as u64,
            flags.as_ptr() as usize as u64,
            scratch.as_mut_ptr() as usize as u64,
            i64::try_from(scratch_capacity).map_err(|_| MojoError::InvalidInput)?,
            output.as_mut_ptr() as usize as u64,
            i64::try_from(output_capacity).map_err(|_| MojoError::InvalidInput)?,
            (&mut written as *mut i64) as usize as u64,
        )
    };
    if let Some(step) = profile_import_status_step(status, &output, written, inputs)? {
        return Ok(step);
    }

    if written != i64::try_from(output_capacity).map_err(|_| MojoError::InvalidOutput)? {
        return Err(MojoError::InvalidOutput);
    }
    Ok(ProfileImportPlanStep::Complete(
        profile_import_decode_actions(inputs, &output)?,
    ))
}

fn profile_import_status_index(
    output: &[i64],
    written: i64,
    input_count: usize,
) -> Result<usize, MojoError> {
    if written != 1 {
        return Err(MojoError::InvalidOutput);
    }
    let index = usize::try_from(*output.first().ok_or(MojoError::InvalidOutput)?)
        .map_err(|_| MojoError::InvalidOutput)?;
    (index < input_count)
        .then_some(index)
        .ok_or(MojoError::InvalidOutput)
}

/// Return the first duplicate profile-name index, if one exists.
pub fn profile_import_duplicate_name_index(names: &[&str]) -> Result<Option<usize>, MojoError> {
    let inputs = names
        .iter()
        .map(|profile_name| ProfileImportPlanInput {
            profile_name,
            identity_key: None,
            supports_codex_runtime: false,
            existing_profile_supports_codex_runtime: None,
            identity_lookup: ProfileImportIdentityLookup::NotRequested,
        })
        .collect::<Vec<_>>();
    match profile_import_plan_step(&inputs)? {
        ProfileImportPlanStep::Empty | ProfileImportPlanStep::Complete(_) => Ok(None),
        ProfileImportPlanStep::DuplicateName(index) => Ok(Some(index)),
        _ => Err(MojoError::InvalidOutput),
    }
}
