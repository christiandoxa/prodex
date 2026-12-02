use crate::KernelError;

const MAX_HOOKS: usize = 65_536;
const MAX_STATUS_BYTES: usize = 65_536;

/// Select observed hook statuses that require a trust update.
pub fn untrusted_hook_indices(statuses: &[&str]) -> Result<Vec<usize>, KernelError> {
    if statuses.len() > MAX_HOOKS
        || statuses
            .iter()
            .any(|status| status.len() > MAX_STATUS_BYTES)
    {
        return Err(KernelError::InvalidInput);
    }
    Ok(statuses
        .iter()
        .enumerate()
        .filter_map(|(index, &status)| matches!(status, "untrusted" | "modified").then_some(index))
        .collect())
}

/// Interpret the app-server config-write status.
pub fn hook_config_write_succeeded(status: &str) -> Result<bool, KernelError> {
    if status.len() > MAX_STATUS_BYTES {
        return Err(KernelError::InvalidInput);
    }
    Ok(matches!(status, "ok" | "okOverridden"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hook_trust_statuses_preserve_exact_case_and_input_order() {
        assert_eq!(
            untrusted_hook_indices(&[
                "trusted",
                "untrusted",
                "modified",
                "Untrusted",
                "modified",
                "",
                "unknown"
            ]),
            Ok(vec![1, 2, 4])
        );
        assert_eq!(untrusted_hook_indices(&[]), Ok(vec![]));
        assert_eq!(
            untrusted_hook_indices(&["modified", "untrusted"]),
            Ok(vec![0, 1])
        );
    }

    #[test]
    fn hook_config_write_success_is_exact() {
        assert_eq!(hook_config_write_succeeded("ok"), Ok(true));
        assert_eq!(hook_config_write_succeeded("okOverridden"), Ok(true));
        assert_eq!(hook_config_write_succeeded("Ok"), Ok(false));
        assert_eq!(hook_config_write_succeeded("okoverridden"), Ok(false));
        assert_eq!(hook_config_write_succeeded("error"), Ok(false));
        assert_eq!(hook_config_write_succeeded(""), Ok(false));
        let oversized = "a".repeat(MAX_STATUS_BYTES + 1);
        assert_eq!(
            untrusted_hook_indices(&[&oversized]),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(
            hook_config_write_succeeded(&oversized),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(
            untrusted_hook_indices(&vec!["trusted"; MAX_HOOKS + 1]),
            Err(KernelError::InvalidInput)
        );
    }
}
