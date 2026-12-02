use crate::KernelError;

const MAX_COMPONENTS: usize = 65_536;

/// Select the original components of a lexical workspace alias.
pub fn lexical_workspace_component_indices(kinds: &[i64]) -> Result<Vec<usize>, KernelError> {
    if kinds.len() > MAX_COMPONENTS {
        return Err(KernelError::InvalidInput);
    }
    let mut selected: Vec<usize> = Vec::new();
    let mut rooted = false;
    for (index, &kind) in kinds.iter().enumerate() {
        match kind {
            0 | 1 => {
                // A platform prefix or root anchors later parent components.
                selected.push(index);
                rooted = true;
            }
            2 => {}
            3 => selected.push(index),
            4 => match selected.last().map(|&previous| kinds[previous]) {
                Some(3) => {
                    selected.pop();
                }
                None | Some(4) if !rooted => selected.push(index),
                _ => {}
            },
            _ => return Err(KernelError::InvalidInput),
        }
    }
    Ok(selected)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn component_stack_preserves_relative_and_rooted_semantics() {
        assert_eq!(lexical_workspace_component_indices(&[]), Ok(vec![]));
        assert_eq!(lexical_workspace_component_indices(&[3, 4]), Ok(vec![]));
        assert_eq!(
            lexical_workspace_component_indices(&[4, 4, 3, 4]),
            Ok(vec![0, 1])
        );
        assert_eq!(
            lexical_workspace_component_indices(&[1, 3, 3, 4, 4, 4]),
            Ok(vec![0])
        );
        assert_eq!(
            lexical_workspace_component_indices(&[1, 3, 3, 4, 3, 4]),
            Ok(vec![0, 1])
        );
        assert_eq!(
            lexical_workspace_component_indices(&[0, 1, 3, 4, 4]),
            Ok(vec![0, 1])
        );
        assert_eq!(
            lexical_workspace_component_indices(&[3, 2, 3]),
            Ok(vec![0, 2])
        );
        assert_eq!(
            lexical_workspace_component_indices(&[9]),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(
            lexical_workspace_component_indices(&vec![2; MAX_COMPONENTS + 1]),
            Err(KernelError::InvalidInput)
        );
    }
}
