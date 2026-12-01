use super::deserialize_null_default;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize)]
pub struct UsageResponse {
    pub email: Option<String>,
    pub plan_type: Option<String>,
    pub rate_limit: Option<WindowPair>,
    pub code_review_rate_limit: Option<WindowPair>,
    #[serde(default, alias = "rateLimitResetCredits")]
    pub rate_limit_reset_credits: Option<RateLimitResetCreditsSummary>,
    #[serde(default, deserialize_with = "deserialize_null_default")]
    pub additional_rate_limits: Vec<AdditionalRateLimit>,
}

impl<'de> Deserialize<'de> for UsageResponse {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = RawUsageResponse::deserialize(deserializer)?;
        let mut indexed_main = None;
        let mut additional_rate_limits = raw.additional_rate_limits;
        let original_count = additional_rate_limits.len();
        for (key, pair) in raw.rate_limits_by_limit_id.unwrap_or_default() {
            let limit_id = extra_text(&pair, ["limit_id", "limitId"]);
            if key.eq_ignore_ascii_case("codex")
                || limit_id.is_some_and(|id| id.eq_ignore_ascii_case("codex"))
            {
                indexed_main.get_or_insert(pair);
                continue;
            }
            if additional_rate_limits[..original_count]
                .iter()
                .any(|limit| {
                    limit
                        .limit_id
                        .as_deref()
                        .is_some_and(|id| id.eq_ignore_ascii_case(&key))
                })
            {
                continue;
            }
            let limit_id = limit_id
                .map(str::to_owned)
                .or_else(|| (!key.trim().is_empty()).then_some(key));
            additional_rate_limits.push(AdditionalRateLimit {
                limit_id,
                limit_name: extra_text(&pair, ["limit_name", "limitName"]).map(str::to_owned),
                metered_feature: extra_text(&pair, ["metered_feature", "meteredFeature"])
                    .map(str::to_owned),
                allowed: pair.allowed,
                limit_reached: pair.limit_reached,
                extra: pair.extra.clone(),
                rate_limit: pair,
            });
        }

        let mut rate_limit = indexed_main.or(raw.rate_limit).or(raw.rate_limits);
        if let Some(pair) = rate_limit.as_mut() {
            let ordinary = raw
                .extra
                .get("ordinaryUsageAllowed")
                .or_else(|| raw.extra.get("ordinary_usage_allowed"));
            if ordinary.and_then(serde_json::Value::as_bool) == Some(false)
                || raw
                    .rate_limit_reached_type
                    .is_some_and(|value| !value.is_null())
            {
                pair.allowed = Some(false);
            }
            if let Some(value) = ordinary.filter(|value| !value.is_boolean()) {
                pair.extra
                    .insert("ordinaryUsageAllowed".to_owned(), value.clone());
            }
            for (preferred, legacy) in [
                ("rateLimitUpsell", "rate_limit_upsell"),
                ("accountId", "account_id"),
            ] {
                if let Some(value) = raw.extra.get(preferred).or_else(|| raw.extra.get(legacy)) {
                    pair.extra.insert(preferred.to_owned(), value.clone());
                }
            }
        }
        let plan_type = raw.plan_type.or_else(|| {
            extra_text(rate_limit.as_ref()?, ["plan_type", "planType"]).map(str::to_owned)
        });

        Ok(Self {
            email: raw.email,
            plan_type,
            rate_limit,
            code_review_rate_limit: raw.code_review_rate_limit,
            rate_limit_reset_credits: raw.rate_limit_reset_credits,
            additional_rate_limits,
        })
    }
}

#[derive(Debug, Deserialize)]
struct RawUsageResponse {
    #[serde(default)]
    email: Option<String>,
    #[serde(default, alias = "planType")]
    plan_type: Option<String>,
    #[serde(default)]
    rate_limit: Option<WindowPair>,
    #[serde(default, rename = "rateLimits", alias = "rate_limits")]
    rate_limits: Option<WindowPair>,
    #[serde(default, alias = "codeReviewRateLimit")]
    code_review_rate_limit: Option<WindowPair>,
    #[serde(default, alias = "rateLimitResetCredits")]
    rate_limit_reset_credits: Option<RateLimitResetCreditsSummary>,
    #[serde(
        default,
        alias = "additionalRateLimits",
        deserialize_with = "deserialize_null_default"
    )]
    additional_rate_limits: Vec<AdditionalRateLimit>,
    #[serde(default, alias = "rateLimitsByLimitId")]
    rate_limits_by_limit_id: Option<BTreeMap<String, WindowPair>>,
    #[serde(default, alias = "rateLimitReachedType")]
    rate_limit_reached_type: Option<serde_json::Value>,
    #[serde(flatten)]
    extra: BTreeMap<String, serde_json::Value>,
}

fn extra_text<'a>(pair: &'a WindowPair, keys: [&str; 2]) -> Option<&'a str> {
    keys.into_iter().find_map(|key| {
        pair.extra
            .get(key)
            .and_then(serde_json::Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
    })
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RateLimitResetCreditsSummary {
    #[serde(rename = "availableCount", alias = "available_count")]
    pub available_count: i64,
    /// Display-only enrichment; the usage JSON contract remains unchanged.
    #[serde(skip)]
    pub next_expiry: super::RateLimitResetCreditExpiry,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct WindowPair {
    /// Explicit backend admission state. `None` means unavailable, not denied.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed: Option<bool>,
    #[serde(
        default,
        alias = "limitReached",
        skip_serializing_if = "Option::is_none"
    )]
    pub limit_reached: Option<bool>,
    #[serde(default, alias = "primary", alias = "primaryWindow")]
    pub primary_window: Option<UsageWindow>,
    #[serde(default, alias = "secondary", alias = "secondaryWindow")]
    pub secondary_window: Option<UsageWindow>,
    /// Preserve future fields from the provider's rate-limit object.
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdditionalRateLimit {
    /// Optional backend bucket identifier. Unknown identifiers remain generic and non-routable.
    #[serde(default, alias = "limitId", skip_serializing_if = "Option::is_none")]
    pub limit_id: Option<String>,
    #[serde(alias = "limitName")]
    pub limit_name: Option<String>,
    #[serde(alias = "meteredFeature")]
    pub metered_feature: Option<String>,
    #[serde(
        default,
        alias = "rateLimit",
        deserialize_with = "deserialize_null_default"
    )]
    pub rate_limit: WindowPair,
    /// Exact backend admission state when the usage endpoint provides it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[serde(alias = "limitReached")]
    pub limit_reached: Option<bool>,
    /// Retain fields introduced by a newer usage endpoint; unknown fields are not routing authority.
    #[serde(flatten)]
    pub extra: BTreeMap<String, serde_json::Value>,
}

#[derive(Debug, Clone, Serialize)]
pub struct UsageWindow {
    pub used_percent: Option<i64>,
    pub reset_at: Option<i64>,
    pub limit_window_seconds: Option<i64>,
}

impl<'de> Deserialize<'de> for UsageWindow {
    fn deserialize<D>(deserializer: D) -> std::result::Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = RawUsageWindow::deserialize(deserializer)?;
        Ok(Self {
            used_percent: raw.used_percent,
            reset_at: raw.reset_at,
            limit_window_seconds: raw
                .limit_window_seconds
                .or_else(|| raw.window_duration_mins?.checked_mul(60)),
        })
    }
}

#[derive(Debug, Deserialize)]
struct RawUsageWindow {
    #[serde(default, alias = "usedPercent")]
    used_percent: Option<i64>,
    #[serde(default, alias = "resetAt", alias = "resetsAt")]
    reset_at: Option<i64>,
    #[serde(default, alias = "limitWindowSeconds")]
    limit_window_seconds: Option<i64>,
    #[serde(default, alias = "windowDurationMins")]
    window_duration_mins: Option<i64>,
}
