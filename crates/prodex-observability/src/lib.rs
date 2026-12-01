#![forbid(unsafe_code)]
//! Bounded operational metric names, labels, and histogram aggregation.

mod metric_label;
pub use metric_label::{TelemetryAttribute, TelemetryAttributeError};

mod operational_metrics;
pub use operational_metrics::{
    OperationalMetricInputError, histogram_bucket_bounds, observe_histogram,
    operational_metric_label_order,
};

fn planned_metric_label(
    key: &str,
    value: &str,
) -> Result<TelemetryAttribute, TelemetryAttributeError> {
    let label = TelemetryAttribute::metric_label(key, value);
    label.as_metric_label()?;
    Ok(label)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApiRouteKind {
    Responses,
    Compact,
    Websocket,
    ControlPlane,
    Health,
}

impl ApiRouteKind {
    fn metric_label(self) -> &'static str {
        match self {
            Self::Responses => "responses",
            Self::Compact => "compact",
            Self::Websocket => "websocket",
            Self::ControlPlane => "control_plane",
            Self::Health => "health",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApiStatusClass {
    Informational,
    Success,
    Redirection,
    ClientError,
    ServerError,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ApiAdmissionResult {
    Accepted,
    GlobalLimitReached,
    RouteLimitReached,
    QueueFull,
    Draining,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApiRedMetricPlan {
    pub request_count_metric_name: &'static str,
    pub duration_metric_name: &'static str,
    pub increment: u64,
    pub duration_ms: u64,
    pub route_label: TelemetryAttribute,
    pub status_label: TelemetryAttribute,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ApiAdmissionMetricPlan {
    pub metric_name: &'static str,
    pub increment: u64,
    pub route_label: TelemetryAttribute,
    pub result_label: TelemetryAttribute,
}

pub fn plan_api_red_metric(
    route: ApiRouteKind,
    status_class: ApiStatusClass,
    duration_ms: u64,
) -> Result<ApiRedMetricPlan, TelemetryAttributeError> {
    Ok(ApiRedMetricPlan {
        request_count_metric_name: "prodex_api_requests_total",
        duration_metric_name: "prodex_api_request_duration_ms",
        increment: 1,
        duration_ms,
        route_label: planned_metric_label("api_route", route.metric_label())?,
        status_label: planned_metric_label(
            "status_class",
            match status_class {
                ApiStatusClass::Informational => "1xx",
                ApiStatusClass::Success => "2xx",
                ApiStatusClass::Redirection => "3xx",
                ApiStatusClass::ClientError => "4xx",
                ApiStatusClass::ServerError => "5xx",
            },
        )?,
    })
}

pub fn plan_api_admission_metric(
    route: ApiRouteKind,
    result: ApiAdmissionResult,
) -> Result<ApiAdmissionMetricPlan, TelemetryAttributeError> {
    Ok(ApiAdmissionMetricPlan {
        metric_name: "prodex_api_admission_decisions_total",
        increment: 1,
        route_label: planned_metric_label("api_admission_route", route.metric_label())?,
        result_label: planned_metric_label(
            "api_admission_result",
            match result {
                ApiAdmissionResult::Accepted => "accepted",
                ApiAdmissionResult::GlobalLimitReached => "global_limit_reached",
                ApiAdmissionResult::RouteLimitReached => "route_limit_reached",
                ApiAdmissionResult::QueueFull => "queue_full",
                ApiAdmissionResult::Draining => "draining",
            },
        )?,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderKind {
    OpenAi,
    Anthropic,
    Gemini,
    Local,
    Other,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProviderResultClass {
    Success,
    RateLimited,
    Overloaded,
    ProviderError,
    TransportError,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderMetricPlan {
    pub request_count_metric_name: &'static str,
    pub duration_metric_name: &'static str,
    pub increment: u64,
    pub duration_ms: u64,
    pub provider_label: TelemetryAttribute,
    pub result_label: TelemetryAttribute,
}

pub fn plan_provider_metric(
    provider: ProviderKind,
    result: ProviderResultClass,
    duration_ms: u64,
) -> Result<ProviderMetricPlan, TelemetryAttributeError> {
    Ok(ProviderMetricPlan {
        request_count_metric_name: "prodex_provider_requests_total",
        duration_metric_name: "prodex_provider_request_duration_ms",
        increment: 1,
        duration_ms,
        provider_label: planned_metric_label(
            "provider",
            match provider {
                ProviderKind::OpenAi => "openai",
                ProviderKind::Anthropic => "anthropic",
                ProviderKind::Gemini => "gemini",
                ProviderKind::Local => "local",
                ProviderKind::Other => "other",
            },
        )?,
        result_label: planned_metric_label(
            "provider_result",
            match result {
                ProviderResultClass::Success => "success",
                ProviderResultClass::RateLimited => "rate_limited",
                ProviderResultClass::Overloaded => "overloaded",
                ProviderResultClass::ProviderError => "provider_error",
                ProviderResultClass::TransportError => "transport_error",
            },
        )?,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretProviderBackend {
    File,
    Keyring,
    ExternalManager,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretProviderOperation {
    Read,
    Write,
    Delete,
    RevisionLookup,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SecretProviderResult {
    Success,
    NotFound,
    Unsupported,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretProviderMetricPlan {
    pub metric_name: &'static str,
    pub increment: u64,
    pub backend_label: TelemetryAttribute,
    pub operation_label: TelemetryAttribute,
    pub result_label: TelemetryAttribute,
}

pub fn plan_secret_provider_metric(
    backend: SecretProviderBackend,
    operation: SecretProviderOperation,
    result: SecretProviderResult,
) -> Result<SecretProviderMetricPlan, TelemetryAttributeError> {
    Ok(SecretProviderMetricPlan {
        metric_name: "prodex_secret_provider_operations_total",
        increment: 1,
        backend_label: planned_metric_label(
            "secret_backend",
            match backend {
                SecretProviderBackend::File => "file",
                SecretProviderBackend::Keyring => "keyring",
                SecretProviderBackend::ExternalManager => "external_manager",
            },
        )?,
        operation_label: planned_metric_label(
            "secret_operation",
            match operation {
                SecretProviderOperation::Read => "read",
                SecretProviderOperation::Write => "write",
                SecretProviderOperation::Delete => "delete",
                SecretProviderOperation::RevisionLookup => "revision_lookup",
            },
        )?,
        result_label: planned_metric_label(
            "secret_result",
            match result {
                SecretProviderResult::Success => "success",
                SecretProviderResult::NotFound => "not_found",
                SecretProviderResult::Unsupported => "unsupported",
                SecretProviderResult::Failed => "failed",
            },
        )?,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InspectionStage {
    Local,
    External,
    Merge,
    RequestEnforcement,
    ResponseEnforcement,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InspectionCoverageClass {
    Full,
    Partial,
    Unsupported,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InspectionFindingCategory {
    None,
    PersonalData,
    Credential,
    Financial,
    Multiple,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InspectionMaskingAction {
    None,
    Masked,
    Denied,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InspectionOutcome {
    Allowed,
    Denied,
    Timeout,
    Error,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InspectionMetricPlan {
    pub event_metric_name: &'static str,
    pub duration_metric_name: &'static str,
    pub increment: u64,
    pub duration_micros: u64,
    pub stage_label: TelemetryAttribute,
    pub coverage_label: TelemetryAttribute,
    pub finding_category_label: TelemetryAttribute,
    pub masking_action_label: TelemetryAttribute,
    pub outcome_label: TelemetryAttribute,
}

pub fn plan_inspection_metric(
    stage: InspectionStage,
    coverage: InspectionCoverageClass,
    finding_category: InspectionFindingCategory,
    masking_action: InspectionMaskingAction,
    outcome: InspectionOutcome,
    duration_micros: u64,
) -> Result<InspectionMetricPlan, TelemetryAttributeError> {
    Ok(InspectionMetricPlan {
        event_metric_name: "prodex_inspection_events_total",
        duration_metric_name: "prodex_inspection_duration_microseconds",
        increment: 1,
        duration_micros: duration_micros.min(120_000_000),
        stage_label: planned_metric_label(
            "inspection_stage",
            match stage {
                InspectionStage::Local => "local",
                InspectionStage::External => "external",
                InspectionStage::Merge => "merge",
                InspectionStage::RequestEnforcement => "request_enforcement",
                InspectionStage::ResponseEnforcement => "response_enforcement",
            },
        )?,
        coverage_label: planned_metric_label(
            "inspection_coverage",
            match coverage {
                InspectionCoverageClass::Full => "full",
                InspectionCoverageClass::Partial => "partial",
                InspectionCoverageClass::Unsupported => "unsupported",
            },
        )?,
        finding_category_label: planned_metric_label(
            "inspection_finding_category",
            match finding_category {
                InspectionFindingCategory::None => "none",
                InspectionFindingCategory::PersonalData => "personal_data",
                InspectionFindingCategory::Credential => "credential",
                InspectionFindingCategory::Financial => "financial",
                InspectionFindingCategory::Multiple => "multiple",
            },
        )?,
        masking_action_label: planned_metric_label(
            "inspection_masking_action",
            match masking_action {
                InspectionMaskingAction::None => "none",
                InspectionMaskingAction::Masked => "masked",
                InspectionMaskingAction::Denied => "denied",
            },
        )?,
        outcome_label: planned_metric_label(
            "inspection_outcome",
            match outcome {
                InspectionOutcome::Allowed => "allowed",
                InspectionOutcome::Denied => "denied",
                InspectionOutcome::Timeout => "timeout",
                InspectionOutcome::Error => "error",
            },
        )?,
    })
}
