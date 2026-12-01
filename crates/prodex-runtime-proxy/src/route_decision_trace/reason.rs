use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::{RUNTIME_ROUTE_DECISION_TRACE_MAX_IDENTIFIER_BYTES, RuntimeRouteDecisionStage};

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeRouteDecisionReasonKind {
    AuthFailureBackoff,
    SelectionBackoff,
    RouteCircuitOpen,
    RouteCircuitHalfOpenProbeWait,
    ProfileHealth,
    ProfilePerformance,
    QuotaProbeUnavailable,
    StalePersistedQuota,
    QuotaHealthy,
    QuotaThin,
    QuotaCritical,
    QuotaExhausted,
    QuotaUnknown,
    QuotaExhaustedBeforeSend,
    QuotaWindowsUnavailable,
    ProfileInflightSoftLimit,
    AuthNotQuotaCompatible,
    PromptCacheAffinity,
    NegativeCache,
    Excluded,
    AffinityOwnerUnavailable,
    SelectionFailed,
    Compatible,
    EndpointUnsupported,
    RequiredCapabilityMissing,
    CatalogEntryUnavailable,
    ContextWindowUnknown,
    ContextWindowExceeded,
    OutputLimitUnknown,
    RequestedOutputExceedsModelLimit,
    ReasoningReserveUnsupported,
    ReasoningReserveExcessive,
    MalformedRequestLimits,
    OutputLimitClamped,
}

const REASONS: [(
    RuntimeRouteDecisionReasonKind,
    &str,
    RuntimeRouteDecisionStage,
); 34] = {
    use RuntimeRouteDecisionReasonKind::*;
    use RuntimeRouteDecisionStage::*;
    [
        (AuthFailureBackoff, "auth_failure_backoff", Authentication),
        (SelectionBackoff, "selection_backoff", CircuitAndBackoff),
        (RouteCircuitOpen, "route_circuit_open", CircuitAndBackoff),
        (
            RouteCircuitHalfOpenProbeWait,
            "route_circuit_half_open_probe_wait",
            CircuitAndBackoff,
        ),
        (ProfileHealth, "profile_health", Ranking),
        (ProfilePerformance, "profile_performance", Ranking),
        (QuotaProbeUnavailable, "quota_probe_unavailable", Quota),
        (StalePersistedQuota, "stale_persisted_quota", Quota),
        (QuotaHealthy, "quota_healthy", Quota),
        (QuotaThin, "quota_thin", Quota),
        (QuotaCritical, "quota_critical", Quota),
        (QuotaExhausted, "quota_exhausted", Quota),
        (QuotaUnknown, "quota_unknown", Quota),
        (
            QuotaExhaustedBeforeSend,
            "quota_exhausted_before_send",
            Quota,
        ),
        (QuotaWindowsUnavailable, "quota_windows_unavailable", Quota),
        (
            ProfileInflightSoftLimit,
            "profile_inflight_soft_limit",
            Admission,
        ),
        (
            AuthNotQuotaCompatible,
            "auth_not_quota_compatible",
            Authentication,
        ),
        (PromptCacheAffinity, "prompt_cache_affinity", Ranking),
        (NegativeCache, "negative_cache", Affinity),
        (Excluded, "excluded", Affinity),
        (
            AffinityOwnerUnavailable,
            "affinity_owner_unavailable",
            Affinity,
        ),
        (SelectionFailed, "selection_failed", FinalSelection),
        (Compatible, "compatible", RequestConstraints),
        (
            EndpointUnsupported,
            "endpoint_unsupported",
            EndpointCapability,
        ),
        (
            RequiredCapabilityMissing,
            "required_capability_missing",
            EndpointCapability,
        ),
        (
            CatalogEntryUnavailable,
            "catalog_entry_unavailable",
            ModelResolution,
        ),
        (
            ContextWindowUnknown,
            "context_window_unknown",
            RequestConstraints,
        ),
        (
            ContextWindowExceeded,
            "context_window_exceeded",
            RequestConstraints,
        ),
        (
            OutputLimitUnknown,
            "output_limit_unknown",
            RequestConstraints,
        ),
        (
            RequestedOutputExceedsModelLimit,
            "requested_output_exceeds_model_limit",
            RequestConstraints,
        ),
        (
            ReasoningReserveUnsupported,
            "reasoning_reserve_unsupported",
            RequestConstraints,
        ),
        (
            ReasoningReserveExcessive,
            "reasoning_reserve_excessive",
            RequestConstraints,
        ),
        (
            MalformedRequestLimits,
            "malformed_request_limits",
            RequestConstraints,
        ),
        (
            OutputLimitClamped,
            "output_limit_clamped",
            RequestConstraints,
        ),
    ]
};

impl RuntimeRouteDecisionReasonKind {
    pub fn as_str(self) -> &'static str {
        REASONS[self as usize].1
    }

    pub fn from_label(label: &str) -> Option<Self> {
        REASONS
            .iter()
            .find_map(|&(kind, name, _)| (name == label).then_some(kind))
    }

    pub fn rejection_stage(self) -> RuntimeRouteDecisionStage {
        REASONS[self as usize].2
    }
}

pub(crate) fn runtime_route_reason_kind_from_tag(
    tag: u8,
) -> Option<RuntimeRouteDecisionReasonKind> {
    REASONS.get(usize::from(tag)).map(|row| row.0)
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RuntimeRouteDecisionReason {
    Known(RuntimeRouteDecisionReasonKind),
    Unknown(String),
}

impl RuntimeRouteDecisionReason {
    pub fn known(reason: RuntimeRouteDecisionReasonKind) -> Self {
        Self::Known(reason)
    }

    pub fn from_label(label: &str) -> Self {
        RuntimeRouteDecisionReasonKind::from_label(label)
            .map(Self::Known)
            .unwrap_or_else(|| Self::Unknown(runtime_route_trace_reason_label(label)))
    }

    pub fn as_str(&self) -> &str {
        match self {
            Self::Known(reason) => reason.as_str(),
            Self::Unknown(reason) => reason,
        }
    }

    pub fn rejection_stage(&self) -> Option<RuntimeRouteDecisionStage> {
        match self {
            Self::Known(reason) => Some(reason.rejection_stage()),
            Self::Unknown(_) => None,
        }
    }
}

impl Serialize for RuntimeRouteDecisionReason {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> Deserialize<'de> for RuntimeRouteDecisionReason {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        String::deserialize(deserializer).map(|label| Self::from_label(&label))
    }
}

impl From<RuntimeRouteDecisionReasonKind> for RuntimeRouteDecisionReason {
    fn from(reason: RuntimeRouteDecisionReasonKind) -> Self {
        Self::Known(reason)
    }
}

fn runtime_route_trace_reason_label(value: &str) -> String {
    let value = value.trim();
    if !value.is_empty()
        && value.len() <= RUNTIME_ROUTE_DECISION_TRACE_MAX_IDENTIFIER_BYTES
        && value
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    {
        value.to_owned()
    } else {
        "unknown".to_owned()
    }
}
