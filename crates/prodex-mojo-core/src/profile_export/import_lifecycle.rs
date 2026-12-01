use crate::profile_export::ProfileImportStringView;
use crate::{MojoError, rich::ensure_rich_abi};

const ABI_IMPORT_LIFECYCLE_VERSION: i64 = 1;

unsafe extern "C" {
    fn prodex_profile_import_lifecycle_order_v1(
        abi_version: i64,
        operation_count: i64,
        names_address: u64,
        output_address: u64,
        output_capacity: i64,
        operation_count_address: u64,
        profile_count_address: u64,
    ) -> i64;
    fn prodex_profile_import_provider_transition_v1(
        abi_version: i64,
        source_address: u64,
        target_address: u64,
    ) -> i64;
}

/// Stable Mojo order for import mutations and their distinct lifecycle profile names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProfileImportLifecycleOrder {
    pub operation_indices: Vec<usize>,
    pub profile_indices: Vec<usize>,
}

/// Provider transition selected for an existing imported profile.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileImportProviderTransition {
    Compatible,
    Mismatch,
}

/// Ask Mojo to sort mutations by profile name and select one lifecycle row per name.
pub fn profile_import_lifecycle_order(
    profile_names: &[&str],
) -> Result<ProfileImportLifecycleOrder, MojoError> {
    ensure_rich_abi()?;
    let names = profile_names
        .iter()
        .map(|name| ProfileImportStringView::from(Some(name)))
        .collect::<Result<Vec<_>, _>>()?;
    let output_capacity = profile_names
        .len()
        .checked_mul(2)
        .and_then(|capacity| capacity.checked_add(2))
        .ok_or(MojoError::InvalidInput)?;
    let mut output = vec![-1_i64; output_capacity.max(1)];
    let mut operation_count = 0_i64;
    let mut profile_count = 0_i64;
    let status = unsafe {
        prodex_profile_import_lifecycle_order_v1(
            ABI_IMPORT_LIFECYCLE_VERSION,
            i64::try_from(profile_names.len()).map_err(|_| MojoError::InvalidInput)?,
            names.as_ptr() as usize as u64,
            output.as_mut_ptr() as usize as u64,
            i64::try_from(output_capacity).map_err(|_| MojoError::InvalidInput)?,
            (&mut operation_count as *mut i64) as usize as u64,
            (&mut profile_count as *mut i64) as usize as u64,
        )
    };
    match status {
        0 => {
            let operation_count =
                usize::try_from(output[0]).map_err(|_| MojoError::InvalidOutput)?;
            let profile_count = usize::try_from(output[1]).map_err(|_| MojoError::InvalidOutput)?;
            if operation_count != profile_names.len() || profile_count > operation_count {
                return Err(MojoError::InvalidOutput);
            }
            let mut seen_operations = vec![false; operation_count];
            let operation_indices = output[2..2 + operation_count]
                .iter()
                .map(|value| {
                    let index = usize::try_from(*value).map_err(|_| MojoError::InvalidOutput)?;
                    let Some(seen) = seen_operations.get_mut(index) else {
                        return Err(MojoError::InvalidOutput);
                    };
                    if *seen {
                        return Err(MojoError::InvalidOutput);
                    }
                    *seen = true;
                    Ok(index)
                })
                .collect::<Result<Vec<_>, _>>()?;
            if seen_operations.iter().any(|seen| !seen) {
                return Err(MojoError::InvalidOutput);
            }
            let mut seen_profiles = vec![false; operation_count];
            let profile_indices = output[2 + operation_count..2 + operation_count + profile_count]
                .iter()
                .map(|value| {
                    let index = usize::try_from(*value).map_err(|_| MojoError::InvalidOutput)?;
                    let Some(seen) = seen_profiles.get_mut(index) else {
                        return Err(MojoError::InvalidOutput);
                    };
                    if *seen {
                        return Err(MojoError::InvalidOutput);
                    }
                    *seen = true;
                    Ok(index)
                })
                .collect::<Result<Vec<_>, _>>()?;
            Ok(ProfileImportLifecycleOrder {
                operation_indices,
                profile_indices,
            })
        }
        2 => Err(MojoError::Capacity),
        99 => Err(MojoError::InvalidInput),
        100 => Err(MojoError::AbiMismatch),
        _ => Err(MojoError::InvalidOutput),
    }
}

/// Returns auth-journal indices in newest-first, path-descending order.
pub fn profile_import_journal_order(
    created_at: &[&str],
    paths: &[&str],
) -> Result<Vec<usize>, MojoError> {
    if created_at.len() != paths.len() {
        return Err(MojoError::InvalidInput);
    }
    let keys = created_at
        .iter()
        .zip(paths)
        .map(|(created_at, path)| format!("{created_at}\0{path}"))
        .collect::<Vec<_>>();
    let key_views = keys.iter().map(String::as_str).collect::<Vec<_>>();
    let mut order = profile_import_lifecycle_order(&key_views)?.operation_indices;
    order.reverse();
    Ok(order)
}

/// Ask Mojo whether two serialized provider labels can update one profile.
pub fn profile_import_provider_transition(
    source_provider: &str,
    target_provider: &str,
) -> Result<ProfileImportProviderTransition, MojoError> {
    ensure_rich_abi()?;
    let source = ProfileImportStringView::from(Some(source_provider))?;
    let target = ProfileImportStringView::from(Some(target_provider))?;
    let status = unsafe {
        prodex_profile_import_provider_transition_v1(
            ABI_IMPORT_LIFECYCLE_VERSION,
            (&source as *const ProfileImportStringView) as usize as u64,
            (&target as *const ProfileImportStringView) as usize as u64,
        )
    };
    match status {
        0 => Ok(ProfileImportProviderTransition::Compatible),
        1 => Ok(ProfileImportProviderTransition::Mismatch),
        99 => Err(MojoError::InvalidInput),
        100 => Err(MojoError::AbiMismatch),
        _ => Err(MojoError::InvalidOutput),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_import_lifecycle_order_is_mojo_owned() {
        assert_eq!(
            profile_import_lifecycle_order(&[]).unwrap(),
            ProfileImportLifecycleOrder {
                operation_indices: Vec::new(),
                profile_indices: Vec::new(),
            }
        );
        let names = ["zeta", "alpha", "zeta", "beta", "alpha"];
        assert_eq!(
            profile_import_lifecycle_order(&names).unwrap(),
            ProfileImportLifecycleOrder {
                operation_indices: vec![1, 4, 3, 0, 2],
                profile_indices: vec![1, 3, 0],
            }
        );
        assert_eq!(
            profile_import_journal_order(
                &[
                    "2026-01-01T00:00:00Z",
                    "2026-01-02T00:00:00Z",
                    "2026-01-02T00:00:00Z"
                ],
                &["a", "a", "b"],
            )
            .unwrap(),
            vec![2, 1, 0]
        );
    }

    #[test]
    fn profile_import_provider_transition_rejects_unknown_labels_without_echoing_them() {
        assert_eq!(
            profile_import_provider_transition("openai", "openai").unwrap(),
            ProfileImportProviderTransition::Compatible
        );
        assert_eq!(
            profile_import_provider_transition("openai", "gemini").unwrap(),
            ProfileImportProviderTransition::Mismatch
        );
        assert!(profile_import_provider_transition("secret-token", "openai").is_err());
    }
}
