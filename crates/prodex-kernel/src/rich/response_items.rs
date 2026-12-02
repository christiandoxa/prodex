use crate::{KernelError, json_scan::output::JsonOutput};

pub(super) fn append_array_items(output: &mut JsonOutput, array: &str) -> Result<(), KernelError> {
    let items = array
        .strip_prefix('[')
        .and_then(|array| array.strip_suffix(']'))
        .ok_or(KernelError::InvalidInput)?;
    output.append(items.as_bytes())
}

pub(super) fn write_message(
    output: &mut JsonOutput,
    text: Option<&str>,
    content: &str,
) -> Result<(), KernelError> {
    output.append(br#"{"type":"message","role":"assistant","content":["#)?;
    let start = output.position();
    if let Some(text) = text {
        output.append(br#"{"type":"output_text","text":"#)?;
        output.quoted(text)?;
        output.append(b"}")?;
    }
    if !content.is_empty() {
        output.separator(start)?;
        append_array_items(output, content)?;
    }
    output.append(b"]}")
}

pub(super) struct FunctionCallItem<'a> {
    pub(super) call_id: &'a str,
    pub(super) name: &'a str,
    pub(super) arguments: Option<&'a str>,
    pub(super) namespace: Option<&'a str>,
    pub(super) signature: Option<&'a str>,
}

impl FunctionCallItem<'_> {
    pub(super) fn write(&self, output: &mut JsonOutput) -> Result<(), KernelError> {
        output.append(br#"{"type":"function_call","call_id":"#)?;
        output.quoted(self.call_id)?;
        output.append(br#","name":"#)?;
        output.quoted(self.name)?;
        for (key, value) in [
            (br#","arguments":"#.as_slice(), self.arguments),
            (br#","namespace":"#.as_slice(), self.namespace),
            (
                br#","gemini_thought_signature":"#.as_slice(),
                self.signature,
            ),
        ] {
            if let Some(value) = value {
                output.append(key)?;
                output.quoted(value)?;
            }
        }
        output.append(b"}")
    }
}

pub(super) fn write_tool_search_call(
    output: &mut JsonOutput,
    call_id: &str,
    arguments: &str,
) -> Result<(), KernelError> {
    output.append(br#"{"type":"tool_search_call","call_id":"#)?;
    output.quoted(call_id)?;
    output.append(br#","execution":"client","arguments":"#)?;
    output.append(arguments.as_bytes())?;
    output.append(b"}")
}

pub(super) fn write_custom_tool_call(
    output: &mut JsonOutput,
    call_id: &str,
    name: &str,
    input: &str,
) -> Result<(), KernelError> {
    output.append(br#"{"type":"custom_tool_call","call_id":"#)?;
    output.quoted(call_id)?;
    output.append(br#","name":"#)?;
    output.quoted(name)?;
    output.append(br#","input":"#)?;
    output.quoted(input)?;
    output.append(b"}")
}
