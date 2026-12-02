use crate::{
    KernelError,
    json_scan::{
        MAX_DEPTH,
        raw::{array_entries, object_members},
    },
};

mod classification;
use classification::{Matching, object_member, root, string_equals};
pub use classification::{has_agent_input, has_vision_input, response_id};

fn write_stripped(value: &str, depth: usize, output: &mut Vec<u8>) -> Result<bool, KernelError> {
    if depth > MAX_DEPTH {
        return Err(KernelError::InvalidInput);
    }
    let mut changed = false;
    match value.as_bytes().first().copied() {
        Some(b'[') => {
            output.push(b'[');
            for (index, item) in array_entries(value, depth + 1)?.enumerate() {
                if index != 0 {
                    output.push(b',');
                }
                changed |= write_stripped(item?, depth + 1, output)?;
            }
            output.push(b']');
        }
        Some(b'{') => {
            let compaction = string_equals(
                object_member(value, b"type"),
                b"compaction",
                Matching::Exact,
            );
            output.push(b'{');
            let mut separator = false;
            for entry in object_members(value, depth + 1)? {
                let (key, member) = entry?;
                if !compaction && string_equals(Some(key), b"encrypted_content", Matching::Exact) {
                    changed = true;
                    continue;
                }
                if separator {
                    output.push(b',');
                }
                separator = true;
                output.extend_from_slice(key.as_bytes());
                output.push(b':');
                changed |= write_stripped(member, depth + 1, output)?;
            }
            output.push(b'}');
        }
        Some(_) => output.extend_from_slice(value.as_bytes()),
        None => return Err(KernelError::InvalidInput),
    }
    Ok(changed)
}

/// Strip encrypted content outside compaction records while preserving scalar bytes.
pub fn strip_encrypted_content(body: &[u8]) -> Result<Option<Vec<u8>>, KernelError> {
    let request = root(body)?;
    let mut output = Vec::with_capacity(request.len());
    let changed = write_stripped(request, 0, &mut output)?;
    Ok(changed.then_some(output))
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
    fn stripping_uses_decoded_type_duplicates_and_rewrites_nested_compaction_values() {
        let body = br#" { "type":"compaction", "\u0074ype":"message", "encrypted_content":"drop",
            "nested":{"type":"com\u0070action","encrypted_content":"keep",
                "payload":{"\u0065ncrypted_content":"drop"}} } "#;
        let expected = br#"{"type":"compaction","\u0074ype":"message","nested":{"type":"com\u0070action","encrypted_content":"keep","payload":{}}}"#;
        assert_eq!(strip_encrypted_content(body), Ok(Some(expected.to_vec())));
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
