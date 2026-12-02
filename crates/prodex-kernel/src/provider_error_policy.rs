//! Provider error response classification precedence.

use crate::KernelError;

/// Whether a bare HTTP status and free-form text are eligible to classify an
/// error. HTTP 429 explicitly requires structured provider error codes.
pub fn provider_error_body_include_unstructured_status(status: u16) -> Result<bool, KernelError> {
    Ok(status != 429)
}

/// Selects the highest-precedence classification, preserving the first tie.
pub fn provider_error_body_select_candidate(classes: &[i64]) -> Result<Option<usize>, KernelError> {
    let mut winner = None;
    let mut best_rank = 6;
    for (index, &class) in classes.iter().enumerate() {
        let rank = match class {
            0..=2 | 5 => class,
            // Model not found outranks a transient failure.
            4 => 3,
            3 => 4,
            _ => return Err(KernelError::InvalidInput),
        };
        if rank < best_rank {
            winner = Some(index);
            best_rank = rank;
        }
    }
    Ok(winner)
}

#[cfg(test)]
mod tests {
    use super::{
        provider_error_body_include_unstructured_status, provider_error_body_select_candidate,
    };
    use crate::KernelError;

    #[test]
    fn body_policy_selects_most_specific_candidate_and_keeps_first_tie() {
        assert_eq!(
            provider_error_body_select_candidate(&[3, 4, 2, 2]).unwrap(),
            Some(2)
        );
        assert_eq!(
            provider_error_body_select_candidate(&[1, 0]).unwrap(),
            Some(1)
        );
        assert_eq!(provider_error_body_select_candidate(&[]).unwrap(), None);
    }

    #[test]
    fn body_policy_rejects_invalid_candidates_and_requires_code_for_429() {
        assert_eq!(
            provider_error_body_select_candidate(&[5, 6]),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(
            provider_error_body_select_candidate(&[-1]),
            Err(KernelError::InvalidInput)
        );
        assert!(!provider_error_body_include_unstructured_status(429).unwrap());
        assert!(provider_error_body_include_unstructured_status(400).unwrap());
        assert!(provider_error_body_include_unstructured_status(u16::MAX).unwrap());
    }
}
