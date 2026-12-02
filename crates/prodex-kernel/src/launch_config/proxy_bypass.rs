//! NO_PROXY normalization that retains the first spelling of each token.
use crate::KernelError;
use std::collections::HashSet;

const MAX_SOURCES: usize = 4096;
const MAX_BYTES: usize = 1_048_576;
const MAX_TOKENS: usize = 16_384;

/// Split comma-delimited sources, trim Unicode whitespace and keep the first
/// occurrence of each token using ASCII case-insensitive equality.
pub fn normalize_proxy_bypass_candidates(sources: &[&str]) -> Result<Vec<String>, KernelError> {
    if sources.len() > MAX_SOURCES {
        return Err(KernelError::InvalidInput);
    }
    let mut remaining_bytes = MAX_BYTES;
    let mut remaining_tokens = MAX_TOKENS;
    let mut tokens = Vec::new();
    let mut seen = HashSet::new();
    for source in sources {
        remaining_bytes = remaining_bytes
            .checked_sub(source.len())
            .ok_or(KernelError::InvalidInput)?;
        for token in source.split(',') {
            // Count empty and duplicate slots against the input budget.
            remaining_tokens = remaining_tokens
                .checked_sub(1)
                .ok_or(KernelError::InvalidInput)?;
            let token = token.trim();
            if !token.is_empty() && seen.insert(token.to_ascii_lowercase()) {
                tokens.push(token.to_owned());
            }
        }
    }
    Ok(tokens)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn proxy_normalization_preserves_case_and_unicode_whitespace() {
        assert_eq!(
            normalize_proxy_bypass_candidates(&[
                "  Example.COM,127.0.0.1,",
                " example.com,\u{2003}LocalHost\u{00a0}, ::1 ",
                "localhost,internal.local"
            ]),
            Ok(vec![
                "Example.COM".to_string(),
                "127.0.0.1".to_string(),
                "LocalHost".to_string(),
                "::1".to_string(),
                "internal.local".to_string()
            ])
        );
        assert_eq!(normalize_proxy_bypass_candidates(&[]), Ok(vec![]));
        assert_eq!(normalize_proxy_bypass_candidates(&[", , "]), Ok(vec![]));
        assert_eq!(
            normalize_proxy_bypass_candidates(&["a", "A", "a,b", "B"]),
            Ok(vec!["a".to_string(), "b".to_string()])
        );
    }

    #[test]
    fn proxy_normalization_preserves_source_byte_and_slot_limits() {
        let long = "a".repeat(MAX_BYTES + 1);
        assert_eq!(
            normalize_proxy_bypass_candidates(&[&long]),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(
            normalize_proxy_bypass_candidates(&vec![""; MAX_SOURCES + 1]),
            Err(KernelError::InvalidInput)
        );
        let slots = ",".repeat(MAX_TOKENS - 1);
        assert_eq!(normalize_proxy_bypass_candidates(&[&slots]), Ok(vec![]));
        assert_eq!(
            normalize_proxy_bypass_candidates(&[&slots, ""]),
            Err(KernelError::InvalidInput)
        );
    }
}
