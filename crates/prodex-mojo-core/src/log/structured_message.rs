use super::StructuredLogFieldPolicy;
use crate::MojoError;

unsafe extern "C" {
    fn prodex_mojo_structured_log_message_field_policy_v1(
        abi_version: i64,
        key_address: u64,
        key_length: i64,
        value_address: u64,
        value_length: i64,
        output_address: u64,
    ) -> i64;
}

/// Select message fields using sanitized keys, including empty-key suppression.
pub fn structured_log_message_field_policy(
    key: &str,
    value: &str,
) -> Result<StructuredLogFieldPolicy, MojoError> {
    super::structured_log_field_policy_with(
        key,
        value,
        prodex_mojo_structured_log_message_field_policy_v1,
    )
}

#[cfg(test)]
#[path = "structured_message_tests.rs"]
mod tests;
