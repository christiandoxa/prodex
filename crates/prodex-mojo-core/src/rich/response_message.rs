use crate::{MojoError, json_scan::output::JsonOutput};

pub(super) fn append_array_items(output: &mut JsonOutput, array: &str) -> Result<(), MojoError> {
    let items = array
        .strip_prefix('[')
        .and_then(|array| array.strip_suffix(']'))
        .ok_or(MojoError::InvalidInput)?;
    output.append(items.as_bytes())
}

pub(super) fn write_message(
    output: &mut JsonOutput,
    text: Option<&str>,
    content: &str,
) -> Result<(), MojoError> {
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
