//! OpenAI model aliases, capacity windows, and reserve selection.
use super::{
    QUOTA_MODEL_KIND_LUNA, QUOTA_MODEL_KIND_NONE, QUOTA_MODEL_KIND_OTHER,
    QUOTA_MODEL_KIND_RETIRED_SPARK, QUOTA_MODEL_PAIR_DEFAULT, QUOTA_MODEL_PAIR_NONE,
    QUOTA_MODEL_PAIR_REGULAR, QUOTA_MODEL_PAIR_RESERVE,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenAiModelCapacityInput {
    pub model_kind: i64,
    pub regular_present: bool,
    pub regular_ready: bool,
    pub generic_ready: bool,
    pub reserve_ready: bool,
    pub regular_blocked: bool,
    pub any_unknown_window: bool,
    pub any_exhausted_window: bool,
    pub include_code_review: bool,
    pub code_review_ready: bool,
}

/// Provider window observations used for model-specific capacity decisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct OpenAiModelCapacityObservation {
    pub regular_primary_window_present: bool,
    pub regular_primary_used_percent: Option<i64>,
    pub regular_secondary_window_present: bool,
    pub regular_secondary_used_percent: Option<i64>,
    pub code_review_primary_used_percent: Option<i64>,
    pub code_review_secondary_used_percent: Option<i64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenAiModelCapacityObservedInput {
    pub model_kind: i64,
    pub regular_present: bool,
    pub regular_ready: bool,
    pub generic_ready: bool,
    pub reserve_ready: bool,
    pub regular_blocked: bool,
    pub include_code_review: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenAiModelCapacityPlan {
    pub selected_pair: i64,
    pub ready: bool,
    pub supports: bool,
    pub unknown_luna_capacity: bool,
}

pub fn openai_model_kind(model: Option<&str>) -> Result<i64, crate::MojoError> {
    let Some(model) = model else {
        return Ok(QUOTA_MODEL_KIND_NONE);
    };
    let model = identifier_bytes(model);
    Ok(
        if model.clone().eq(*b"luna") || model.clone().eq(*b"gpt56luna") {
            QUOTA_MODEL_KIND_LUNA
        } else if model.clone().eq(*b"spark")
            || model.clone().eq(*b"gpt53codexspark")
            || model.eq(*b"gpt53spark")
        {
            QUOTA_MODEL_KIND_RETIRED_SPARK
        } else {
            QUOTA_MODEL_KIND_OTHER
        },
    )
}

pub fn luna_reserve_identifier(
    model_slug: Option<&str>,
    limit_id: Option<&str>,
    limit_name: Option<&str>,
    metered_feature: Option<&str>,
) -> Result<bool, crate::MojoError> {
    Ok(
        model_slug.is_some_and(|slug| identifier_bytes(slug).eq(*b"gpt56luna"))
            && [limit_id, limit_name, metered_feature]
                .into_iter()
                .flatten()
                .any(|name| {
                    identifier_bytes(name).eq(*b"gptreserve")
                        || (identifier_contains(name, b"luna")
                            && identifier_contains(name, b"reserve"))
                }),
    )
}

fn identifier_bytes(value: &str) -> impl Iterator<Item = u8> + Clone + '_ {
    value
        .bytes()
        .filter(u8::is_ascii_alphanumeric)
        .map(|byte| byte.to_ascii_lowercase())
}

fn identifier_contains(value: &str, needle: &[u8]) -> bool {
    let Some((&first, rest)) = needle.split_first() else {
        return true;
    };
    let mut bytes = identifier_bytes(value);
    while let Some(byte) = bytes.next() {
        if byte == first && bytes.clone().take(rest.len()).eq(rest.iter().copied()) {
            return true;
        }
    }
    false
}

pub fn openai_model_capacity_plan(
    input: OpenAiModelCapacityInput,
) -> Result<OpenAiModelCapacityPlan, crate::MojoError> {
    let unknown_luna_capacity = input.regular_present
        && !input.regular_blocked
        && !input.regular_ready
        && input.any_unknown_window
        && !input.any_exhausted_window;
    let regular_pair = if input.regular_present {
        QUOTA_MODEL_PAIR_REGULAR
    } else {
        QUOTA_MODEL_PAIR_NONE
    };
    let (selected_pair, ready) = match input.model_kind {
        QUOTA_MODEL_KIND_NONE => (QUOTA_MODEL_PAIR_DEFAULT, input.generic_ready),
        QUOTA_MODEL_KIND_RETIRED_SPARK => (QUOTA_MODEL_PAIR_NONE, false),
        QUOTA_MODEL_KIND_LUNA if input.regular_ready => (QUOTA_MODEL_PAIR_REGULAR, true),
        QUOTA_MODEL_KIND_LUNA if input.reserve_ready => (QUOTA_MODEL_PAIR_RESERVE, true),
        QUOTA_MODEL_KIND_LUNA => (regular_pair, false),
        QUOTA_MODEL_KIND_OTHER => (regular_pair, input.regular_ready),
        _ => return Err(crate::MojoError::InvalidInput),
    };
    let supports = (ready || (input.model_kind == QUOTA_MODEL_KIND_LUNA && unknown_luna_capacity))
        && (!input.include_code_review || input.code_review_ready);
    Ok(OpenAiModelCapacityPlan {
        selected_pair,
        ready,
        supports,
        unknown_luna_capacity,
    })
}

pub fn openai_model_capacity_plan_with_observations(
    input: OpenAiModelCapacityObservedInput,
    observation: OpenAiModelCapacityObservation,
) -> Result<OpenAiModelCapacityPlan, crate::MojoError> {
    let exhausted = |primary: Option<i64>, secondary: Option<i64>| {
        primary.into_iter().chain(secondary).any(|used| used >= 100)
    };
    openai_model_capacity_plan(OpenAiModelCapacityInput {
        model_kind: input.model_kind,
        regular_present: input.regular_present,
        regular_ready: input.regular_ready,
        generic_ready: input.generic_ready,
        reserve_ready: input.reserve_ready,
        regular_blocked: input.regular_blocked,
        any_unknown_window: input.regular_present
            && ((observation.regular_primary_window_present
                && observation.regular_primary_used_percent.is_none())
                || (observation.regular_secondary_window_present
                    && observation.regular_secondary_used_percent.is_none())),
        any_exhausted_window: input.regular_present
            && exhausted(
                observation.regular_primary_used_percent,
                observation.regular_secondary_used_percent,
            ),
        include_code_review: input.include_code_review,
        code_review_ready: !exhausted(
            observation.code_review_primary_used_percent,
            observation.code_review_secondary_used_percent,
        ),
    })
}
