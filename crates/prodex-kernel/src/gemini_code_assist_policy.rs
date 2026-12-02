//! Gemini Code Assist normalization and OAuth routing policy.

use crate::KernelError;

pub fn normalize_gemini_code_assist_endpoint(input: &str) -> Result<Option<String>, KernelError> {
    let endpoint = input.trim().trim_end_matches('/');
    Ok((!endpoint.is_empty()).then(|| endpoint.to_owned()))
}

pub fn gemini_code_assist_tier_label(
    id: Option<&str>,
    name: Option<&str>,
) -> Result<Option<String>, KernelError> {
    if let Some(id) = id.map(str::trim).filter(|value| !value.is_empty()) {
        return Ok(Some(match id {
            "free-tier" => "free".to_owned(),
            "legacy-tier" => "legacy".to_owned(),
            "standard-tier" => "standard".to_owned(),
            "g1-pro-tier" => "pro".to_owned(),
            "g1-ultra-tier" => "ultra".to_owned(),
            _ => id.strip_suffix("-tier").unwrap_or(id).to_ascii_lowercase(),
        }));
    }

    Ok(name
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|name| {
            [
                ("google one ai ultra", "ultra"),
                ("google one ai pro", "pro"),
                ("standard", "standard"),
                ("free", "free"),
            ]
            .into_iter()
            .find_map(|(pattern, label)| {
                name.as_bytes()
                    .windows(pattern.len())
                    .any(|sample| sample.eq_ignore_ascii_case(pattern.as_bytes()))
                    .then_some(label)
            })
            .unwrap_or(name)
            .to_owned()
        }))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeminiOAuthBindingChoice {
    PreviousResponse,
    ToolOutput(usize),
}

/// Prefer a bound response, then the first bound tool output in request order.
pub fn gemini_oauth_binding_priority(
    previous_bound: bool,
    tool_bound: &[bool],
) -> Result<Option<GeminiOAuthBindingChoice>, KernelError> {
    if previous_bound {
        return Ok(Some(GeminiOAuthBindingChoice::PreviousResponse));
    }
    Ok(tool_bound
        .iter()
        .position(|&bound| bound)
        .map(GeminiOAuthBindingChoice::ToolOutput))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeminiOAuthProfileRotationPlan {
    pub indices: Vec<usize>,
    pub next_index: usize,
}

/// Rotate in eligible-profile order and retain a last-chance sweep if all are blocked.
pub fn gemini_oauth_profile_rotation_plan(
    next_index: usize,
    eligible: &[bool],
) -> Result<GeminiOAuthProfileRotationPlan, KernelError> {
    let last = eligible
        .len()
        .checked_sub(1)
        .ok_or(KernelError::InvalidInput)?;
    let start = next_index.min(last);
    let any_eligible = eligible.contains(&true);
    let indices = (start..eligible.len())
        .chain(0..start)
        .filter(|&index| !any_eligible || eligible[index])
        .collect();
    Ok(GeminiOAuthProfileRotationPlan {
        indices,
        next_index: if start == last { 0 } else { start + 1 },
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GeminiOAuthModelDeadline {
    pub cooldown_until_ms: u64,
    pub unavailable_until_ms: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeminiOAuthModelAvailability {
    pub eligible: Vec<bool>,
    pub any_available: bool,
}

/// A model is eligible once both of its deadlines have passed.
pub fn gemini_oauth_model_availability(
    deadlines: &[GeminiOAuthModelDeadline],
    now_ms: u64,
) -> Result<GeminiOAuthModelAvailability, KernelError> {
    let eligible = deadlines
        .iter()
        .map(|deadline| {
            deadline.cooldown_until_ms <= now_ms && deadline.unavailable_until_ms <= now_ms
        })
        .collect::<Vec<_>>();
    let any_available = eligible.contains(&true);
    Ok(GeminiOAuthModelAvailability {
        eligible,
        any_available,
    })
}

/// Move an existing exact preference to the front and collapse its duplicates.
pub fn gemini_oauth_preferred_model_chain(
    models: &[String],
    preference: Option<&str>,
) -> Result<Vec<String>, KernelError> {
    let Some(preferred) =
        preference.filter(|preferred| models.iter().any(|model| model.as_str() == *preferred))
    else {
        return Ok(models.to_vec());
    };
    let mut reordered = Vec::with_capacity(models.len());
    reordered.push(preferred.to_owned());
    reordered.extend(
        models
            .iter()
            .filter(|model| model.as_str() != preferred)
            .cloned(),
    );
    Ok(reordered)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gemini_oauth_binding_priority_preserves_response_then_first_tool() {
        use GeminiOAuthBindingChoice::*;
        for (previous, tools, expected) in [
            (false, vec![], None),
            (true, vec![], Some(PreviousResponse)),
            (false, vec![false], None),
            (true, vec![false], Some(PreviousResponse)),
            (false, vec![false, true, true], Some(ToolOutput(1))),
            (false, vec![true, false, true], Some(ToolOutput(0))),
            (true, vec![false, true, true], Some(PreviousResponse)),
            (false, vec![false, false, true], Some(ToolOutput(2))),
        ] {
            assert_eq!(
                gemini_oauth_binding_priority(previous, &tools).unwrap(),
                expected,
                "previous={previous} tool={tools:?}",
            );
        }
    }

    #[test]
    fn gemini_oauth_profile_rotation_preserves_fairness_filter_and_last_chance() {
        for (next, eligible, expected, expected_next) in [
            (0, vec![true, true, true], vec![0, 1, 2], 1),
            (1, vec![true, true, true], vec![1, 2, 0], 2),
            (2, vec![true, true, true], vec![2, 0, 1], 0),
            (50, vec![true, true, true], vec![2, 0, 1], 0),
            (2, vec![false, true, false], vec![1], 0),
            (0, vec![false, true, true], vec![1, 2], 1),
            (1, vec![false, false, false], vec![1, 2, 0], 2),
            (0, vec![false], vec![0], 0),
            (0, vec![true], vec![0], 0),
        ] {
            assert_eq!(
                gemini_oauth_profile_rotation_plan(next, &eligible).unwrap(),
                GeminiOAuthProfileRotationPlan {
                    indices: expected,
                    next_index: expected_next,
                },
                "next={next} eligible={eligible:?}",
            );
        }
        assert_eq!(
            gemini_oauth_profile_rotation_plan(0, &[]),
            Err(KernelError::InvalidInput),
        );
    }

    #[test]
    fn gemini_oauth_availability_enforces_both_deadlines_and_clock_boundaries() {
        let deadlines = [
            GeminiOAuthModelDeadline {
                cooldown_until_ms: 0,
                unavailable_until_ms: 0,
            },
            GeminiOAuthModelDeadline {
                cooldown_until_ms: 100,
                unavailable_until_ms: 110,
            },
            GeminiOAuthModelDeadline {
                cooldown_until_ms: 111,
                unavailable_until_ms: 0,
            },
            GeminiOAuthModelDeadline {
                cooldown_until_ms: 0,
                unavailable_until_ms: 111,
            },
        ];
        assert_eq!(
            gemini_oauth_model_availability(&deadlines, 110).unwrap(),
            GeminiOAuthModelAvailability {
                eligible: vec![true, true, false, false],
                any_available: true,
            },
        );
        assert_eq!(
            gemini_oauth_model_availability(&deadlines[2..], 100).unwrap(),
            GeminiOAuthModelAvailability {
                eligible: vec![false, false],
                any_available: false,
            },
        );
        assert_eq!(
            gemini_oauth_model_availability(&[], 100).unwrap(),
            GeminiOAuthModelAvailability {
                eligible: vec![],
                any_available: false
            },
        );
        assert_eq!(
            gemini_oauth_model_availability(&deadlines, u64::MAX)
                .unwrap()
                .eligible,
            [true, true, true, true],
        );
    }

    #[test]
    fn gemini_oauth_preference_moves_existing_model_once_preserving_stable_order() {
        let models = vec![
            "gemini-3-pro-preview".to_string(),
            "東京🔥".to_string(),
            "gemini-2.5-flash".to_string(),
            "東京🔥".to_string(),
            "other".to_string(),
        ];
        assert_eq!(
            gemini_oauth_preferred_model_chain(&models, None).unwrap(),
            models
        );
        assert_eq!(
            gemini_oauth_preferred_model_chain(&models, Some("unknown")).unwrap(),
            models,
        );
        assert_eq!(
            gemini_oauth_preferred_model_chain(&models, Some("東京🔥")).unwrap(),
            [
                "東京🔥",
                "gemini-3-pro-preview",
                "gemini-2.5-flash",
                "other"
            ],
        );
        assert_eq!(
            gemini_oauth_preferred_model_chain(&models, Some("GEMINI-2.5-FLASH")).unwrap(),
            models,
        );
        assert_eq!(
            gemini_oauth_preferred_model_chain(&[], Some("abc")).unwrap(),
            Vec::<String>::new()
        );
        assert_eq!(
            gemini_oauth_preferred_model_chain(&["".to_string(), "model".to_string()], Some(""))
                .unwrap(),
            ["".to_string(), "model".to_string()],
        );
    }

    #[test]
    fn code_assist_policy_preserves_endpoint_normalization() {
        assert_eq!(
            normalize_gemini_code_assist_endpoint(" https://example.test/v1/// ").unwrap(),
            Some("https://example.test/v1".to_string())
        );
        assert_eq!(
            normalize_gemini_code_assist_endpoint(" /// ").unwrap(),
            None
        );
        assert_eq!(normalize_gemini_code_assist_endpoint(" \t ").unwrap(), None);
    }

    #[test]
    fn code_assist_policy_preserves_tier_label_semantics() {
        assert_eq!(
            gemini_code_assist_tier_label(Some("free-tier"), None).unwrap(),
            Some("free".to_string())
        );
        assert_eq!(
            gemini_code_assist_tier_label(Some(" Custom-tier "), Some("ignored")).unwrap(),
            Some("custom".to_string())
        );
        assert_eq!(
            gemini_code_assist_tier_label(Some(" FREE-TIER "), None).unwrap(),
            Some("free-tier".to_string())
        );
        assert_eq!(
            gemini_code_assist_tier_label(Some("-tier"), None).unwrap(),
            Some(String::new())
        );
        assert_eq!(
            gemini_code_assist_tier_label(Some("  "), Some("Google One AI ULTRA plan")).unwrap(),
            Some("ultra".to_string())
        );
        assert_eq!(
            gemini_code_assist_tier_label(None, Some(" Standard workspace ")).unwrap(),
            Some("standard".to_string())
        );
        assert_eq!(
            gemini_code_assist_tier_label(None, Some("Custom Plan")).unwrap(),
            Some("Custom Plan".to_string())
        );
        assert_eq!(gemini_code_assist_tier_label(None, None).unwrap(), None);
    }
}
