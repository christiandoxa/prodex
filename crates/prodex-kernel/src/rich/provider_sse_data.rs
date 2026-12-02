//! Borrowed payloads from buffered provider SSE bodies.
use super::KernelError;

/// Returns ordered, Unicode-trimmed `data:` payloads, including empty payloads.
/// Buffered error bodies allow leading whitespace; runtime streaming uses its
/// existing strict SSE contract.
pub fn provider_sse_data_lines(text: &str) -> Result<Vec<&str>, KernelError> {
    Ok(text
        .lines()
        .filter_map(|line| line.trim().strip_prefix("data:"))
        .map(str::trim)
        .collect())
}

#[cfg(test)]
#[path = "provider_sse_data_tests.rs"]
mod tests;
