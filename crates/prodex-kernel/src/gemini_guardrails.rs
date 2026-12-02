mod commands;
mod conversation;
mod text;

pub use commands::{
    gemini_command_matches_required, gemini_exact_output_marker_match,
    gemini_extract_command_output, gemini_normalized_command_is_empty,
    gemini_required_exact_output_command,
};
pub use conversation::gemini_guardrail_json;
pub use text::{
    gemini_command_output_only, gemini_process_exited_zero, gemini_success_claim,
    gemini_tool_intent, gemini_tool_text_has_failure, gemini_tool_text_has_version_lines,
    gemini_verification_marker, gemini_wait_or_poll_reason,
};

/// Conversation projection requested by the Gemini guardrail caller.
#[derive(Clone, Copy)]
#[repr(i64)]
pub enum GeminiGuardrailJsonOperation {
    PayloadText,
    UnverifiedSuccessClaim,
    ExactOutputSelection,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeminiWaitOrPollReason {
    IWillPoll,
    IllPoll,
    INeedToWait,
    LetsWait,
    StillRunning,
    IsStillRunning,
    IWillWait,
    IllWait,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeminiToolIntent {
    ExecCommand,
    WriteStdin,
    ApplyPatch,
    SqzGrep,
    SqzReadFile,
    SqzListDir,
    ReadMcpResource,
    ListMcpResources,
    ToolSearch,
    Rg,
    Grep,
}

#[cfg(test)]
mod conversation_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gemini_guardrail_text_kernel_preserves_policy_tables() {
        assert_eq!(
            gemini_wait_or_poll_reason("  I'LL POLL once  ").unwrap(),
            Some(GeminiWaitOrPollReason::IllPoll)
        );
        assert_eq!(gemini_wait_or_poll_reason("short").unwrap(), None);

        assert_eq!(
            gemini_tool_intent("Next, I'll use EXEC_COMMAND now").unwrap(),
            Some(GeminiToolIntent::ExecCommand)
        );
        assert_eq!(
            gemini_tool_intent("Next, I'll use my_exec_command_extra now").unwrap(),
            None
        );
        assert_eq!(
            gemini_tool_intent("I will inspect with RG.").unwrap(),
            Some(GeminiToolIntent::Rg)
        );

        assert!(gemini_success_claim("Everything is COMPLETE").unwrap());
        assert!(gemini_tool_text_has_failure("ERROR: command failed").unwrap());
        assert!(!gemini_tool_text_has_failure("process exited with code 0").unwrap());
        assert!(gemini_tool_text_has_version_lines("Prodex 0.433.0\n").unwrap());
        assert!(gemini_verification_marker("verification: ok").unwrap());
        assert!(gemini_process_exited_zero("Process exited with code 0").unwrap());
        assert!(gemini_command_output_only("Answer only with the command output").unwrap());
        assert!(!gemini_command_output_only("Summarize the command output").unwrap());
        assert_eq!(
            gemini_required_exact_output_command("Please RUN EXACTLY:\n  cargo   test  \n")
                .unwrap(),
            Some("cargo   test")
        );
        assert_eq!(
            gemini_required_exact_output_command("Do this, then run  cargo check. Continue.")
                .unwrap(),
            Some("cargo check")
        );
        assert_eq!(
            gemini_extract_command_output("prefix\nOutput:\n  ok\n\ndiff --git a/a b/a\nignored")
                .unwrap(),
            Some("ok")
        );
        assert_eq!(
            gemini_extract_command_output("Output:\nSuccess. Updated the following files:\na.rs")
                .unwrap(),
            None
        );
        assert!(
            gemini_exact_output_marker_match(
                "echo PRODEX_VERIFY_12345",
                "done PRODEX_VERIFY_12345"
            )
            .unwrap()
        );
        assert!(
            !gemini_exact_output_marker_match(
                "echo PRODEX_VERIFY_12345",
                "done prodex_verify_12345"
            )
            .unwrap()
        );
        assert!(gemini_normalized_command_is_empty("  \"''\"  ").unwrap());
        assert!(gemini_command_matches_required("\"cargo    test\"", "cargo test").unwrap());
        assert!(
            gemini_command_matches_required(
                "echo PRODEX_VERIFY_12345",
                "printf x && echo PRODEX_VERIFY_12345"
            )
            .unwrap()
        );
    }
}
