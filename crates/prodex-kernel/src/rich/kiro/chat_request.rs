use crate::{
    KernelError,
    json_scan::{
        output::JsonOutput,
        raw::{array_entries, last_members, object_members, string_body},
    },
};

use super::{
    KIRO_KERNEL_MAX_BYTES, KiroChatRewrite, KiroChatRewriteIssue,
    chat_items::{request_object, write_chat_items, write_legacy_choice, write_legacy_function},
};

/// Rewrite canonical Chat Completions JSON into a Responses request.
/// Capability validation remains with the caller so its public errors are preserved.
pub fn kiro_rewrite_chat_request_json(input: &str) -> Result<KiroChatRewrite, KernelError> {
    if input.len() > KIRO_KERNEL_MAX_BYTES {
        return Err(KernelError::InvalidInput);
    }
    let root = request_object(input).ok_or(KernelError::InvalidInput)?;
    let [
        native_input,
        messages,
        tools,
        functions,
        tool_choice,
        function_call,
    ] = last_members(
        root,
        [
            "input",
            "messages",
            "tools",
            "functions",
            "tool_choice",
            "function_call",
        ],
    );
    let messages = if native_input.is_some() {
        None
    } else {
        match messages {
            Some(messages) if messages.starts_with('[') => Some(messages),
            messages => {
                return Ok(KiroChatRewrite {
                    body: Vec::new(),
                    issue: if messages.is_some() {
                        KiroChatRewriteIssue::InvalidMessages
                    } else {
                        KiroChatRewriteIssue::MissingMessages
                    },
                });
            }
        }
    };
    let mut output = JsonOutput::new(input.len() * 8 + 4096);
    let write = (|| {
        output.append(b"{")?;
        let start = output.position();
        for member in object_members(root, 0)? {
            let (key, value) = member?;
            let name = string_body(key).unwrap_or_default();
            if matches!(
                name,
                "n" | "user"
                    | "stop"
                    | "temperature"
                    | "top_p"
                    | "presence_penalty"
                    | "frequency_penalty"
                    | "parallel_tool_calls"
            ) || messages.is_some()
                && (name == "messages"
                    || tools.is_none() && name == "functions"
                    || tool_choice.is_none() && name == "function_call")
            {
                continue;
            }
            output.separator(start)?;
            output.append(key.as_bytes())?;
            output.append(b":")?;
            output.append(value.as_bytes())?;
        }
        if let Some(messages) = messages {
            output.separator(start)?;
            output.append(br#""input":["#)?;
            let array_start = output.position();
            for message in array_entries(messages, 0)? {
                write_chat_items(&mut output, array_start, message?)?;
            }
            output.append(b"]")?;
            if tools.is_none()
                && let Some(functions) = functions.filter(|value| value.starts_with('['))
            {
                output.separator(start)?;
                output.append(br#""tools":["#)?;
                let array_start = output.position();
                for function in array_entries(functions, 0)? {
                    let saved = output.position();
                    output.separator(array_start)?;
                    let before = output.position();
                    write_legacy_function(&mut output, function?)?;
                    if output.position() == before {
                        output.truncate(saved);
                    }
                }
                output.append(b"]")?;
            }
            if tool_choice.is_none()
                && let Some(choice) = function_call
            {
                let saved = output.position();
                output.separator(start)?;
                output.append(br#""tool_choice":"#)?;
                let before = output.position();
                write_legacy_choice(&mut output, choice)?;
                if output.position() == before {
                    output.truncate(saved);
                }
            }
        }
        output.append(b"}")
    })();
    Ok(KiroChatRewrite {
        body: output.finish(write)?,
        issue: KiroChatRewriteIssue::None,
    })
}
