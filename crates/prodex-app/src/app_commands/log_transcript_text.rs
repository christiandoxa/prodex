use std::borrow::Cow;

pub(super) fn transcript_visible_message_text(text: &str) -> Option<String> {
    visible_transcript_lines(text, |line| {
        line.contains("/.prodex/profiles/.prodex-overlay-") && line.contains("/attachments/")
    })
}

pub(super) fn transcript_visible_tool_output(output: &str) -> Option<String> {
    let output = strip_transcript_ansi_codes(output);
    let output = output.trim();
    if !output.contains('\n') && transcript_looks_binary(output, BinarySample::Document) {
        return None;
    }
    visible_transcript_lines(output, |line| {
        transcript_looks_binary(line, BinarySample::Line)
    })
}

fn strip_transcript_ansi_codes(input: &str) -> Cow<'_, str> {
    if !input.contains(['\u{1b}', '\r']) {
        return Cow::Borrowed(input);
    }
    let mut characters = input.chars().peekable();
    let mut output = String::with_capacity(input.len());
    while let Some(character) = characters.next() {
        match character {
            '\u{1b}' => match characters.next() {
                Some('[') => {
                    // A CSI ends at its first ASCII final byte.
                    for part in characters.by_ref() {
                        if ('@'..='~').contains(&part) {
                            break;
                        }
                    }
                }
                Some(']') => {
                    // An OSC ends at BEL or the ESC and backslash pair.
                    let mut previous_was_escape = false;
                    for part in characters.by_ref() {
                        if part == '\u{7}' || (previous_was_escape && part == '\\') {
                            break;
                        }
                        previous_was_escape = part == '\u{1b}';
                    }
                }
                Some(_) | None => {}
            },
            '\r' if characters.peek() == Some(&'\n') => {}
            '\r' => output.push('\n'),
            _ => output.push(character),
        }
    }
    Cow::Owned(output)
}

fn visible_transcript_lines(text: &str, hide_line: impl Fn(&str) -> bool) -> Option<String> {
    let mut output = String::new();
    let mut pending_blank = false;
    // Only a newline splits a line. A bare carriage return inside a message is preserved.
    for raw_line in text.split('\n') {
        let line = raw_line.trim_end();
        if line.is_empty() {
            pending_blank = !output.is_empty();
            continue;
        }
        if hide_line(line) {
            continue;
        }
        if !output.is_empty() {
            output.push('\n');
            if pending_blank {
                output.push('\n');
            }
        }
        output.push_str(line);
        pending_blank = false;
    }
    (!output.is_empty()).then_some(output)
}

enum BinarySample {
    Document,
    Line,
}

fn transcript_looks_binary(text: &str, sample: BinarySample) -> bool {
    const MAX_SAMPLE_CHARACTERS: usize = 4096;
    let mut total = 0;
    let mut suspicious = 0;
    let mut replacements = 0;
    let mut controls = 0;
    let mut readable_ascii = 0;
    let mut non_ascii = 0;
    let mut whitespace = 0;
    for character in text.chars().take(MAX_SAMPLE_CHARACTERS) {
        let ascii = character.is_ascii();
        let space = character.is_whitespace();
        let alphanumeric = character.is_alphanumeric();
        let replacement = character == '\u{fffd}';
        let control = is_unsafe_transcript_control(character);
        total += 1;
        whitespace += usize::from(space);
        replacements += usize::from(replacement);
        controls += usize::from(control);
        readable_ascii +=
            usize::from(ascii && (alphanumeric || space || character.is_ascii_punctuation()));
        non_ascii += usize::from(!ascii);
        suspicious += usize::from(replacement || control || (!ascii && !alphanumeric && !space));
    }
    if total == 0 {
        return false;
    }
    match sample {
        BinarySample::Document => {
            replacements >= 3 || controls > 0 || suspicious * 4 > total || suspicious >= 8
        }
        BinarySample::Line => {
            let mojibake = total >= 24
                && non_ascii >= 8
                && non_ascii * 100 >= total * 20
                && readable_ascii * 100 <= total * 55
                && whitespace * 6 <= total;
            replacements > 0
                || controls > 0
                || mojibake
                || suspicious * 5 >= total
                || suspicious >= 6
        }
    }
}

fn is_unsafe_transcript_control(character: char) -> bool {
    character.is_control() && !matches!(character, '\n' | '\r' | '\t')
}

pub(super) fn normalize_transcript_safe_text(text: &str) -> String {
    const MAX_BYTES: usize = 64 * 1024;
    const TRUNCATED_PREFIX_BYTES: usize = MAX_BYTES - 16;
    let mut output = String::with_capacity(text.len().min(MAX_BYTES));
    for character in text.chars() {
        let character = if is_unsafe_transcript_control(character) {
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
    fn ansi_normalization_preserves_utf8_escape_and_line_boundaries() {
        for (input, expected) in [
            ("", ""),
            ("plain ASCII", "plain ASCII"),
            ("\u{1b}[31mred\u{1b}[0m", "red"),
            ("\u{1b}]0;caption\u{7}ready", "ready"),
            ("\u{1b}]0;caption\u{1b}\\done", "done"),
            ("x\r\ny\rz", "x\ny\nz"),
            ("表🙂 \u{1b}🙂safe", "表🙂 safe"),
            ("abc\u{1b}", "abc"),
            ("\u{1b}[unfinished", "nfinished"),
            ("\u{1b}[123", ""),
            ("\u{1b}]unfinished", ""),
            ("a\u{1b}[8msecret", "asecret"),
            ("a\u{1b}]text\u{1b}\\b", "ab"),
            ("left\u{1b}[🧭31mright", "leftright"),
            ("left\r\u{1b}[0m\nright", "left\n\nright"),
        ] {
            assert_eq!(strip_transcript_ansi_codes(input), expected, "{input:?}");
        }
    }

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
        for prefix in ["a".repeat(4096), format!("表{}", "a".repeat(4095))] {
            let text = format!("{prefix}\u{0}tail");
            assert_eq!(transcript_visible_tool_output(&text), Some(text));
        }
        let text = format!("{}\u{0}tail", "a".repeat(4095));
        assert_eq!(transcript_visible_tool_output(&text), None);
    }

    #[test]
    fn tool_projection_hides_binary_lines_and_retains_one_blank_line() {
        assert_eq!(
            transcript_visible_tool_output("before\n\n\u{fffd}\u{fffd}\u{fffd}\u{0}bad\n\nafter")
                .as_deref(),
            Some("before\n\nafter"),
        );
        assert_eq!(
            transcript_visible_tool_output("\u{fffd}\u{fffd}\u{fffd}\u{0}bad"),
            None
        );
    }

    #[test]
    fn binary_detection_preserves_unicode_and_line_thresholds() {
        use BinarySample::{Document, Line};
        for (input, sample, expected) in [
            ("", Line, false),
            ("", Document, false),
            ("ASCII text 123 + !!", Line, false),
            ("表🙂", Line, true),
            ("hello 表🙂", Line, false),
            ("hello 表🙂", Document, false),
            ("\u{fffd}", Line, true),
            ("\u{fffd}", Document, true),
            ("\u{fffd}\u{fffd}\u{fffd}", Document, true),
            ("abc\u{0}def", Line, true),
            ("abc\u{0}def", Document, true),
            ("💥👍😊", Line, true),
            ("💥👍😊", Document, true),
            ("éééééééé", Line, false),
            ("a1234xyz", Document, false),
        ] {
            assert_eq!(
                transcript_looks_binary(input, sample),
                expected,
                "{input:?}"
            );
        }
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
