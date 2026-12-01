use super::{CommandLineKind, MAX_FIELD_BYTES};
use std::borrow::Cow;

pub(super) struct FileLocation<'a> {
    pub(super) path: &'a str,
    pub(super) line: usize,
    pub(super) column: Option<usize>,
}

pub(super) struct DiffSpan {
    pub(super) start: usize,
    pub(super) count: usize,
}

fn decimal(value: &str) -> Option<usize> {
    if !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let number = value.parse::<u64>().ok()?;
    if number == u64::MAX {
        return None;
    }
    usize::try_from(number).ok()
}

fn bounded_field(value: &str) -> Option<&str> {
    (!value.is_empty() && value.len() <= MAX_FIELD_BYTES).then_some(value)
}

fn file_location_token(token: &str) -> Option<FileLocation<'_>> {
    let token = token
        .trim_matches(['"', '\'', '`', '(', ')', '[', ']', '{', '}', ',', ';'])
        .trim_end_matches(':');
    let (prefix, last) = token.rsplit_once(':')?;
    let last = decimal(last)?;
    let with_column = prefix
        .rsplit_once(':')
        .and_then(|(path, line)| decimal(line).map(|line| (path, line, Some(last))));
    let (path, line, column) = with_column.unwrap_or((prefix, last, None));
    let path = path
        .trim_start_matches("file://")
        .trim_start_matches("a/")
        .trim_start_matches("b/");
    let path = bounded_field(path)?;
    if !path.contains(['/', '\\'])
        && !path.rsplit_once('.').is_some_and(|(_, extension)| {
            matches!(
                extension,
                "rs" | "toml"
                    | "json"
                    | "md"
                    | "ts"
                    | "tsx"
                    | "js"
                    | "jsx"
                    | "py"
                    | "go"
                    | "java"
                    | "kt"
                    | "swift"
                    | "c"
                    | "cc"
                    | "cpp"
                    | "h"
                    | "hpp"
                    | "css"
                    | "scss"
                    | "html"
                    | "yml"
                    | "yaml"
                    | "sh"
                    | "bash"
                    | "zsh"
                    | "sql"
                    | "lock"
            )
        })
    {
        return None;
    }
    Some(FileLocation { path, line, column })
}

pub(super) fn file_location(line: &str) -> Option<FileLocation<'_>> {
    line.split_whitespace().find_map(file_location_token)
}

pub(super) fn diff_path(line: &str) -> Option<&str> {
    let token = line
        .strip_prefix("+++ ")
        .or_else(|| line.strip_prefix("--- "))?
        .split_whitespace()
        .next()?;
    if token == "/dev/null" {
        return None;
    }
    let token = token.strip_prefix("a/").unwrap_or(token);
    let token = token.strip_prefix("b/").unwrap_or(token);
    bounded_field(token.trim_matches('"'))
}

fn diff_span(token: &str, prefix: char) -> Option<DiffSpan> {
    let token = token.strip_prefix(prefix)?;
    let (start, count) = match token.split_once(',') {
        Some((start, count)) => (decimal(start)?, decimal(count)?),
        None => (decimal(token)?, 1),
    };
    Some(DiffSpan { start, count })
}

pub(super) fn diff_hunk(line: &str) -> Option<(DiffSpan, DiffSpan)> {
    let mut parts = line.split_whitespace();
    if parts.next()? != "@@" {
        return None;
    }
    Some((
        diff_span(parts.next()?, '-')?,
        diff_span(parts.next()?, '+')?,
    ))
}

pub(super) fn diff_hunk_end(lines: &[&str], start: usize) -> usize {
    let limit = (start + 25).min(lines.len());
    for (index, line) in lines.iter().enumerate().take(limit).skip(start + 1) {
        if line.starts_with("@@ ")
            || line.starts_with("diff --git ")
            || !(line.starts_with([' ', '+', '-']) || line.starts_with("\\ No newline"))
        {
            return index;
        }
    }
    limit
}

pub(super) fn test_failure(line: &str) -> bool {
    line.contains("test result: FAILED")
        || line.starts_with("failures:")
        || line.starts_with("FAIL ")
        || line.starts_with("FAILED ")
        || line.contains(" panicked at ")
        || (line.starts_with("---- ") && line.ends_with(" stdout ----"))
}

pub(super) fn test_symbol(line: &str) -> Option<&str> {
    if let Some(symbol) = line
        .strip_prefix("---- ")
        .and_then(|rest| rest.strip_suffix(" stdout ----"))
        .and_then(bounded_field)
    {
        return Some(symbol);
    }
    line.strip_prefix("thread '")
        .and_then(|rest| rest.split_once("' panicked at "))
        .and_then(|(symbol, _)| bounded_field(symbol))
}

pub(super) fn error_code(line: &str) -> Option<Cow<'_, str>> {
    if let Some(code) = line
        .split_once("error[")
        .and_then(|(_, rest)| rest.split_once(']'))
        .and_then(|(code, _)| bounded_field(code))
    {
        return Some(Cow::Borrowed(code));
    }
    if ["error:", "Error:", "ERROR"]
        .into_iter()
        .any(|marker| line.contains(marker))
    {
        return Some(Cow::Borrowed("error"));
    }
    for (marker, prefix) in [
        ("exit code ", "exit_code_"),
        ("status code ", "status_code_"),
    ] {
        if let Some(code) = line
            .split_once(marker)
            .and_then(|(_, rest)| rest.split_whitespace().next())
            .and_then(bounded_field)
        {
            return (prefix.len() + code.len() <= MAX_FIELD_BYTES)
                .then(|| Cow::Owned(format!("{prefix}{code}")));
        }
    }
    None
}

pub(super) fn command_line_kind(line: &str) -> Option<CommandLineKind> {
    if line == "Traceback (most recent call last):" {
        Some(CommandLineKind::Python)
    } else if line.starts_with("diff --git ") || line.starts_with("@@ ") {
        Some(CommandLineKind::Diff)
    } else if line.contains("test result:")
        || (line.starts_with("running ") && line.ends_with(" tests"))
    {
        Some(CommandLineKind::CargoTest)
    } else if line.contains("error: could not compile") {
        Some(CommandLineKind::CargoBuild)
    } else if line.starts_with("npm ERR!") || line.starts_with("FAIL ") {
        Some(CommandLineKind::NpmTest)
    } else {
        None
    }
}
