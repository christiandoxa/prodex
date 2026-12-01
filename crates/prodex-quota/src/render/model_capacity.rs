use super::windows::required_window_snapshot_at;
use super::{
    MainWindowSnapshot, UsageResponse, WindowPair, find_main_window,
    openai_quota_runtime_window_pair, window_pair_has_ready_limit,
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
    model_kind(model) == ModelKind::Luna
}

pub fn openai_model_is_retired_spark(model: Option<&str>) -> bool {
    model_kind(model) == ModelKind::RetiredSpark
}

pub fn openai_quota_runtime_window_pair_for_model<'a>(
    usage: &'a UsageResponse,
    model: Option<&str>,
) -> Option<&'a WindowPair> {
    if model.is_none() {
        return openai_quota_runtime_window_pair(usage);
    }
    openai_model_capacity_plan_for_usage(usage, false, model).selected_pair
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
    additional_rate_limit_model_slug(additional)
        .is_some_and(|slug| identifier_bytes(slug).eq(*b"gpt56luna"))
        && [
            additional.limit_id.as_deref(),
            additional.limit_name.as_deref(),
            additional.metered_feature.as_deref(),
        ]
        .into_iter()
        .flatten()
        .any(|name| {
            identifier_bytes(name).eq(*b"gptreserve")
                || (identifier_contains(name, b"luna") && identifier_contains(name, b"reserve"))
        })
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

#[derive(Clone, Copy, PartialEq, Eq)]
enum ModelKind {
    Unspecified,
    Luna,
    RetiredSpark,
    Other,
}

fn model_kind(model: Option<&str>) -> ModelKind {
    let Some(model) = model else {
        return ModelKind::Unspecified;
    };
    let model = identifier_bytes(model);
    if model.clone().eq(*b"luna") || model.clone().eq(*b"gpt56luna") {
        ModelKind::Luna
    } else if model.clone().eq(*b"spark")
        || model.clone().eq(*b"gpt53codexspark")
        || model.eq(*b"gpt53spark")
    {
        ModelKind::RetiredSpark
    } else {
        ModelKind::Other
    }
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

struct ModelCapacityPlan<'a> {
    selected_pair: Option<&'a WindowPair>,
    ready: bool,
    supports: bool,
    unknown_luna_capacity: bool,
}

fn openai_model_capacity_plan_for_usage<'a>(
    usage: &'a UsageResponse,
    include_code_review: bool,
    model: Option<&str>,
) -> ModelCapacityPlan<'a> {
    let model = model_kind(model);
    let regular = usage.rate_limit.as_ref();
    let regular_ready = regular.is_some_and(window_pair_has_ready_limit);
    let (selected_pair, ready) = match model {
        ModelKind::RetiredSpark => (None, false),
        ModelKind::Luna if !regular_ready => match ready_luna_reserve(usage) {
            Some(reserve) => (Some(&reserve.rate_limit), true),
            None => (regular, false),
        },
        ModelKind::Unspecified | ModelKind::Luna | ModelKind::Other => (regular, regular_ready),
    };
    let unknown_luna_capacity = model == ModelKind::Luna
        && regular.is_some_and(|pair| {
            let windows = [pair.primary_window.as_ref(), pair.secondary_window.as_ref()];
            !regular_ready
                && !super::windows::window_pair_has_blocking_admission(pair)
                && windows
                    .into_iter()
                    .flatten()
                    .any(|window| window.used_percent.is_none())
                && windows
                    .into_iter()
                    .flatten()
                    .all(|window| window.used_percent.is_none_or(|used| used < 100))
        });
    let code_review_exhausted = include_code_review
        && usage.code_review_rate_limit.as_ref().is_some_and(|pair| {
            ["5h", "weekly"].into_iter().any(|label| {
                find_main_window(pair, label)
                    .and_then(|window| window.used_percent)
                    .is_some_and(|used| used >= 100)
            })
        });
    ModelCapacityPlan {
        selected_pair,
        ready,
        supports: (ready || unknown_luna_capacity) && !code_review_exhausted,
        unknown_luna_capacity,
    }
}
