use super::windows::required_window_snapshot_at;
use super::{
    MainWindowSnapshot, UsageResponse, WindowPair, find_main_window, openai_quota_has_ready_limit,
    openai_quota_runtime_window_pair, window_pair_has_ready_limit,
};
use prodex_mojo_core::quota::{
    OpenAiModelCapacityObservation, OpenAiModelCapacityObservedInput, OpenAiModelCapacityPlan,
    QUOTA_MODEL_KIND_LUNA, QUOTA_MODEL_KIND_NONE, QUOTA_MODEL_KIND_RETIRED_SPARK,
    QUOTA_MODEL_PAIR_DEFAULT, QUOTA_MODEL_PAIR_NONE, QUOTA_MODEL_PAIR_REGULAR,
    QUOTA_MODEL_PAIR_RESERVE, luna_reserve_identifier,
    openai_model_capacity_plan_with_observations, openai_model_kind,
};

pub fn required_window_snapshot_for_pair_at(
    pair: &WindowPair,
    label: &str,
    now: i64,
) -> Option<MainWindowSnapshot> {
    required_window_snapshot_at(pair, label, now)
}

pub const OPENAI_LUNA_MODEL: &str = "gpt-5.6-luna";
pub const OPENAI_LUNA_RESERVE_MODEL: &str = "gpt-reserve";

pub fn openai_model_is_luna(model: Option<&str>) -> bool {
    openai_model_kind(model).expect("valid OpenAI model kind") == QUOTA_MODEL_KIND_LUNA
}

pub fn openai_model_is_retired_spark(model: Option<&str>) -> bool {
    openai_model_kind(model).expect("valid OpenAI model kind") == QUOTA_MODEL_KIND_RETIRED_SPARK
}

pub fn openai_quota_runtime_window_pair_for_model<'a>(
    usage: &'a UsageResponse,
    model: Option<&str>,
) -> Option<&'a WindowPair> {
    if model.is_none() {
        return openai_quota_runtime_window_pair(usage);
    }

    let plan = openai_model_capacity_plan_for_usage(usage, false, model);
    match plan.selected_pair {
        QUOTA_MODEL_PAIR_REGULAR => usage.rate_limit.as_ref(),
        QUOTA_MODEL_PAIR_RESERVE => ready_luna_reserve(usage).map(|reserve| &reserve.rate_limit),
        QUOTA_MODEL_PAIR_NONE => None,
        QUOTA_MODEL_PAIR_DEFAULT => openai_quota_runtime_window_pair(usage),
        _ => unreachable!("validated model-capacity pair"),
    }
}

pub fn openai_quota_has_ready_limit_for_model(usage: &UsageResponse, model: Option<&str>) -> bool {
    openai_model_capacity_plan_for_usage(usage, false, model).ready
}

pub fn openai_quota_has_ready_luna_reserve(usage: &UsageResponse) -> bool {
    ready_luna_reserve(usage).is_some()
}

pub fn openai_quota_has_ready_regular_limit(usage: &UsageResponse) -> bool {
    usage
        .rate_limit
        .as_ref()
        .is_some_and(window_pair_has_ready_limit)
}

pub fn additional_rate_limit_is_luna_reserve(additional: &super::AdditionalRateLimit) -> bool {
    luna_reserve_identifier(
        additional_rate_limit_model_slug(additional),
        additional.limit_id.as_deref(),
        additional.limit_name.as_deref(),
        additional.metered_feature.as_deref(),
    )
    .expect("valid OpenAI quota reserve identifier")
}

pub fn openai_effective_model_for_usage(
    usage: &UsageResponse,
    requested_model: Option<&str>,
    authenticated_account_id: Option<&str>,
    fetched_for_authenticated_account: bool,
) -> Option<&'static str> {
    if requested_model != Some(OPENAI_LUNA_MODEL)
        || usage.rate_limit.as_ref()?.allowed != Some(false)
        || !openai_usage_account_matches(
            usage,
            authenticated_account_id,
            fetched_for_authenticated_account,
        )
        || !openai_quota_has_ready_luna_reserve(usage)
    {
        return None;
    }
    Some(OPENAI_LUNA_RESERVE_MODEL)
}

fn ready_luna_reserve(usage: &UsageResponse) -> Option<&super::AdditionalRateLimit> {
    usage.additional_rate_limits.iter().find(|additional| {
        additional_rate_limit_is_luna_reserve(additional)
            && super::additional_rate_limit_is_usable(additional)
    })
}

fn openai_usage_account_matches(
    usage: &UsageResponse,
    authenticated_account_id: Option<&str>,
    fetched_for_authenticated_account: bool,
) -> bool {
    let authenticated_account_id = authenticated_account_id.filter(|id| !id.is_empty());
    let response_account_id = usage.rate_limit.as_ref().and_then(|pair| {
        ["accountId", "account_id"].into_iter().find_map(|key| {
            pair.extra
                .get(key)
                .and_then(serde_json::Value::as_str)
                .filter(|id| !id.is_empty())
        })
    });
    match response_account_id {
        Some(response_account_id) => authenticated_account_id == Some(response_account_id),
        None => fetched_for_authenticated_account && authenticated_account_id.is_some(),
    }
}

pub(crate) fn additional_rate_limit_model_slug(
    additional: &super::AdditionalRateLimit,
) -> Option<&str> {
    ["normal_model_slug", "normalModelSlug"]
        .into_iter()
        .find_map(|key| {
            additional
                .extra
                .get(key)
                .or_else(|| additional.rate_limit.extra.get(key))
                .and_then(serde_json::Value::as_str)
                .map(str::trim)
                .filter(|value| !value.is_empty())
        })
}

pub fn openai_usage_has_unknown_luna_capacity(usage: &UsageResponse) -> bool {
    openai_model_capacity_plan_for_usage(usage, false, Some(OPENAI_LUNA_MODEL))
        .unknown_luna_capacity
}

pub fn openai_usage_supports_model(
    usage: &UsageResponse,
    include_code_review: bool,
    model: Option<&str>,
) -> bool {
    openai_model_capacity_plan_for_usage(usage, include_code_review, model).supports
}

fn openai_model_capacity_plan_for_usage(
    usage: &UsageResponse,
    include_code_review: bool,
    model: Option<&str>,
) -> OpenAiModelCapacityPlan {
    let regular = usage.rate_limit.as_ref();
    let regular_ready = openai_quota_has_ready_regular_limit(usage);
    let regular_blocked = regular.is_some_and(super::windows::window_pair_has_blocking_admission);
    let code_review = usage.code_review_rate_limit.as_ref();
    let model_kind = openai_model_kind(model).expect("valid OpenAI model kind");
    openai_model_capacity_plan_with_observations(
        OpenAiModelCapacityObservedInput {
            model_kind,
            regular_present: regular.is_some(),
            regular_ready,
            generic_ready: model_kind == QUOTA_MODEL_KIND_NONE
                && openai_quota_has_ready_limit(usage),
            reserve_ready: model_kind == QUOTA_MODEL_KIND_LUNA
                && ready_luna_reserve(usage).is_some(),
            regular_blocked,
            include_code_review,
        },
        OpenAiModelCapacityObservation {
            regular_primary_window_present: regular
                .is_some_and(|pair| pair.primary_window.is_some()),
            regular_primary_used_percent: regular
                .and_then(|pair| pair.primary_window.as_ref())
                .and_then(|window| window.used_percent),
            regular_secondary_window_present: regular
                .is_some_and(|pair| pair.secondary_window.is_some()),
            regular_secondary_used_percent: regular
                .and_then(|pair| pair.secondary_window.as_ref())
                .and_then(|window| window.used_percent),
            code_review_primary_used_percent: code_review
                .and_then(|pair| find_main_window(pair, "5h"))
                .and_then(|window| window.used_percent),
            code_review_secondary_used_percent: code_review
                .and_then(|pair| find_main_window(pair, "weekly"))
                .and_then(|window| window.used_percent),
        },
    )
    .expect("valid OpenAI model capacity input")
}
