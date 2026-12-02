//! Gemini thought-signature field precedence.

use crate::KernelError;

/// One possible response JSON field in signature priority order.
#[derive(Debug, Clone, Copy)]
pub struct GeminiSignatureCandidate<'a> {
    pub present: bool,
    pub text: Option<&'a str>,
}

/// A first-present field determines the signature and must contain nonblank text.
pub fn gemini_signature_choice(
    candidates: &[GeminiSignatureCandidate<'_>; 7],
) -> Result<Option<usize>, KernelError> {
    let Some((index, candidate)) = candidates
        .iter()
        .enumerate()
        .find(|(_, candidate)| candidate.present)
    else {
        return Ok(None);
    };
    Ok(candidate
        .text
        .is_some_and(|text| !text.trim().is_empty())
        .then_some(index))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature_choice_follows_first_present_field_even_when_its_value_is_invalid() {
        let absent = GeminiSignatureCandidate {
            present: false,
            text: Some("ignored"),
        };
        let mut candidates = [absent; 7];
        assert_eq!(gemini_signature_choice(&candidates), Ok(None));
        candidates[6] = GeminiSignatureCandidate {
            present: true,
            text: Some(" sample-signature "),
        };
        assert_eq!(gemini_signature_choice(&candidates), Ok(Some(6)));
        for text in [None, Some(""), Some("\u{2003}\u{3000}")] {
            candidates[3] = GeminiSignatureCandidate {
                present: true,
                text,
            };
            assert_eq!(gemini_signature_choice(&candidates), Ok(None));
        }
    }
}
