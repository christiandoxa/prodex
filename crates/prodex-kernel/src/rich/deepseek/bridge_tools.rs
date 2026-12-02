use crate::{
    KernelError,
    json_scan::{
        output::JsonOutput,
        raw::{array_entries, last_member, last_members, string_body},
    },
};

use super::content::write_content_text;

const EMPTY_STRING: &str = r#""""#;

const DEFAULT_CALL_ID: &str = r#""call_1""#;

pub(super) fn projected_call_id(item: &str) -> Option<&str> {
    let raw = last_members(item, ["call_id", "tool_call_id", "id"])
        .into_iter()
        .flatten()
        .next()?;
    Some(if string_body(raw).is_some() {
        raw
    } else {
        DEFAULT_CALL_ID
    })
}

fn call_id(item: &str) -> &str {
    projected_call_id(item).unwrap_or(DEFAULT_CALL_ID)
}

fn nonempty_string(raw: &str) -> bool {
    string_body(raw).is_some_and(|text| !text.is_empty())
}

fn thought_signature(item: &str) -> Option<&str> {
    let [gemini, snake, camel, provider, extra] = last_members(
        item,
        [
            "gemini_thought_signature",
            "thought_signature",
            "thoughtSignature",
            "provider_specific_fields",
            "extra_content",
        ],
    );
    [gemini, snake, camel]
        .into_iter()
        .flatten()
        .find(|signature| nonempty_string(signature))
        .or_else(|| {
            provider
                .and_then(|provider| last_member(provider, "thought_signature"))
                .filter(|signature| nonempty_string(signature))
        })
        .or_else(|| {
            extra
                .and_then(|extra| last_member(extra, "google"))
                .and_then(|google| last_member(google, "thought_signature"))
                .filter(|signature| nonempty_string(signature))
        })
}

fn write_call(
    output: &mut JsonOutput,
    item: &str,
    name: &str,
    signature: Option<&str>,
    arguments: impl FnOnce(&mut JsonOutput) -> Result<(), KernelError>,
) -> Result<(), KernelError> {
    output.append(br#"{"role":"assistant","content":"","tool_calls":[{"id":"#)?;
    output.append(call_id(item).as_bytes())?;
    output.append(b",")?;
    write_function(output, name, arguments)?;
    if let Some(signature) = signature {
        output.append(br#","gemini_thought_signature":"#)?;
        output.append(signature.as_bytes())?;
    }
    output.append(b"}]}")
}

fn write_function(
    output: &mut JsonOutput,
    name: &str,
    arguments: impl FnOnce(&mut JsonOutput) -> Result<(), KernelError>,
) -> Result<(), KernelError> {
    output.append(br#""type":"function","function":{"name":"#)?;
    output.append(name.as_bytes())?;
    output.append(br#","arguments":"#)?;
    arguments(output)?;
    output.append(b"}")
}

fn write_argument_string(output: &mut JsonOutput, raw: Option<&str>) -> Result<(), KernelError> {
    let raw = raw.unwrap_or(r#""{}""#);
    if string_body(raw).is_some() {
        output.append(raw.as_bytes())
    } else {
        output.quoted(raw)
    }
}

pub(super) fn write_function_call(output: &mut JsonOutput, item: &str) -> Result<(), KernelError> {
    let [name, tool_name, function, arguments, input] = last_members(
        item,
        ["name", "tool_name", "function", "arguments", "input"],
    );
    let name = name
        .or(tool_name)
        .or_else(|| function.and_then(|function| last_member(function, "name")));
    let Some(name) = name.filter(|name| nonempty_string(name)) else {
        return output.append(br#"{"role":"assistant","content":""}"#);
    };
    let arguments = arguments
        .or(input)
        .or_else(|| function.and_then(|function| last_member(function, "arguments")));
    write_call(output, item, name, thought_signature(item), |output| {
        write_argument_string(output, arguments)
    })
}

fn escape_quotes_and_backslashes(
    output: &mut JsonOutput,
    raw: &str,
    quote: &[u8],
    backslash: &[u8],
) -> Result<(), KernelError> {
    let raw = raw.as_bytes();
    let mut start = 0;
    for (index, byte) in raw.iter().copied().enumerate() {
        let escape = match byte {
            b'"' => quote,
            b'\\' => backslash,
            _ => continue,
        };
        output.append(&raw[start..index])?;
        output.append(escape)?;
        start = index + 1;
    }
    output.append(&raw[start..])
}

// Preserve the original token bytes other than quotes and backslashes.
pub(super) fn append_escaped_token(output: &mut JsonOutput, raw: &str) -> Result<(), KernelError> {
    escape_quotes_and_backslashes(output, raw, br#"\""#, br#"\\"#)
}

pub(super) fn write_custom_call(output: &mut JsonOutput, item: &str) -> Result<(), KernelError> {
    let [name, alias, input] = last_members(item, ["name", "tool_name", "input"]);
    let Some(name) = name.or(alias).filter(|name| nonempty_string(name)) else {
        return output.append(br#"{"role":"assistant","content":""}"#);
    };
    write_call(output, item, name, thought_signature(item), |output| {
        output.append(br#""{\"input\":\""#)?;
        if let Some(input) = input {
            if let Some(text) = string_body(input) {
                append_escaped_token(output, text)?;
            } else {
                escape_quotes_and_backslashes(output, input, br#"\\\""#, br#"\\\\"#)?;
            }
        }
        output.append(br#"\"}""#)
    })
}

fn write_shell_command(output: &mut JsonOutput, command: Option<&str>) -> Result<(), KernelError> {
    let Some(command) = command else {
        return Ok(());
    };
    if let Some(text) = string_body(command) {
        return append_escaped_token(output, text);
    }
    if command.starts_with('[') {
        let mut first = true;
        for part in array_entries(command, 0)? {
            if let Some(text) = string_body(part?) {
                if !first {
                    output.append(b" ")?;
                }
                first = false;
                append_escaped_token(output, text)?;
            }
        }
    }
    Ok(())
}

pub(super) fn write_shell_call(output: &mut JsonOutput, item: &str) -> Result<(), KernelError> {
    let fields = ["command", "cwd", "timeout", "env"];
    let direct = last_members(item, fields);
    let action = last_member(item, "action")
        .map(|action| last_members(action, fields))
        .unwrap_or_default();
    let [command, cwd, timeout, env] = std::array::from_fn(|index| direct[index].or(action[index]));
    write_call(output, item, r#""shell_command""#, None, |output| {
        output.append(br#""{\"command\":\""#)?;
        write_shell_command(output, command)?;
        output.append(br#"\""#)?;
        for (key, value) in [("cwd", cwd), ("timeout", timeout), ("env", env)] {
            if let Some(value) = value {
                output.append(br#",\""#)?;
                output.append(key.as_bytes())?;
                output.append(br#"\":"#)?;
                append_escaped_token(output, value)?;
            }
        }
        output.append(br#"}""#)
    })
}

pub(super) fn write_message_tool_calls(
    output: &mut JsonOutput,
    calls: &str,
) -> Result<(), KernelError> {
    output.append(br#","tool_calls":["#)?;
    let start = output.position();
    for call in array_entries(calls, 0)? {
        let [id, function] = last_members(call?, ["id", "function"]);
        let Some(function) = function else {
            continue;
        };
        let [name, arguments] = last_members(function, ["name", "arguments"]);
        let Some(name) = name.filter(|name| nonempty_string(name)) else {
            continue;
        };
        output.separator(start)?;
        output.append(b"{")?;
        if let Some(id) = id {
            output.append(br#""id":"#)?;
            output.append(id.as_bytes())?;
            output.append(b",")?;
        }
        write_function(output, name, |output| {
            write_argument_string(output, arguments)
        })?;
        output.append(b"}")?;
    }
    output.append(b"]")
}

pub(super) fn result_value(item: &str) -> Option<&str> {
    last_members(item, ["output", "content", "result", "error"])
        .into_iter()
        .flatten()
        .next()
}

pub(super) enum ToolOutput {
    Text,
    Raw,
}

pub(super) fn write_tool_output(
    output: &mut JsonOutput,
    item: &str,
    result: Option<&str>,
    mode: ToolOutput,
) -> Result<(), KernelError> {
    output.append(br#"{"role":"tool","tool_call_id":"#)?;
    output.append(call_id(item).as_bytes())?;
    output.append(br#","content":"#)?;
    let result = result.unwrap_or(EMPTY_STRING);
    match mode {
        ToolOutput::Text => write_content_text(output, result)?,
        ToolOutput::Raw => output.append(result.as_bytes())?,
    }
    output.append(b"}")
}
