//! Classification of inherited child-process environment names.
use crate::KernelError;

const MAX_KEYS: usize = 8192;
const MAX_KEY_BYTES: usize = 65_536;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChildEnvironmentRemovalPlan {
    pub sandbox_key_indices: Vec<usize>,
    pub dyld_key_indices: Vec<usize>,
    pub allow_unsafe_child_env: bool,
}

/// Classify UTF-8 names using case-sensitive prefixes and an exact opt-out key.
/// Opaque non-UTF-8 names are passed as `None` and remain outside these matches.
pub fn child_environment_removal_plan(
    keys: &[Option<&str>],
) -> Result<ChildEnvironmentRemovalPlan, KernelError> {
    if keys.len() > MAX_KEYS {
        return Err(KernelError::InvalidInput);
    }
    let mut plan = ChildEnvironmentRemovalPlan {
        sandbox_key_indices: Vec::new(),
        dyld_key_indices: Vec::new(),
        allow_unsafe_child_env: false,
    };
    for (index, key) in keys.iter().copied().enumerate() {
        let Some(key) = key else {
            continue;
        };
        if key.len() > MAX_KEY_BYTES {
            return Err(KernelError::InvalidInput);
        }
        if key.starts_with("CODEX_SANDBOX") {
            plan.sandbox_key_indices.push(index);
        }
        if key.starts_with("DYLD_") {
            plan.dyld_key_indices.push(index);
        }
        plan.allow_unsafe_child_env |= key == "PRODEX_ALLOW_UNSAFE_CHILD_ENV";
    }
    Ok(plan)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn child_env_policy_recognizes_exact_names_and_opaque_keys() {
        assert_eq!(
            child_environment_removal_plan(&[
                Some("CODEX_SANDBOX"),
                Some("CODEX_SANDBOX_NETWORK_DISABLED"),
                Some("DYLD_INSERT_LIBRARIES"),
                Some("dyld_custom"),
                None,
                Some("PRODEX_ALLOW_UNSAFE_CHILD_ENV"),
                Some("CODEX_SANDBOX_SUFFIX")
            ]),
            Ok(ChildEnvironmentRemovalPlan {
                sandbox_key_indices: vec![0, 1, 6],
                dyld_key_indices: vec![2],
                allow_unsafe_child_env: true,
            })
        );
        assert_eq!(
            child_environment_removal_plan(&[]),
            Ok(ChildEnvironmentRemovalPlan {
                sandbox_key_indices: vec![],
                dyld_key_indices: vec![],
                allow_unsafe_child_env: false,
            })
        );
    }

    #[test]
    fn child_env_policy_preserves_key_count_and_byte_limits() {
        let invalid = "X".repeat(MAX_KEY_BYTES + 1);
        assert_eq!(
            child_environment_removal_plan(&[Some(&invalid)]),
            Err(KernelError::InvalidInput)
        );
        assert!(child_environment_removal_plan(&vec![None; MAX_KEYS]).is_ok());
        assert_eq!(
            child_environment_removal_plan(&vec![None; MAX_KEYS + 1]),
            Err(KernelError::InvalidInput)
        );
    }
}
