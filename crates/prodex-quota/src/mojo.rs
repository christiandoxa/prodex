pub(super) use prodex_mojo_core::quota::{
    pressure_band, quota_window_pressure, remaining_percent, window_status,
};

pub(crate) fn gemini_bucket_numeric_batch(
    buckets: &[crate::GeminiQuotaBucket],
) -> Result<Vec<prodex_mojo_core::quota::GeminiBucketNumericOutput>, prodex_mojo_core::MojoError> {
    let inputs = buckets
        .iter()
        .map(|bucket| prodex_mojo_core::quota::GeminiBucketTextInput {
            remaining_amount: bucket.remaining_amount.as_deref(),
            remaining_fraction: bucket.remaining_fraction,
        })
        .collect::<Vec<_>>();
    prodex_mojo_core::quota::gemini_bucket_text_numeric_batch(&inputs)
}

pub(crate) fn quota_capacity_batch(
    inputs: &[prodex_mojo_core::quota::QuotaCapacityInput],
    route_kind: i64,
) -> Result<Vec<prodex_mojo_core::quota::QuotaCapacityOutput>, prodex_mojo_core::MojoError> {
    let mut outputs = Vec::with_capacity(inputs.len());
    for batch in inputs.chunks(prodex_mojo_core::quota::QUOTA_CAPACITY_BATCH_MAX_COUNT) {
        outputs.extend(prodex_mojo_core::quota::quota_capacity_batch(
            batch, route_kind,
        )?);
    }
    Ok(outputs)
}

pub(super) fn openai_model_kind(model: Option<&str>) -> i64 {
    prodex_mojo_core::quota::openai_model_kind(model)
        .expect("Mojo OpenAI model classification failed")
}

pub(super) fn luna_reserve_identifier(
    model_slug: Option<&str>,
    limit_id: Option<&str>,
    limit_name: Option<&str>,
    metered_feature: Option<&str>,
) -> bool {
    prodex_mojo_core::quota::luna_reserve_identifier(
        model_slug,
        limit_id,
        limit_name,
        metered_feature,
    )
    .expect("Mojo Luna reserve identifier classification failed")
}

pub(super) fn openai_model_capacity_plan_with_observations(
    input: prodex_mojo_core::quota::OpenAiModelCapacityObservedInput,
    observation: prodex_mojo_core::quota::OpenAiModelCapacityObservation,
) -> prodex_mojo_core::quota::OpenAiModelCapacityPlan {
    prodex_mojo_core::quota::openai_model_capacity_plan_with_observations(input, observation)
        .expect("Mojo OpenAI model capacity observation planning failed")
}
