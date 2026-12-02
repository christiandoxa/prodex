//! Gemini schema sanitization for request tools and response formats.

use serde_json::Value;

fn sanitize_with_kernel(
    schema: &Value,
    operation: prodex_kernel::provider_constraints::GeminiRequestContentOperation,
) -> Value {
    let input = serde_json::to_vec(schema).expect("Gemini schema serializes");
    super::super::request_contents::gemini_request_content_kernel_value_or_panic(
        operation,
        Some(&input),
        None,
        None,
        None,
        0,
    )
}

pub(crate) fn sanitize_function_schema(schema: &Value) -> Value {
    sanitize_with_kernel(
        schema,
        prodex_kernel::provider_constraints::GeminiRequestContentOperation::SanitizeFunctionSchema,
    )
}
