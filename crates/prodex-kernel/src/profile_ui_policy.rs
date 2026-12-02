//! Deterministic profile-screen geometry and value-color policy.

use crate::KernelError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum ProfileValueColor {
    Reset = 0,
    Red = 1,
    Green = 2,
    Cyan = 3,
}

/// Normalize the terminal height used by profile views.
pub fn normalized_terminal_height(height: u16) -> Result<usize, KernelError> {
    Ok(if height == 0 { 24 } else { usize::from(height) })
}

/// Return the scrollable body height after the profile header and footer.
pub fn scroll_body_height(terminal_height: u16) -> Result<usize, KernelError> {
    Ok(usize::from(terminal_height).saturating_sub(6).max(1))
}

/// Return the largest valid scroll offset for a body.
pub fn scroll_max_offset(total_lines: usize, body_height: usize) -> Result<usize, KernelError> {
    // Preserve the signed input range of the original scroll bounds API.
    if i64::try_from(total_lines.max(body_height)).is_err() {
        return Err(KernelError::InvalidInput);
    }
    Ok(total_lines.saturating_sub(body_height.max(1)))
}

/// Select the stable semantic color class for a profile value.
pub fn value_color(label: &str, value: &str) -> Result<ProfileValueColor, KernelError> {
    let contains = |needle: &str| {
        value
            .as_bytes()
            .windows(needle.len())
            .any(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
    };
    let color = if contains("no active") || contains("missing") || contains("error") {
        ProfileValueColor::Red
    } else if contains("active") || value.eq_ignore_ascii_case("yes") || label == "Active" {
        ProfileValueColor::Green
    } else if matches!(label, "Provider" | "Auth" | "Runtime route" | "Identity") {
        ProfileValueColor::Cyan
    } else {
        ProfileValueColor::Reset
    };
    Ok(color)
}

/// Bound the inline profile TUI to the available terminal height.
pub fn tui_height(rows: usize, terminal_height: u16) -> Result<u16, KernelError> {
    let height = rows
        .saturating_add(4)
        .min(normalized_terminal_height(terminal_height)?);
    u16::try_from(height).map_err(|_| KernelError::InvalidOutput)
}
