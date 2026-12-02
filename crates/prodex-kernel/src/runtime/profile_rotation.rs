use super::{MAX_PROFILE_NAME_BYTES, RUNTIME_PROFILE_SCHEDULE_MAX_COUNT};
use crate::KernelError;

/// Controls whether the resolved current profile participates in the rotation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum ProfileCurrentNameInclusion {
    Exclude = 0,
    Include = 1,
    IncludeIfPresent = 2,
}

/// Resolve the first exact current-profile name and apply the provider-priority rotation.
pub fn profile_selection_order_by_current_name(
    names: &[&str],
    provider_priorities: &[usize],
    current_name: &str,
    inclusion: ProfileCurrentNameInclusion,
) -> Result<Vec<usize>, KernelError> {
    if names.len() != provider_priorities.len()
        || names.len() > RUNTIME_PROFILE_SCHEDULE_MAX_COUNT
        || current_name.len() > MAX_PROFILE_NAME_BYTES
        || names.iter().any(|name| name.len() > MAX_PROFILE_NAME_BYTES)
    {
        return Err(KernelError::InvalidInput);
    }

    let current_index = names.iter().position(|&name| name == current_name);
    let include_current = match inclusion {
        ProfileCurrentNameInclusion::Exclude => false,
        ProfileCurrentNameInclusion::Include => true,
        ProfileCurrentNameInclusion::IncludeIfPresent => current_index.is_some(),
    };
    profile_selection_order_batch(provider_priorities, current_index, include_current)
}

/// Returns the provider-priority order for a current-relative profile rotation.
///
/// `current_index` identifies the current profile in `provider_priorities`. A missing current
/// profile is represented by `None`; when `include_current` is true, the returned index equal to
/// `provider_priorities.len()` represents that synthetic current profile.
pub fn profile_selection_order_batch(
    provider_priorities: &[usize],
    current_index: Option<usize>,
    include_current: bool,
) -> Result<Vec<usize>, KernelError> {
    let count = provider_priorities.len();
    if count > RUNTIME_PROFILE_SCHEDULE_MAX_COUNT
        || current_index.is_some_and(|index| index >= count)
    {
        return Err(KernelError::InvalidInput);
    }
    let output_len = count + usize::from(include_current) - usize::from(current_index.is_some());
    if output_len > RUNTIME_PROFILE_SCHEDULE_MAX_COUNT {
        return Err(KernelError::InvalidInput);
    }

    let mut order = Vec::new();
    order
        .try_reserve_exact(output_len)
        .map_err(|_| KernelError::Capacity)?;
    if include_current {
        order.push(current_index.unwrap_or(count));
    }
    let after_current = current_index.map_or(0, |index| index + 1);
    order.extend(after_current..count);
    order.extend(0..current_index.unwrap_or(0));
    sort_by_provider_priority(&mut order, provider_priorities);
    Ok(order)
}

pub fn provider_aware_profile_order_batch(
    provider_priorities: &[usize],
    order_indices: &[usize],
) -> Result<Vec<usize>, KernelError> {
    if provider_priorities.len() != order_indices.len()
        || provider_priorities.len() > RUNTIME_PROFILE_SCHEDULE_MAX_COUNT
    {
        return Err(KernelError::InvalidInput);
    }

    let mut seen = [false; RUNTIME_PROFILE_SCHEDULE_MAX_COUNT];
    for &index in order_indices {
        if index >= provider_priorities.len() || std::mem::replace(&mut seen[index], true) {
            return Err(KernelError::InvalidOutput);
        }
    }

    let mut order = order_indices.to_vec();
    sort_by_provider_priority(&mut order, provider_priorities);
    Ok(order)
}

fn sort_by_provider_priority(order: &mut [usize], provider_priorities: &[usize]) {
    // The stable sort preserves rotation order within each priority. Synthetic
    // current entries share the maximum priority with saturated values.
    order.sort_by_key(|&index| {
        provider_priorities
            .get(index)
            .map_or(i64::MAX, |&priority| {
                i64::try_from(priority).unwrap_or(i64::MAX)
            })
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use ProfileCurrentNameInclusion::{Exclude, Include, IncludeIfPresent};

    #[test]
    fn current_name_rotation_preserves_priority_and_current_relative_ties() {
        let names = ["alpha", "雪", "z", "é"];
        let priorities = [2, 0, 0, 1];
        assert_eq!(
            profile_selection_order_by_current_name(&names, &priorities, "雪", IncludeIfPresent),
            Ok(vec![1, 2, 3, 0]),
        );
        assert_eq!(
            profile_selection_order_by_current_name(&names, &priorities, "z", IncludeIfPresent),
            Ok(vec![2, 1, 3, 0]),
        );
        assert_eq!(
            profile_selection_order_by_current_name(
                &names,
                &priorities,
                "missing",
                IncludeIfPresent
            ),
            Ok(vec![1, 2, 3, 0]),
        );
        assert_eq!(
            profile_selection_order_by_current_name(&[], &[], "雪", IncludeIfPresent),
            Ok(vec![]),
        );
        assert_eq!(
            profile_selection_order_by_current_name(
                &["", "same", "same"],
                &[0, 0, 0],
                "same",
                IncludeIfPresent
            ),
            Ok(vec![1, 2, 0]),
            "first exact duplicate name is current, even when equal priorities tie",
        );
        assert_eq!(
            profile_selection_order_by_current_name(
                &["", "same", "same"],
                &[0, 0, 0],
                "",
                IncludeIfPresent
            ),
            Ok(vec![0, 1, 2]),
        );
        assert_eq!(
            profile_selection_order_by_current_name(&["alpha"], &[], "alpha", IncludeIfPresent),
            Err(crate::KernelError::InvalidInput),
        );
        assert_eq!(
            profile_selection_order_by_current_name(
                &["alpha"],
                &[0],
                &"雪".repeat(21_846),
                IncludeIfPresent
            ),
            Err(crate::KernelError::InvalidInput),
        );
    }

    #[test]
    fn current_name_rotation_handles_quota_synthetic_and_exclusion_contract() {
        let names = ["alpha", "雪", "z", "é"];
        let priorities = [2, 0, 0, 1];
        assert_eq!(
            profile_selection_order_by_current_name(&names, &priorities, "雪", Exclude),
            Ok(vec![2, 3, 0]),
        );
        assert_eq!(
            profile_selection_order_by_current_name(&names, &priorities, "雪", Include),
            Ok(vec![1, 2, 3, 0]),
        );
        assert_eq!(
            profile_selection_order_by_current_name(&names, &priorities, "missing", Exclude),
            Ok(vec![1, 2, 3, 0]),
        );
        assert_eq!(
            profile_selection_order_by_current_name(&names, &priorities, "missing", Include),
            Ok(vec![1, 2, 3, 0, 4]),
            "quota must receive the missing synthetic active profile",
        );
        assert_eq!(
            profile_selection_order_by_current_name(&[], &[], "missing", Include),
            Ok(vec![0]),
        );
        assert_eq!(
            profile_selection_order_by_current_name(&[], &[], "missing", Exclude),
            Ok(vec![]),
        );
        let full = vec!["profile"; RUNTIME_PROFILE_SCHEDULE_MAX_COUNT];
        let priorities = vec![0; full.len()];
        assert_eq!(
            profile_selection_order_by_current_name(&full, &priorities, "missing", Include),
            Err(crate::KernelError::InvalidInput),
            "the scheduler rejects a synthetic 257th slot",
        );
    }

    #[test]
    fn profile_rotation_rejects_out_of_range_current_index_and_name() {
        assert_eq!(
            profile_selection_order_batch(&[0], Some(1), true),
            Err(KernelError::InvalidInput),
        );
        let overlong_name = "a".repeat(MAX_PROFILE_NAME_BYTES + 1);
        assert_eq!(
            profile_selection_order_by_current_name(&[&overlong_name], &[0], "a", Include),
            Err(KernelError::InvalidInput),
        );
    }

    #[test]
    fn provider_order_preserves_equal_priorities_and_rejects_invalid_indices() {
        let priorities = [usize::MAX, 1, i64::MAX as usize];
        assert_eq!(
            provider_aware_profile_order_batch(&priorities, &[0, 2, 1]),
            Ok(vec![1, 0, 2]),
        );
        assert_eq!(
            provider_aware_profile_order_batch(&priorities, &[0, 0, 1]),
            Err(KernelError::InvalidOutput),
        );
        assert_eq!(
            provider_aware_profile_order_batch(&priorities, &[0, 1, 3]),
            Err(KernelError::InvalidOutput),
        );
    }

    #[test]
    fn synthetic_current_keeps_its_order_among_maximum_priorities() {
        assert_eq!(
            profile_selection_order_batch(&[usize::MAX, 1], None, true),
            Ok(if usize::BITS >= 64 {
                vec![1, 2, 0]
            } else {
                vec![1, 0, 2]
            }),
        );
    }
}
