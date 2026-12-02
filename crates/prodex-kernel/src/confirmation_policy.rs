use crate::KernelError;

#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmationPolicy {
    Redeem = 0,
    YesNo = 1,
}

pub fn confirmation_value(
    policy: ConfirmationPolicy,
    input: &str,
    default: bool,
) -> Result<Option<bool>, KernelError> {
    let input = input.trim();
    Ok(match input {
        "" => Some(policy == ConfirmationPolicy::YesNo && default),
        value if value.eq_ignore_ascii_case("y") || value.eq_ignore_ascii_case("yes") => Some(true),
        value if value.eq_ignore_ascii_case("n") || value.eq_ignore_ascii_case("no") => Some(false),
        _ => None,
    })
}

/// Timestamp facts for the two manual-redemption quota windows.
pub struct ManualRedeemResetInput {
    pub primary_reset_at: Option<i64>,
    pub weekly_reset_at: Option<i64>,
    pub now: i64,
    pub near_reset_seconds: i64,
}

/// The selected window retains its original host timestamp.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManualRedeemResetWindow {
    Primary { reset_at: i64 },
    Weekly { reset_at: i64 },
}

/// Selects the earliest eligible reset. A tie selects the primary window.
pub fn manual_redeem_reset_window(
    input: ManualRedeemResetInput,
) -> Result<Option<ManualRedeemResetWindow>, KernelError> {
    let eligible = |reset: &i64| reset.saturating_sub(input.now) <= input.near_reset_seconds;
    let primary = input.primary_reset_at.filter(eligible);
    let weekly = input.weekly_reset_at.filter(eligible);
    Ok(match (primary, weekly) {
        (Some(primary), Some(reset_at)) if reset_at < primary => {
            Some(ManualRedeemResetWindow::Weekly { reset_at })
        }
        (Some(reset_at), _) => Some(ManualRedeemResetWindow::Primary { reset_at }),
        (None, Some(reset_at)) => Some(ManualRedeemResetWindow::Weekly { reset_at }),
        (None, None) => None,
    })
}

#[cfg(test)]
#[path = "confirmation_policy_reset_tests.rs"]
mod reset_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confirmation_policy_preserves_redeem_and_default_semantics() {
        assert_eq!(
            confirmation_value(ConfirmationPolicy::Redeem, "", true).unwrap(),
            Some(false)
        );
        assert_eq!(
            confirmation_value(ConfirmationPolicy::Redeem, "\u{0085}YES\u{3000}", false).unwrap(),
            Some(true)
        );
        assert_eq!(
            confirmation_value(ConfirmationPolicy::Redeem, "N", true).unwrap(),
            Some(false)
        );
        assert_eq!(
            confirmation_value(ConfirmationPolicy::Redeem, "maybe", false).unwrap(),
            None
        );

        assert_eq!(
            confirmation_value(ConfirmationPolicy::YesNo, "  ", true).unwrap(),
            Some(true)
        );
        assert_eq!(
            confirmation_value(ConfirmationPolicy::YesNo, "", false).unwrap(),
            Some(false)
        );
        assert_eq!(
            confirmation_value(ConfirmationPolicy::YesNo, "yEs", false).unwrap(),
            Some(true)
        );
        assert_eq!(
            confirmation_value(ConfirmationPolicy::YesNo, "NO", true).unwrap(),
            Some(false)
        );
        assert_eq!(
            confirmation_value(ConfirmationPolicy::YesNo, "wat", false).unwrap(),
            None
        );
        assert_eq!(
            confirmation_value(ConfirmationPolicy::YesNo, "\u{200b}yes", false).unwrap(),
            None
        );
    }
}
