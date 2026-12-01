use prodex_observability::TelemetryAttribute;
use prodex_observability::{
    ApiAdmissionResult, ApiRouteKind, ApiStatusClass, InspectionMetricPlan, ProviderKind,
    ProviderResultClass, SecretProviderBackend, SecretProviderOperation, SecretProviderResult,
    histogram_bucket_bounds, plan_api_admission_metric, plan_api_red_metric, plan_provider_metric,
    plan_secret_provider_metric,
};
use std::collections::BTreeMap;
use std::sync::{LazyLock, Mutex};

#[derive(Clone, Debug, Eq, Ord, PartialEq, PartialOrd)]
struct RuntimeOperationalMetricKey {
    name: &'static str,
    labels: Vec<(String, String)>,
}

#[derive(Default)]
struct RuntimeOperationalMetricRegistry {
    counters: Mutex<BTreeMap<RuntimeOperationalMetricKey, u64>>,
    histograms: Mutex<BTreeMap<RuntimeOperationalMetricKey, RuntimeOperationalHistogram>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct RuntimeOperationalHistogram {
    bucket_bounds: Vec<u64>,
    bucket_counts: Vec<u64>,
    count: u64,
    sum: u64,
}

static RUNTIME_OPERATIONAL_METRICS: LazyLock<RuntimeOperationalMetricRegistry> =
    LazyLock::new(RuntimeOperationalMetricRegistry::default);

impl RuntimeOperationalMetricRegistry {
    fn record(&self, name: &'static str, increment: u64, labels: &[&TelemetryAttribute]) {
        let Some(key) = runtime_operational_metric_key(name, labels) else {
            return;
        };
        let mut counters = self
            .counters
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let counter = counters.entry(key).or_default();
        *counter = counter.saturating_add(increment);
    }

    fn observe_histogram(
        &self,
        name: &'static str,
        observation: u64,
        labels: &[&TelemetryAttribute],
    ) {
        let Some(key) = runtime_operational_metric_key(name, labels) else {
            return;
        };
        let mut histograms = self
            .histograms
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let histogram = histograms.entry(key).or_insert_with(|| {
            let bucket_bounds = histogram_bucket_bounds(name)
                .expect("operational histogram metric name exceeds the supported limit");
            RuntimeOperationalHistogram {
                bucket_counts: vec![0; bucket_bounds.len()],
                bucket_bounds,
                ..Default::default()
            }
        });
        prodex_mojo_core::operational_metrics::observe_histogram(
            observation,
            &histogram.bucket_bounds,
            &mut histogram.bucket_counts,
            &mut histogram.count,
            &mut histogram.sum,
        )
        .expect("operational histogram bounds and counts must have matching bounded lengths");
    }
}

fn runtime_operational_metric_key(
    name: &'static str,
    labels: &[&TelemetryAttribute],
) -> Option<RuntimeOperationalMetricKey> {
    let mut metric_labels = Vec::with_capacity(labels.len());
    for label in labels {
        let (key, value) = label.as_metric_label().ok()?;
        metric_labels.push((key, value));
    }
    let order =
        prodex_mojo_core::operational_metrics::operational_metric_label_order(&metric_labels)
            .ok()?;
    Some(RuntimeOperationalMetricKey {
        name,
        labels: order
            .into_iter()
            .map(|index| {
                let (key, value) = metric_labels[index];
                (key.to_string(), value.to_string())
            })
            .collect(),
    })
}

pub(crate) fn record_runtime_api_red_metric(
    route: ApiRouteKind,
    status_class: ApiStatusClass,
    duration_ms: u64,
) {
    let Ok(plan) = plan_api_red_metric(route, status_class, duration_ms) else {
        return;
    };
    let labels = [&plan.route_label, &plan.status_label];
    RUNTIME_OPERATIONAL_METRICS.record(plan.request_count_metric_name, plan.increment, &labels);
    RUNTIME_OPERATIONAL_METRICS.observe_histogram(
        plan.duration_metric_name,
        plan.duration_ms,
        &labels,
    );
}

pub(crate) fn record_runtime_api_admission_metric(route: ApiRouteKind, result: ApiAdmissionResult) {
    let Ok(plan) = plan_api_admission_metric(route, result) else {
        return;
    };
    RUNTIME_OPERATIONAL_METRICS.record(
        plan.metric_name,
        plan.increment,
        &[&plan.route_label, &plan.result_label],
    );
}

pub(crate) fn record_runtime_secret_provider_metric(
    backend: SecretProviderBackend,
    operation: SecretProviderOperation,
    result: SecretProviderResult,
) {
    let Ok(plan) = plan_secret_provider_metric(backend, operation, result) else {
        return;
    };
    RUNTIME_OPERATIONAL_METRICS.record(
        plan.metric_name,
        plan.increment,
        &[
            &plan.backend_label,
            &plan.operation_label,
            &plan.result_label,
        ],
    );
}

pub(crate) fn record_runtime_inspection_metric(plan: &InspectionMetricPlan) {
    let labels = [
        &plan.stage_label,
        &plan.coverage_label,
        &plan.finding_category_label,
        &plan.masking_action_label,
        &plan.outcome_label,
    ];
    RUNTIME_OPERATIONAL_METRICS.record(plan.event_metric_name, plan.increment, &labels);
    RUNTIME_OPERATIONAL_METRICS.observe_histogram(
        plan.duration_metric_name,
        plan.duration_micros,
        &labels,
    );
}

pub(crate) fn record_runtime_provider_metric(
    provider: ProviderKind,
    result: ProviderResultClass,
    duration_ms: u64,
) {
    let Ok(plan) = plan_provider_metric(provider, result, duration_ms) else {
        return;
    };
    let labels = [&plan.provider_label, &plan.result_label];
    RUNTIME_OPERATIONAL_METRICS.record(plan.request_count_metric_name, plan.increment, &labels);
    RUNTIME_OPERATIONAL_METRICS.observe_histogram(
        plan.duration_metric_name,
        plan.duration_ms,
        &labels,
    );
}

#[cfg(test)]
mod tests {
    use super::{RuntimeOperationalMetricKey, RuntimeOperationalMetricRegistry};

    #[test]
    fn runtime_histogram_bucket_plan_is_observable_at_the_registry_boundary() {
        let registry = RuntimeOperationalMetricRegistry::default();
        registry.observe_histogram("prodex_inspection_duration_microseconds", 501, &[]);
        registry.observe_histogram("prodex_api_request_duration_ms", 501, &[]);

        let histograms = registry
            .histograms
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let micros = histograms
            .get(&RuntimeOperationalMetricKey {
                name: "prodex_inspection_duration_microseconds",
                labels: Vec::new(),
            })
            .unwrap();
        assert_eq!(
            micros.bucket_bounds,
            [
                100,
                250,
                500,
                1_000,
                2_500,
                5_000,
                10_000,
                25_000,
                50_000,
                100_000,
                250_000,
                500_000,
                1_000_000,
                5_000_000,
                30_000_000,
                120_000_000
            ]
        );
        assert_eq!(
            micros.bucket_counts,
            [0, 0, 0, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1, 1]
        );
        assert_eq!(micros.count, 1);
        assert_eq!(micros.sum, 501);

        let millis = histograms
            .get(&RuntimeOperationalMetricKey {
                name: "prodex_api_request_duration_ms",
                labels: Vec::new(),
            })
            .unwrap();
        assert_eq!(
            millis.bucket_bounds,
            [
                1, 2, 5, 10, 25, 50, 100, 250, 500, 1_000, 2_500, 5_000, 10_000, 30_000, 120_000
            ]
        );
        assert_eq!(
            millis.bucket_counts,
            [0, 0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 1, 1]
        );
        assert_eq!(millis.count, 1);
        assert_eq!(millis.sum, 501);
    }
}

#[cfg(test)]
#[path = "runtime_operational_metrics/label_tests.rs"]
mod label_tests;
