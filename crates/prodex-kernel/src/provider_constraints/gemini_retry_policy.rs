//! Gemini retry timing for bounded precommit attempts.

use crate::KernelError;

const MAX_RETRY_INDEX: usize = 8;
const MAX_RETRY_DELAY_MS: u64 = 300_000;
const INLINE_THRESHOLD_MS: u64 = 30_000;
const INVALID_STREAM_BASE_MS: u64 = 1_000;

/// Apply Gemini's bounded server/default retry schedule.
pub fn retry_delay_ms(
    header_ms: Option<u64>,
    body_ms: Option<u64>,
    retry_index: usize,
) -> Result<Option<u64>, KernelError> {
    if retry_index > MAX_RETRY_INDEX {
        return Ok(None);
    }
    let default_ms = match retry_index {
        0 => 5_000,
        1 => 10_000,
        2 => 20_000,
        _ => 30_000,
    };
    let delay = default_ms
        .max(header_ms.unwrap_or_default())
        .max(body_ms.unwrap_or_default())
        .min(MAX_RETRY_DELAY_MS);
    Ok(Some(delay))
}

/// Return the inline-retry decision for a computed delay.
pub fn should_inline(delay_ms: u64) -> Result<bool, KernelError> {
    Ok((1..=INLINE_THRESHOLD_MS).contains(&delay_ms))
}

/// Return the inline retry threshold for diagnostics.
pub fn inline_threshold_ms() -> Result<u64, KernelError> {
    Ok(INLINE_THRESHOLD_MS)
}

/// Return the bounded exponential delay used before retrying an invalid stream.
pub fn invalid_stream_retry_delay_ms(retry_index: usize) -> Result<u64, KernelError> {
    Ok(INVALID_STREAM_BASE_MS << retry_index.min(MAX_RETRY_INDEX))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn retry_policy_preserves_schedule_maximum_cap_and_bounds() {
        assert_eq!(retry_delay_ms(None, None, 0).unwrap(), Some(5_000));
        assert_eq!(retry_delay_ms(None, None, 8).unwrap(), Some(30_000));
        assert_eq!(retry_delay_ms(None, None, 9).unwrap(), None);
        assert_eq!(
            retry_delay_ms(Some(3_000), Some(7_000), 0).unwrap(),
            Some(7_000)
        );
        assert_eq!(
            retry_delay_ms(Some(u64::MAX), None, 0).unwrap(),
            Some(300_000)
        );
        assert_eq!(retry_delay_ms(Some(0), Some(0), 0).unwrap(), Some(5_000));
    }

    #[test]
    fn retry_policy_preserves_inline_and_invalid_stream_decisions() {
        assert_eq!(inline_threshold_ms().unwrap(), 30_000);
        assert!(!should_inline(0).unwrap());
        assert!(should_inline(30_000).unwrap());
        assert!(!should_inline(30_001).unwrap());
        assert_eq!(invalid_stream_retry_delay_ms(0).unwrap(), 1_000);
        assert_eq!(invalid_stream_retry_delay_ms(3).unwrap(), 8_000);
        assert_eq!(invalid_stream_retry_delay_ms(99).unwrap(), 256_000);
    }
}
