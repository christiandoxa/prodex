use crate::MojoError;

mod classification;
pub use classification::{has_agent_input, has_vision_input, response_id};

const ABI_VERSION: i64 = 1;
const OP_STRIP_ENCRYPTED: i64 = 1;

unsafe extern "C" {
    fn prodex_copilot_request_policy_v1(
        abi_version: i64,
        operation: i64,
        input_address: u64,
        input_length: i64,
        output_address: u64,
        output_capacity: i64,
        written_address: u64,
        result_address: u64,
    ) -> i64;
}

fn signed(value: usize) -> Result<i64, MojoError> {
    i64::try_from(value).map_err(|_| MojoError::InvalidInput)
}

pub fn strip_encrypted_content(body: &[u8]) -> Result<Option<Vec<u8>>, MojoError> {
    let mut output = vec![0_u8; body.len().max(1)];
    let mut written = 0_i64;
    let mut result = 0_i64;
    let status = unsafe {
        prodex_copilot_request_policy_v1(
            ABI_VERSION,
            OP_STRIP_ENCRYPTED,
            body.as_ptr() as usize as u64,
            signed(body.len())?,
            output.as_mut_ptr() as usize as u64,
            signed(output.len())?,
            (&mut written as *mut i64) as usize as u64,
            (&mut result as *mut i64) as usize as u64,
        )
    };
    match status {
        0 => {}
        1 => return Err(MojoError::InvalidInput),
        3 => return Err(MojoError::Capacity),
        4 => return Err(MojoError::AbiMismatch),
        _ => return Err(MojoError::InvalidOutput),
    }
    if !matches!(result, 0 | 1) {
        return Err(MojoError::InvalidOutput);
    }
    let written = usize::try_from(written).map_err(|_| MojoError::InvalidOutput)?;
    if written > output.len() {
        return Err(MojoError::InvalidOutput);
    }
    output.truncate(written);
    Ok((result == 1).then_some(output))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn policy_preserves_compaction_and_strips_other_encrypted_content() {
        let body = br#"{"input":[{"type":"compaction","encrypted_content":"keep"}],"other":{"encrypted_content":"drop"}}"#;
        let stripped = strip_encrypted_content(body).unwrap().unwrap();
        assert_eq!(
            stripped,
            br#"{"input":[{"type":"compaction","encrypted_content":"keep"}],"other":{}}"#
        );
    }

    #[test]
    fn policy_preserves_agent_and_vision_shape_semantics() {
        assert!(has_agent_input(br#"{"messages":[{"role":"ASSISTANT"}]}"#).unwrap());
        assert!(!has_agent_input(br#"{"messages":[{"role":" ASSISTANT "}]}"#).unwrap());
        assert!(has_agent_input(br#"{"input":[{"role":" \u2003ASSISTANT\u2003"}]}"#).unwrap());
        assert!(
            has_vision_input(br#"{"input":[{"type":"input_image","file_id":" file-1 "}]}"#)
                .unwrap()
        );
        assert!(!has_vision_input(
            br#"{"messages":[{"role":"assistant","content":[{"type":"image_url","image_url":{"url":"https://example.test/x.png"}}]}]}"#
        )
        .unwrap());
    }
}
