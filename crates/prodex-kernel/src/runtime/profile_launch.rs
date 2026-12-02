use super::MAX_PROFILE_NAME_BYTES;
use crate::KernelError;

const MAX_OBSERVATIONS: usize = 1_048_576;

/// Choose a monotonic last-selected timestamp, saturating at `i64::MAX`.
pub fn profile_next_selection_at(timestamps: &[i64], selected_at: i64) -> Result<i64, KernelError> {
    if timestamps.len() > MAX_OBSERVATIONS {
        return Err(KernelError::InvalidInput);
    }
    let latest = timestamps.iter().copied().fold(0, i64::max);
    Ok(selected_at.max(latest.saturating_add(1)))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileNameResolution {
    Requested,
    Active,
    Single,
    MissingRequested,
    MissingActive,
    NoSelection,
}

/// Choose the named-profile resolution path from the caller's map lookup.
pub fn profile_name_resolution_plan(
    requested: Option<bool>,
    active: Option<bool>,
    profile_count: usize,
) -> Result<ProfileNameResolution, KernelError> {
    if profile_count > MAX_OBSERVATIONS {
        return Err(KernelError::InvalidInput);
    }
    Ok(match (requested, active) {
        (Some(true), _) => ProfileNameResolution::Requested,
        (Some(false), _) => ProfileNameResolution::MissingRequested,
        (None, Some(true)) => ProfileNameResolution::Active,
        (None, Some(false)) => ProfileNameResolution::MissingActive,
        (None, None) if profile_count == 1 => ProfileNameResolution::Single,
        (None, None) => ProfileNameResolution::NoSelection,
    })
}

/// Return the exact-match keep mask for borrowed profile identifiers.
pub fn profile_exact_visibility_mask(
    names: &[&str],
    selected: &str,
) -> Result<Vec<bool>, KernelError> {
    if names.len() > MAX_OBSERVATIONS
        || selected.len() > MAX_PROFILE_NAME_BYTES
        || names.iter().any(|name| name.len() > MAX_PROFILE_NAME_BYTES)
    {
        return Err(KernelError::InvalidInput);
    }

    Ok(names.iter().map(|&name| name == selected).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn timestamp_planner_preserves_monotonic_saturation() {
        assert_eq!(profile_next_selection_at(&[], -10), Ok(1));
        assert_eq!(profile_next_selection_at(&[-5, -1], 0), Ok(1));
        assert_eq!(profile_next_selection_at(&[12, 20], 4), Ok(21));
        assert_eq!(profile_next_selection_at(&[12, 20], 30), Ok(30));
        assert_eq!(profile_next_selection_at(&[i64::MAX], 0), Ok(i64::MAX));
        assert_eq!(profile_next_selection_at(&[i64::MIN, 0], i64::MIN), Ok(1));
    }

    #[test]
    fn profile_visibility_is_exact_and_handles_unicode() {
        assert_eq!(
            profile_exact_visibility_mask(&["main", "main-extra", "MAIN", "雪", "雪", ""], "雪",),
            Ok(vec![false, false, false, true, true, false])
        );
        assert_eq!(profile_exact_visibility_mask(&[], "anything"), Ok(vec![]));
        assert_eq!(
            profile_exact_visibility_mask(&["", "main"], ""),
            Ok(vec![true, false])
        );
    }

    #[test]
    fn resolution_respects_requested_active_and_single_precedence() {
        use ProfileNameResolution as Action;
        assert_eq!(
            profile_name_resolution_plan(Some(true), Some(true), 2),
            Ok(Action::Requested)
        );
        assert_eq!(
            profile_name_resolution_plan(Some(false), Some(true), 2),
            Ok(Action::MissingRequested)
        );
        assert_eq!(
            profile_name_resolution_plan(None, Some(true), 2),
            Ok(Action::Active)
        );
        assert_eq!(
            profile_name_resolution_plan(None, Some(false), 1),
            Ok(Action::MissingActive)
        );
        assert_eq!(
            profile_name_resolution_plan(None, None, 1),
            Ok(Action::Single)
        );
        assert_eq!(
            profile_name_resolution_plan(None, None, 0),
            Ok(Action::NoSelection)
        );
        assert_eq!(
            profile_name_resolution_plan(None, None, 2),
            Ok(Action::NoSelection)
        );
    }
}
