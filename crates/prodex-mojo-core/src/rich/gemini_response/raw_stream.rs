use crate::MojoError;
use crate::json_scan::{
    output::JsonOutput,
    raw::{last_member, last_members, object_members, string_body},
};

use super::{GeminiResponseKernelInput, payload};

const FUNCTION_DELTA: &str = "response.function_call_arguments.delta";

fn first_part(root: &str) -> Option<&str> {
    let candidate = payload::first_candidate(last_member(root, "candidates")?)?;
    let content = last_member(candidate, "content")?;
    let part = payload::first_candidate(last_member(content, "parts")?)?;
    part.starts_with('{').then_some(part)
}

fn event_prefix(output: &mut JsonOutput, kind: &str) -> Result<(), MojoError> {
    output.append(br#"{"status":"ok","event":"#)?;
    output.quoted(kind)?;
    output.append(br#","value":{"type":"#)?;
    output.quoted(kind)
}

pub(super) fn write_transform(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), MojoError> {
    let Some(root) = input.response.and_then(payload::root_object) else {
        return output.append(br#"{"status":"invalid"}"#);
    };
    let Some(part) = first_part(root) else {
        return output.append(br#"{"status":"unsupported"}"#);
    };
    let [call, text, thought] = last_members(part, ["functionCall", "text", "thought"]);
    if let Some(call) = call {
        let [call_id, arguments] = last_members(call, ["id", "args"]);
        event_prefix(output, FUNCTION_DELTA)?;
        if let Some(call_id) = call_id.filter(|id| string_body(id).is_some()) {
            output.append(br#","call_id":"#)?;
            output.append(call_id.as_bytes())?;
        }
        output.append(br#","delta":"#)?;
        output.quoted(arguments.unwrap_or("{}"))?;
    } else {
        let Some(text) = text.filter(|text| string_body(text).is_some()) else {
            return output.append(br#"{"status":"unsupported"}"#);
        };
        let kind = if thought == Some("true") {
            "response.reasoning_summary_text.delta"
        } else {
            "response.output_text.delta"
        };
        event_prefix(output, kind)?;
        output.append(br#","delta":"#)?;
        output.append(text.as_bytes())?;
    }
    output.append(b"}}")
}

fn write_signed_object(
    output: &mut JsonOutput,
    root: &str,
    signature: &str,
) -> Result<(), MojoError> {
    output.append(b"{")?;
    let start = output.position();
    for member in object_members(root, 0)? {
        let (key, value) = member?;
        if key != r#""thought_signature""# {
            output.separator(start)?;
            output.append(key.as_bytes())?;
            output.append(b":")?;
            output.append(value.as_bytes())?;
        }
    }
    output.separator(start)?;
    output.append(br#""thought_signature":"#)?;
    output.quoted(signature)?;
    output.append(b"}")
}

pub(super) fn write_signature(
    output: &mut JsonOutput,
    input: GeminiResponseKernelInput<'_>,
) -> Result<(), MojoError> {
    let source = input.response.unwrap_or_default();
    let Some(signature) = input.signature else {
        return output.append(source.as_bytes());
    };
    let Some(root) = payload::root_object(source) else {
        return output.append(source.as_bytes());
    };

    let (mut kind, mut sequence, mut call_id, mut delta) = (None, None, None, None);
    for member in object_members(root, 0)? {
        let (key, value) = member?;
        match key {
            r#""type""# => kind = Some(value),
            r#""sequence_number""# => sequence = Some(value),
            r#""call_id""# => call_id = Some(value),
            r#""delta""# => delta = Some(value),
            _ => return write_signed_object(output, root, signature),
        }
    }
    if let Some(delta) = delta.filter(|delta| string_body(delta).is_some())
        && kind.and_then(string_body) == Some(FUNCTION_DELTA)
        && sequence.is_none_or(|number| {
            number.bytes().all(|byte| byte.is_ascii_digit()) && number.parse::<u64>().is_ok()
        })
    {
        output.append(br#"{"type":"#)?;
        output.quoted(FUNCTION_DELTA)?;
        for (name, value) in [
            (br#","sequence_number":"#.as_slice(), sequence),
            (br#","call_id":"#.as_slice(), call_id),
            (br#","delta":"#.as_slice(), Some(delta)),
        ] {
            if let Some(value) = value {
                output.append(name)?;
                output.append(value.as_bytes())?;
            }
        }
        output.append(br#","thought_signature":"#)?;
        output.quoted(signature)?;
        return output.append(b"}");
    }
    write_signed_object(output, root, signature)
}
