use super::{GeminiToolIntent, GeminiWaitOrPollReason};
use crate::KernelError;

pub(super) fn folded_matches<'a>(
    text: &'a str,
    literal: &'a str,
) -> impl Iterator<Item = usize> + 'a {
    text.as_bytes()
        .windows(literal.len())
        .enumerate()
        .filter_map(|(index, window)| {
            window
                .eq_ignore_ascii_case(literal.as_bytes())
                .then_some(index)
        })
}

fn contains_any(text: &str, phrases: &[&str]) -> bool {
    phrases
        .iter()
        .any(|phrase| folded_matches(text, phrase).next().is_some())
}

fn contains_tool_token(text: &str, literal: &str) -> bool {
    let bytes = text.as_bytes();
    let is_boundary = |byte: &u8| !(byte.is_ascii_alphanumeric() || *byte == b'_');
    folded_matches(text, literal).any(|index| {
        (index == 0 || is_boundary(&bytes[index - 1]))
            && bytes.get(index + literal.len()).is_none_or(is_boundary)
    })
}

pub fn gemini_wait_or_poll_reason(
    text: &str,
) -> Result<Option<GeminiWaitOrPollReason>, KernelError> {
    use GeminiWaitOrPollReason as Reason;

    let text = text.trim();
    if text.len() < 8 {
        return Ok(None);
    }
    Ok([
        ("i will poll", Reason::IWillPoll),
        ("i'll poll", Reason::IllPoll),
        ("i need to wait", Reason::INeedToWait),
        ("let's wait", Reason::LetsWait),
        ("still running", Reason::StillRunning),
        ("is still running", Reason::IsStillRunning),
        ("i will wait", Reason::IWillWait),
        ("i'll wait", Reason::IllWait),
    ]
    .into_iter()
    .find_map(|(phrase, reason)| folded_matches(text, phrase).next().map(|_| reason)))
}

pub fn gemini_tool_intent(text: &str) -> Result<Option<GeminiToolIntent>, KernelError> {
    use GeminiToolIntent as Intent;

    let text = text.trim();
    if text.len() < 16
        || !contains_any(
            text,
            &[
                "i'll use",
                "i will use",
                "i'll call",
                "i will call",
                "i'll run",
                "i will run",
                "i'll search",
                "i will search",
                "i'll inspect",
                "i will inspect",
                "i'll read",
                "i will read",
                "i'm going to use",
                "i am going to use",
                "now, i'll use",
                "next, i'll use",
            ],
        )
    {
        return Ok(None);
    }
    Ok([
        ("exec_command", Intent::ExecCommand),
        ("write_stdin", Intent::WriteStdin),
        ("apply_patch", Intent::ApplyPatch),
        ("sqz_grep", Intent::SqzGrep),
        ("sqz_read_file", Intent::SqzReadFile),
        ("sqz_list_dir", Intent::SqzListDir),
        ("read_mcp_resource", Intent::ReadMcpResource),
        ("list_mcp_resources", Intent::ListMcpResources),
        ("tool_search", Intent::ToolSearch),
        ("rg", Intent::Rg),
        ("grep", Intent::Grep),
    ]
    .into_iter()
    .find_map(|(tool, intent)| contains_tool_token(text, tool).then_some(intent)))
}

pub fn gemini_success_claim(text: &str) -> Result<bool, KernelError> {
    Ok(contains_any(
        text,
        &[
            "blocker/unresolved: none",
            "blockers/unresolved: none",
            "unresolved: none",
            "everything is complete",
            "semua optional tools berhasil",
            "berhasil diupdate",
            "successfully updated all",
            "all optional tools",
            "up-to-date",
            "latest version",
            "latest versions",
        ],
    ))
}

pub fn gemini_tool_text_has_failure(text: &str) -> Result<bool, KernelError> {
    Ok(contains_any(
        text,
        &[
            "process exited with code 1",
            "process exited with code 2",
            "process exited with code 127",
            "no such file or directory",
            "command not found",
            "error:",
            "failed",
            "not found",
            "virtual manifest",
        ],
    ))
}

pub fn gemini_tool_text_has_version_lines(text: &str) -> Result<bool, KernelError> {
    const TOOL_PREFIXES: &[&str] = &[
        "rtk ",
        "sqz ",
        "sqz-mcp ",
        "token-savior ",
        "claw-compactor ",
        "prodex ",
        "codex ",
    ];
    Ok(text.lines().map(str::trim).any(|line| {
        let bytes = line.as_bytes();
        TOOL_PREFIXES.iter().any(|prefix| {
            bytes
                .get(..prefix.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(prefix.as_bytes()))
        }) && bytes.iter().any(u8::is_ascii_digit)
    }))
}

pub fn gemini_verification_marker(text: &str) -> Result<bool, KernelError> {
    Ok(contains_any(
        text,
        &[
            "--version",
            "version:",
            "verification:",
            "already up to date",
            "up-to-date",
        ],
    ) || gemini_tool_text_has_version_lines(text)?)
}

pub fn gemini_process_exited_zero(text: &str) -> Result<bool, KernelError> {
    Ok(folded_matches(text, "process exited with code 0")
        .next()
        .is_some())
}

pub fn gemini_command_output_only(text: &str) -> Result<bool, KernelError> {
    Ok(contains_any(
        text,
        &[
            "only the command output",
            "command output only",
            "only with the command output",
        ],
    ))
}
