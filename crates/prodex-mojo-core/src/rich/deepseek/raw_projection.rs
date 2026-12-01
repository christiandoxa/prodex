use crate::{
    MojoError,
    json_scan::{output::JsonOutput, root_value_span},
};

pub(super) fn exact_object(input: Option<&str>) -> Result<&str, MojoError> {
    let input = input.ok_or(MojoError::InvalidInput)?;
    let span = root_value_span(input.as_bytes()).ok_or(MojoError::InvalidInput)?;
    if span.end != input.len() || !input[span.start..].starts_with('{') {
        return Err(MojoError::InvalidInput);
    }
    Ok(&input[span])
}

pub(super) fn append_members<const N: usize>(
    output: &mut JsonOutput,
    start: usize,
    keys: [&str; N],
    values: [Option<&str>; N],
) -> Result<(), MojoError> {
    for (key, value) in keys.into_iter().zip(values) {
        if let Some(value) = value {
            output.separator(start)?;
            output.quoted(key)?;
            output.append(b":")?;
            output.append(value.as_bytes())?;
        }
    }
    Ok(())
}

pub(super) fn write_object<const N: usize>(
    output: &mut JsonOutput,
    keys: [&str; N],
    values: [Option<&str>; N],
) -> Result<(), MojoError> {
    output.append(b"{")?;
    let start = output.position();
    append_members(output, start, keys, values)?;
    output.append(b"}")
}
