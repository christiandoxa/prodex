use super::text::folded_matches;
use crate::KernelError;

const QUOTES: [char; 2] = ['"', '\''];

fn after_marker<'a>(text: &'a str, marker: &str) -> Option<&'a str> {
    let index = folded_matches(text, marker).next()?;
    text.get(index + marker.len()..)
}

pub fn gemini_required_exact_output_command(text: &str) -> Result<Option<&str>, KernelError> {
    for marker in [
        "run exactly:",
        "verification command from the workspace:",
        "verification command:",
    ] {
        if let Some(command) = after_marker(text, marker)
            .and_then(|rest| rest.lines().map(str::trim).find(|line| !line.is_empty()))
        {
            return Ok(Some(command));
        }
    }
    Ok(after_marker(text, "then run ").and_then(|rest| {
        rest.split(['.', '\n'])
            .map(str::trim)
            .find(|line| !line.is_empty())
    }))
}

pub fn gemini_extract_command_output(text: &str) -> Result<Option<&str>, KernelError> {
    let mut output = text
        .rsplit_once("Output:\n")
        .map_or(text, |(_, output)| output)
        .trim();
    for delimiter in ["\n\ndiff --git ", "\ndiff --git "] {
        if let Some((before, _)) = output.split_once(delimiter) {
            output = before.trim_end();
            break;
        }
    }
    if output.starts_with("Success. Updated the following files:")
        || output.starts_with("Success. No files changed.")
    {
        return Ok(None);
    }
    Ok((!output.is_empty()).then_some(output))
}

pub fn gemini_exact_output_marker_match(required: &str, text: &str) -> Result<bool, KernelError> {
    Ok(required
        .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'))
        .filter(|token| token.len() >= 16 && token.starts_with("PRODEX_"))
        .any(|marker| text.contains(marker)))
}

fn normalize_command(command: &str) -> String {
    let mut normalized = String::with_capacity(command.len());
    for word in command.split_whitespace() {
        if !normalized.is_empty() {
            normalized.push(' ');
        }
        normalized.push_str(word);
    }
    normalized
}

pub fn gemini_normalized_command_is_empty(command: &str) -> Result<bool, KernelError> {
    Ok(command.trim().trim_matches(QUOTES).is_empty())
}

pub fn gemini_command_matches_required(required: &str, command: &str) -> Result<bool, KernelError> {
    let required = normalize_command(required);
    let command = normalize_command(command);
    let required = required.trim_matches(QUOTES);
    let command = command.trim_matches(QUOTES);
    Ok(command.contains(required)
        || required.contains(command)
        || gemini_exact_output_marker_match(required, command)?)
}
