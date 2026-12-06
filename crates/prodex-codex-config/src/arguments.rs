use std::ffi::OsString;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ConfigOverrideRemoval {
    FirstPair,
    /// Match inline keys after lossy decoding of opaque OS arguments.
    AllForms,
    AllUtf8Forms,
}

pub fn remove_codex_config_overrides(
    args: &mut Vec<OsString>,
    key: &str,
    mode: ConfigOverrideRemoval,
) -> bool {
    let mut removed = Vec::new();
    let mut arguments = args.iter().enumerate().peekable();
    // Removal also applies to overrides after the literal argument separator.
    while let Some((index, argument)) = arguments.next() {
        let text = match argument.to_str() {
            Some(text) => std::borrow::Cow::Borrowed(text),
            None if mode == ConfigOverrideRemoval::AllForms => argument.to_string_lossy(),
            None => continue,
        };
        if matches!(text.as_ref(), "-c" | "--config")
            && arguments
                .peek()
                .and_then(|(_, next)| next.to_str())
                .and_then(|assignment| assignment_value(assignment, key))
                .is_some()
        {
            removed.extend([index, index + 1]);
            arguments.next();
            if mode == ConfigOverrideRemoval::FirstPair {
                break;
            }
            continue;
        }
        if mode != ConfigOverrideRemoval::FirstPair
            && inline_assignment(&text)
                .and_then(|assignment| assignment_value(assignment, key))
                .is_some()
        {
            removed.push(index);
        }
    }
    if removed.is_empty() {
        return false;
    }
    let mut removed = removed.into_iter().peekable();
    let mut index = 0;
    args.retain(|_| {
        let keep = removed.next_if_eq(&index).is_none();
        index += 1;
        keep
    });
    true
}

pub(super) fn config_override_raw<'a>(args: &'a [OsString], key: &str) -> Option<&'a str> {
    let mut arguments = args.iter();
    let mut selected = None;
    while let Some(argument) = arguments.next() {
        let Some(argument) = argument.to_str() else {
            continue;
        };
        let assignment = match argument {
            "--" => break,
            "-c" | "--config" => arguments.next().and_then(|value| value.to_str()),
            argument => inline_assignment(argument),
        };
        if let Some(value) = assignment.and_then(|assignment| assignment_value(assignment, key)) {
            selected = Some(value);
        }
    }
    selected
}

pub(super) fn normalize_override(raw: &str) -> Option<&str> {
    let trimmed = raw.trim();
    let value = trimmed
        .strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .or_else(|| {
            trimmed
                .strip_prefix('\'')
                .and_then(|inner| inner.strip_suffix('\''))
        })
        .map_or(trimmed, str::trim);
    (!value.is_empty()).then_some(value)
}

pub fn is_valid_codex_profile_v2_name(name: &str) -> bool {
    !name.is_empty()
        && name
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
}

pub fn codex_cli_profile_v2_name(args: &[OsString]) -> Option<String> {
    let mut arguments = args.iter();
    while let Some(argument) = arguments.next() {
        let Some(argument) = argument.to_str() else {
            continue;
        };
        let name = match argument {
            "--" => break,
            "-p" | "--profile" | "--profile-v2" => {
                arguments.next().and_then(|value| value.to_str())
            }
            argument => argument
                .strip_prefix("--profile=")
                .or_else(|| argument.strip_prefix("--profile-v2="))
                .or_else(|| argument.strip_prefix("-p="))
                .or_else(|| argument.strip_prefix("-p")),
        };
        if let Some(name) = name.filter(|name| is_valid_codex_profile_v2_name(name)) {
            return Some(name.to_owned());
        }
    }
    None
}

fn inline_assignment(argument: &str) -> Option<&str> {
    argument
        .strip_prefix("--config=")
        .or_else(|| argument.strip_prefix("-c"))
}

fn assignment_value<'a>(assignment: &'a str, key: &str) -> Option<&'a str> {
    let (name, value) = assignment.split_once('=')?;
    (name.trim() == key).then_some(value)
}
