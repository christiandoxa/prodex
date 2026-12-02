use crate::KernelError;

/// Returns a stable permutation for Gemini function-response parts.
///
/// A missing response ID uses an empty string. A non-response part uses `None`.
pub fn gemini_tool_response_part_order(
    call_ids: &[&str],
    response_ids: &[Option<&str>],
) -> Result<Vec<usize>, KernelError> {
    let mut order = Vec::new();
    order
        .try_reserve_exact(response_ids.len())
        .map_err(|_| KernelError::Capacity)?;
    order.extend(0..response_ids.len());
    if call_ids.is_empty() || order.len() < 2 {
        return Ok(order);
    }

    let mut ranks = Vec::new();
    ranks
        .try_reserve_exact(response_ids.len())
        .map_err(|_| KernelError::Capacity)?;
    ranks.extend(response_ids.iter().map(|id| {
        match id {
            Some(id) => call_ids
                .iter()
                .position(|call_id| call_id == id)
                .unwrap_or(call_ids.len()),
            None => usize::MAX,
        }
    }));
    order.sort_unstable_by_key(|&index| (ranks[index], index));
    Ok(order)
}
