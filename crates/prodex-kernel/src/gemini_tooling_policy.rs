use std::borrow::Cow;

use crate::KernelError;

mod patch;

pub use patch::{gemini_apply_patch_block, gemini_edit_patch, gemini_unified_diff_to_apply_patch};

const EXEC_ALIASES: &[&str] = &["exec_command", "run_shell_command", "shell", "bash"];
const PATCH_ALIASES: &[&str] = &["apply_patch", "edit", "replace"];
const WRITE_ALIASES: &[&str] = &["write_file", "write"];
const ALIAS_GROUPS: &[&[&str]] = &[
    EXEC_ALIASES,
    PATCH_ALIASES,
    &["read_file", "read"],
    &["read_many_files", "glob"],
    &["grep", "rip_grep", "rg", "search"],
    WRITE_ALIASES,
];

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GeminiToolNamePolicy {
    pub normalized: String,
    pub suffix: String,
    pub aliases: Vec<&'static str>,
    pub mutating: bool,
    pub canonical_exec: bool,
}

/// Number of string argument slots accepted by the Gemini patch selector.
pub const GEMINI_PATCH_SOURCE_FIELD_COUNT: usize = 17;

/// Borrowed patch text and edit arguments selected in Gemini's alias order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GeminiApplyPatchSources<'a> {
    pub explicit: Option<&'a str>,
    pub path: Option<&'a str>,
    pub old: Option<&'a str>,
    pub new: Option<&'a str>,
    pub content: Option<&'a str>,
}

pub fn gemini_apply_patch_sources<'a>(
    fields: &[Option<&'a str>; GEMINI_PATCH_SOURCE_FIELD_COUNT],
) -> Result<GeminiApplyPatchSources<'a>, KernelError> {
    let [
        direct,
        input,
        patch,
        diff,
        text,
        file_path,
        path,
        filename,
        old_string,
        old,
        search,
        find,
        new_string,
        new,
        replace,
        replacement,
        content,
    ] = *fields;
    Ok(GeminiApplyPatchSources {
        explicit: direct.or(input).or(patch).or(diff).or(text),
        path: file_path
            .or(path)
            .or(filename)
            .map(str::trim)
            .filter(|path| !path.is_empty()),
        old: old_string.or(old).or(search).or(find),
        new: new_string.or(new).or(replace).or(replacement).or(content),
        content,
    })
}

/// Choose the next rejected builtin in the Gemini bridge's priority order.
/// Mask bits represent computerUse, codeExecution, urlContext, and googleSearch.
pub fn gemini_unsupported_tool_retry_choice(
    rejected_mask: u8,
    attempted_mask: u8,
) -> Result<Option<usize>, KernelError> {
    if (rejected_mask | attempted_mask) & !0b1111 != 0 {
        return Err(KernelError::InvalidInput);
    }
    let pending = rejected_mask & !attempted_mask;
    Ok((0..4).find(|&index| pending & (1 << index) != 0))
}

pub(crate) struct GeminiToolName<'a> {
    normalized: Cow<'a, str>,
    suffix_start: usize,
}

impl<'a> GeminiToolName<'a> {
    pub(crate) fn new(name: &'a str, max_bytes: usize) -> Result<Self, KernelError> {
        let trimmed = name.trim();
        let name = trimmed.rsplit_once('.').map_or(trimmed, |(_, name)| name);
        if name.len() > max_bytes {
            return Err(KernelError::InvalidInput);
        }

        let normalized = if name
            .bytes()
            .any(|byte| byte.is_ascii_uppercase() || byte == b'-')
        {
            let mut result = String::new();
            result
                .try_reserve_exact(name.len())
                .map_err(|_| KernelError::Capacity)?;
            result.extend(name.chars().map(|ch| {
                if ch == '-' {
                    '_'
                } else {
                    ch.to_ascii_lowercase()
                }
            }));
            Cow::Owned(result)
        } else {
            Cow::Borrowed(name)
        };
        let suffix_start = normalized.rfind("__").map_or(0, |split| split + 2);
        Ok(Self {
            normalized,
            suffix_start,
        })
    }

    pub(crate) fn aliases(&self) -> &'static [&'static str] {
        ALIAS_GROUPS
            .iter()
            .copied()
            .find(|group| group.contains(&self.normalized.as_ref()))
            .unwrap_or_default()
    }

    pub(crate) fn suffix(&self) -> &str {
        &self.normalized[self.suffix_start..]
    }
}

pub fn gemini_tool_name_policy(name: &str) -> Result<GeminiToolNamePolicy, KernelError> {
    let name = GeminiToolName::new(name, name.len())?;
    let suffix = name.suffix();
    let mutating = [EXEC_ALIASES, PATCH_ALIASES, WRITE_ALIASES]
        .iter()
        .any(|group| group.contains(&name.normalized.as_ref()) || group.contains(&suffix));
    Ok(GeminiToolNamePolicy {
        canonical_exec: name.normalized == "run_shell_command",
        mutating,
        aliases: name.aliases().to_vec(),
        suffix: suffix.to_owned(),
        normalized: name.normalized.into_owned(),
    })
}

pub fn gemini_model_uses_gemini3_toolset(model: &str) -> Result<bool, KernelError> {
    Ok(model.eq_ignore_ascii_case("auto")
        || model.as_bytes().windows(b"gemini-3".len()).any(|part| {
            part.eq_ignore_ascii_case(b"gemini-3") || part.eq_ignore_ascii_case(b"gemini-4")
        }))
}

#[cfg(test)]
#[path = "../tests/src/gemini_tooling_policy/tests.rs"]
mod tests;

/// Inserts the RTK prefix at the first eligible Gemini shell segment.
pub fn gemini_rtk_shell_command(command: &str) -> Result<Option<String>, KernelError> {
    crate::rtk_shell::rewrite(command, crate::rtk_shell::ShellRewrite::Gemini)
}

#[cfg(test)]
#[path = "../tests/src/gemini_tooling_policy/builtin_retry_tests.rs"]
mod builtin_retry_tests;

#[cfg(test)]
#[path = "../tests/src/gemini_tooling_policy/rtk_policy_tests.rs"]
mod rtk_policy_tests;

#[cfg(test)]
#[path = "../tests/src/gemini_tooling_policy/patch_sources_tests.rs"]
mod patch_sources_tests;
