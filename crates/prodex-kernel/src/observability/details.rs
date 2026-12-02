use super::{MAX_LOG_DISPLAY_BYTES, OperationalDetailFormat};
use crate::KernelError;

/// One ordered detail with text already redacted or endpoint-parsed by the caller.
pub struct OperationalDetailText<'a> {
    pub label: &'a str,
    pub format: OperationalDetailFormat,
    pub original: &'a str,
    pub prepared: &'a str,
}

pub fn render_operational_details(
    title: &str,
    details: &[OperationalDetailText<'_>],
) -> Result<String, KernelError> {
    if details.len() > 64 {
        return Err(KernelError::InvalidInput);
    }
    let remaining = MAX_LOG_DISPLAY_BYTES
        .checked_sub(title.len())
        .ok_or(KernelError::InvalidInput)?;
    details
        .iter()
        .try_fold(remaining, |remaining, detail| {
            remaining
                .checked_sub(detail.label.len())?
                .checked_sub(detail.original.len())?
                .checked_sub(detail.prepared.len())
        })
        .ok_or(KernelError::InvalidInput)?;

    let mut output = String::new();
    output
        .try_reserve(title.len())
        .map_err(|_| KernelError::Capacity)?;
    output.push_str(title);
    let mut separator = "  ";
    for detail in details {
        if detail.original.is_empty() || detail.original.chars().any(char::is_control) {
            continue;
        }
        if detail.format == OperationalDetailFormat::Plain && matches!(detail.prepared, "" | "-") {
            continue;
        }

        let percent = detail.format == OperationalDetailFormat::Percent;
        let limit = if percent { 32 } else { 192 };
        let split = detail
            .prepared
            .char_indices()
            .nth(limit)
            .map(|(index, _)| index);
        let text = &detail.prepared[..split.unwrap_or(detail.prepared.len())];
        let suffix = if split.is_some() { "…" } else { "" };
        let percent = if percent { "%" } else { "" };
        let added =
            separator.len() + detail.label.len() + 1 + text.len() + suffix.len() + percent.len();
        if output.len() + added > MAX_LOG_DISPLAY_BYTES {
            return Err(KernelError::InvalidInput);
        }
        output
            .try_reserve(added)
            .map_err(|_| KernelError::Capacity)?;
        output.push_str(separator);
        output.push_str(detail.label);
        output.push('=');
        output.push_str(text);
        output.push_str(suffix);
        output.push_str(percent);
        separator = " · ";
    }
    Ok(output)
}

#[cfg(test)]
#[path = "details_tests.rs"]
mod tests;
