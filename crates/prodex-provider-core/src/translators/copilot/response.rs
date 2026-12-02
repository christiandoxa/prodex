//! Copilot response-shape helpers used by runtime affinity tracking.

use serde_json::Value;

pub fn copilot_provider_core_response_id_from_value(value: &Value) -> Option<String> {
    let body = serde_json::to_vec(value).expect("Serde JSON value serializes");
    prodex_kernel::copilot_request_policy::response_id(&body)
        .expect("kernel Copilot response ID policy returned invalid output")
}
