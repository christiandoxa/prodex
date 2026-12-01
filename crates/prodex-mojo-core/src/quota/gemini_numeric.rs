//! Gemini quota display plans from parsed counters or borrowed counter text.
use super::{
    GeminiBucketNumericInput, GeminiBucketNumericOutput, GeminiRemainingAmount,
    QUOTA_GEMINI_BUCKET_BATCH_MAX_COUNT, round_f64,
};
use crate::MojoError;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GeminiBucketTextInput<'a> {
    pub remaining_amount: Option<&'a str>,
    pub remaining_fraction: Option<f64>,
}

pub fn gemini_bucket_numeric_batch(
    inputs: &[GeminiBucketNumericInput],
) -> Result<Vec<GeminiBucketNumericOutput>, MojoError> {
    if inputs.len() > QUOTA_GEMINI_BUCKET_BATCH_MAX_COUNT {
        return Err(MojoError::InvalidInput);
    }
    Ok(inputs
        .iter()
        .map(|input| numeric_plan(input.remaining_amount, input.remaining_fraction))
        .collect())
}

pub fn gemini_bucket_text_numeric_batch(
    inputs: &[GeminiBucketTextInput<'_>],
) -> Result<Vec<GeminiBucketNumericOutput>, MojoError> {
    if inputs.len() > QUOTA_GEMINI_BUCKET_BATCH_MAX_COUNT {
        return Err(MojoError::InvalidInput);
    }
    Ok(inputs
        .iter()
        .map(|input| {
            let amount = match input.remaining_amount {
                None => GeminiRemainingAmount::Absent,
                Some(text) => match text.trim().parse() {
                    Ok(amount) => GeminiRemainingAmount::Parsed(amount),
                    Err(_) => GeminiRemainingAmount::Invalid,
                },
            };
            numeric_plan(amount, input.remaining_fraction)
        })
        .collect())
}

fn numeric_plan(amount: GeminiRemainingAmount, fraction: Option<f64>) -> GeminiBucketNumericOutput {
    let remaining_percent = fraction.map(|value| round_f64(value * 100.0));
    let (remaining, total) = match amount {
        GeminiRemainingAmount::Absent => (remaining_percent, remaining_percent.map(|_| 100)),
        GeminiRemainingAmount::Parsed(amount) => {
            let total = fraction
                .filter(|value| *value > 0.0)
                .map(|value| round_f64(amount as f64 / value))
                .filter(|total| *total >= amount);
            (Some(amount), total)
        }
        GeminiRemainingAmount::Invalid => (None, None),
    };
    GeminiBucketNumericOutput {
        remaining,
        total,
        remaining_percent,
        exhausted: fraction.is_some_and(|value| value <= 0.0)
            || remaining.is_some_and(|value| value <= 0),
    }
}

#[cfg(test)]
#[path = "gemini_amount_tests.rs"]
mod tests;
