pub(super) fn transcript_visible_message_text(text: &str) -> Option<String> {
    prodex_mojo_core::log::normalize_transcript_visible_text(text, false)
        .expect("compiled-in Mojo transcript message projection failed")
}

pub(super) fn transcript_visible_tool_output(output: &str) -> Option<String> {
    let output = prodex_mojo_core::log::strip_transcript_ansi_codes(output)
        .expect("compiled-in Mojo transcript normalizer failed");
    prodex_mojo_core::log::normalize_transcript_visible_text(&output, true)
        .expect("compiled-in Mojo transcript tool projection failed")
}

pub(super) fn normalize_transcript_safe_text(text: &str) -> String {
    const MAX_BYTES: usize = 64 * 1024;
    const TRUNCATED_PREFIX_BYTES: usize = MAX_BYTES - 16;
    let mut output = String::with_capacity(text.len().min(MAX_BYTES));
    for character in text.chars() {
        let character = if character.is_control() && !matches!(character, '\n' | '\r' | '\t') {
            ' '
        } else {
            character
        };
        if output.len() + character.len_utf8() > MAX_BYTES {
            output.truncate(output.floor_char_boundary(TRUNCATED_PREFIX_BYTES));
            output.push_str(" …[truncated]");
            break;
        }
        output.push(character);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn message_projection_preserves_blank_lines_and_bare_carriage_returns() {
        let attachment = "/home/test-user/.prodex/profiles/.prodex-overlay-123/attachments/a.png";
        assert_eq!(
            transcript_visible_message_text(&format!("before\n\n{attachment}\nafter")),
            Some("before\n\nafter".to_string()),
        );
        for (input, expected) in [
            ("before\rafter", "before\rafter"),
            ("before\r\nafter", "before\nafter"),
            ("before\n\r\nafter\r", "before\n\nafter"),
        ] {
            assert_eq!(
                transcript_visible_message_text(input).as_deref(),
                Some(expected)
            );
        }
    }

    #[test]
    fn tool_projection_preserves_attachment_text_and_binary_sample_limit() {
        let attachment = "/home/test-user/.prodex/profiles/.prodex-overlay-123/attachments/a.png";
        assert_eq!(
            transcript_visible_tool_output(attachment).as_deref(),
            Some(attachment)
        );
        let text = format!("{}\u{0}tail", "a".repeat(4096));
        assert_eq!(transcript_visible_tool_output(&text), Some(text));
    }

    #[test]
    fn safe_text_preserves_line_controls_and_bounds_the_normalized_bytes() {
        assert_eq!(
            normalize_transcript_safe_text("a\u{0}b\n\r\t表🙂"),
            "a b\n\r\t表🙂"
        );
        let controls = "\u{0085}".repeat(40_000);
        assert_eq!(
            normalize_transcript_safe_text(&controls),
            " ".repeat(40_000)
        );
        let exact = "é".repeat(32_768);
        assert_eq!(normalize_transcript_safe_text(&exact), exact);
    }

    #[test]
    fn safe_text_truncates_large_inputs_at_a_utf8_boundary() {
        let prefix = "x".repeat(65_519);
        let source = format!("{prefix}表{}", "x".repeat(20));
        assert_eq!(
            normalize_transcript_safe_text(&source),
            format!("{prefix} …[truncated]")
        );
        assert_eq!(
            normalize_transcript_safe_text(&"x".repeat(4_000_001)),
            format!("{} …[truncated]", "x".repeat(65_520)),
        );
    }
}
