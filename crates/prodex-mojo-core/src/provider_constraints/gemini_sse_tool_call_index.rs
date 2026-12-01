use crate::MojoError;

pub use crate::gemini_tool_response_order::gemini_tool_response_part_order;

/// Existing Gemini SSE tool-call state.
#[derive(Debug, Clone, Copy)]
pub struct GeminiToolCallIndexRecord<'a> {
    pub index: usize,
    pub explicit_call_id: bool,
    pub done: bool,
    pub name: Option<&'a str>,
}

/// Binding for a provider-assigned Gemini tool-call ID.
#[derive(Debug, Clone, Copy)]
pub struct GeminiToolCallIndexBinding<'a> {
    pub id: &'a str,
    pub index: usize,
}

/// Resolve an existing tool-call index or allocate an unused position.
pub fn gemini_tool_call_index(
    part_index: usize,
    explicit_call_id: Option<&str>,
    name: &str,
    records: &[GeminiToolCallIndexRecord<'_>],
    bindings: &[GeminiToolCallIndexBinding<'_>],
) -> Result<usize, MojoError> {
    if explicit_call_id.is_some_and(str::is_empty)
        || records
            .windows(2)
            .any(|pair| pair[0].index >= pair[1].index)
    {
        return Err(MojoError::InvalidInput);
    }
    let existing = records
        .binary_search_by_key(&part_index, |record| record.index)
        .ok()
        .map(|index| &records[index]);
    if let Some(id) = explicit_call_id {
        if let Some(binding) = bindings.iter().find(|binding| binding.id == id) {
            return Ok(binding.index);
        }
    } else {
        let active_implicit =
            |record: &GeminiToolCallIndexRecord<'_>| !record.done && !record.explicit_call_id;
        if existing.is_some_and(|record| {
            active_implicit(record)
                && record
                    .name
                    .is_none_or(|existing_name| existing_name == name)
        }) {
            return Ok(part_index);
        }
        if let Some(record) = records
            .iter()
            .find(|record| active_implicit(record) && record.name == Some(name))
        {
            return Ok(record.index);
        }
    }
    if existing.is_none() {
        return Ok(part_index);
    }
    let mut index = records.len();
    for record in records {
        if record.index > index {
            break;
        }
        if record.index == index {
            index = index.checked_add(1).ok_or(MojoError::InvalidInput)?;
        }
    }
    Ok(index)
}

/// Return unfinished tool-call positions in their original order.
pub fn gemini_sse_pending_tool_positions(done: &[bool]) -> Result<Vec<usize>, crate::MojoError> {
    Ok(done
        .iter()
        .enumerate()
        .filter_map(|(position, &done)| (!done).then_some(position))
        .collect())
}

#[cfg(all(test, feature = "mojo-provider-constraints"))]
mod tests {
    use super::*;

    #[test]
    fn tool_index_validates_order_and_preserves_explicit_bindings_and_gaps() {
        let completed = GeminiToolCallIndexRecord {
            index: 0,
            explicit_call_id: false,
            done: true,
            name: Some("synthetic-tool"),
        };
        let records = [
            completed,
            GeminiToolCallIndexRecord {
                index: 3,
                ..completed
            },
            GeminiToolCallIndexRecord {
                index: 4,
                ..completed
            },
        ];
        let bindings = [
            GeminiToolCallIndexBinding {
                id: "synthetic-id",
                index: usize::MAX,
            },
            GeminiToolCallIndexBinding {
                id: "synthetic-id",
                index: 3,
            },
        ];
        assert_eq!(
            gemini_tool_call_index(
                0,
                Some("synthetic-id"),
                "synthetic-tool",
                &records,
                &bindings
            ),
            Ok(usize::MAX)
        );
        assert_eq!(
            gemini_tool_call_index(0, None, "synthetic-tool", &records, &bindings),
            Ok(5)
        );
        assert_eq!(
            gemini_tool_call_index(0, Some(""), "synthetic-tool", &records, &bindings),
            Err(MojoError::InvalidInput)
        );
        assert_eq!(
            gemini_tool_call_index(
                0,
                Some("synthetic-id"),
                "synthetic-tool",
                &records[1..],
                &bindings
            ),
            Ok(usize::MAX)
        );
        assert_eq!(
            gemini_tool_call_index(
                0,
                Some("synthetic-id"),
                "synthetic-tool",
                &[completed, completed],
                &bindings
            ),
            Err(MojoError::InvalidInput)
        );
    }

    #[test]
    fn gemini_sse_completion_selects_only_pending_calls_in_stable_order() {
        assert_eq!(gemini_sse_pending_tool_positions(&[]), Ok(vec![]));
        assert_eq!(gemini_sse_pending_tool_positions(&[false]), Ok(vec![0]));
        assert_eq!(gemini_sse_pending_tool_positions(&[true]), Ok(vec![]));
        assert_eq!(
            gemini_sse_pending_tool_positions(&[true, false, false, true, false]),
            Ok(vec![1, 2, 4]),
        );
        assert_eq!(
            gemini_sse_pending_tool_positions(&[true, true, true, true]),
            Ok(vec![]),
        );
    }

    #[test]
    fn tool_response_order_preserves_duplicate_and_unmatched_ids() {
        assert_eq!(
            gemini_tool_response_part_order(
                &["call-a", "call-b", "call-a"],
                &[
                    None,
                    Some("missing-a"),
                    Some("call-b"),
                    Some("call-a"),
                    Some("call-a"),
                    Some("missing-b"),
                    Some(""),
                ],
            )
            .unwrap(),
            [3, 4, 2, 1, 5, 6, 0]
        );
        assert_eq!(
            gemini_tool_response_part_order(&["", "call-a"], &[Some("call-a"), Some("")]).unwrap(),
            [1, 0]
        );
        assert_eq!(
            gemini_tool_response_part_order(&[], &[Some("call-a"), None, Some("call-b")]).unwrap(),
            [0, 1, 2]
        );
    }
}
