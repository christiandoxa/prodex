use crate::MojoError;
use crate::json_scan::{
    output::JsonOutput,
    raw::{last_member, string_body},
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
    let [call, text, thought] = payload::fields(part, ["functionCall", "text", "thought"]);
    if let Some(call) = call {
        let [call_id, arguments] = payload::fields(call, ["id", "args"]);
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
