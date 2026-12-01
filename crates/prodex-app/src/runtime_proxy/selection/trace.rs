use runtime_proxy_crate::{RuntimeRouteDecisionTerminalOutcome, RuntimeRouteDecisionTraceBuilder};

use super::{
    RuntimeRotationProxyShared, RuntimeRouteKind, runtime_proxy_log, runtime_proxy_log_field,
    runtime_proxy_structured_log_message,
};

pub(super) fn runtime_selection_trace_log(
    shared: &RuntimeRotationProxyShared,
    request_id: Option<u64>,
    trace: &runtime_proxy_crate::RuntimeRouteDecisionTrace,
) {
    let mut fields = Vec::with_capacity(5);
    if let Some(request_id) = request_id {
        fields.push(runtime_proxy_log_field("request", request_id.to_string()));
    }
    fields.extend([
        runtime_proxy_log_field("schema_version", trace.schema_version.to_string()),
        runtime_proxy_log_field("route", trace.route.as_str()),
        runtime_proxy_log_field("outcome", trace.terminal_outcome.as_str()),
        runtime_proxy_log_field(
            "trace",
            serde_json::to_string(trace).unwrap_or_else(|_| "{}".to_string()),
        ),
    ]);
    runtime_proxy_log(
        shared,
        runtime_proxy_structured_log_message("route_decision", fields),
    );
}

pub(crate) fn runtime_selection_trace_log_direct(
    shared: &RuntimeRotationProxyShared,
    request_id: u64,
    route_kind: RuntimeRouteKind,
    requested_model: Option<&str>,
    candidate_key: &str,
) {
    let mut trace = RuntimeRouteDecisionTraceBuilder::new(route_kind.into(), requested_model);
    trace.set_resolved_model(requested_model);
    trace.mark_selected(candidate_key);
    let trace = trace.finish(RuntimeRouteDecisionTerminalOutcome::Selected, None);
    runtime_selection_trace_log(shared, Some(request_id), &trace);
}
