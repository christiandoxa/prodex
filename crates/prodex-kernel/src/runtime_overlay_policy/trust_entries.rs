use std::collections::HashSet;

use crate::KernelError;

const MAX_ENTRIES: usize = 65_536;
const MAX_PATH_BYTES: usize = 1_048_576;

/// Select the first occurrence of each workspace within the serialized projects budget.
pub fn workspace_trust_entry_indices(
    entries: &[(&str, usize)],
    max_encoded_bytes: usize,
) -> Result<Vec<usize>, KernelError> {
    if entries.len() > MAX_ENTRIES || entries.iter().any(|(path, _)| path.len() > MAX_PATH_BYTES) {
        return Err(KernelError::InvalidInput);
    }
    let mut unique = HashSet::new();
    let mut selected = Vec::new();
    let mut encoded_bytes = "projects={}".len() as u128;
    for (index, &(path, entry_len)) in entries.iter().enumerate() {
        if !unique.insert(path) {
            continue;
        }
        let projected = encoded_bytes + u128::from(!selected.is_empty()) + entry_len as u128;
        // The first workspace is kept even when its entry exceeds the target.
        if !selected.is_empty() && projected > max_encoded_bytes as u128 {
            break;
        }
        selected.push(index);
        encoded_bytes = projected;
    }
    Ok(selected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trust_selection_is_first_occurrence_and_input_order() {
        assert_eq!(
            workspace_trust_entry_indices(
                &[("/a", 10), ("/b", 20), ("/a", 10), ("/c", 30), ("/b", 20)],
                42,
            ),
            Ok(vec![0, 1])
        );
        assert_eq!(workspace_trust_entry_indices(&[], 1), Ok(vec![]));
        assert_eq!(
            workspace_trust_entry_indices(&[("雪", 200)], 10),
            Ok(vec![0])
        );
        assert_eq!(
            workspace_trust_entry_indices(&[("/a", usize::MAX), ("/b", 1)], usize::MAX),
            Ok(vec![0])
        );
        assert_eq!(
            workspace_trust_entry_indices(&[("Case", 1), ("case", 1)], 40),
            Ok(vec![0, 1])
        );
        assert_eq!(
            workspace_trust_entry_indices(&[("α", 1), ("α", 1)], 40),
            Ok(vec![0])
        );
    }

    #[test]
    fn trust_selection_rejects_oversized_records() {
        let long = "x".repeat(MAX_PATH_BYTES + 1);
        assert_eq!(
            workspace_trust_entry_indices(&[(&long, 10)], 100),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(
            workspace_trust_entry_indices(&vec![("/a", 10); MAX_ENTRIES + 1], 100),
            Err(KernelError::InvalidInput)
        );
    }
}
