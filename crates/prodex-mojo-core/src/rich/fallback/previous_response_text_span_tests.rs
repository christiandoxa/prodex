use super::*;

#[test]
fn compiled_previous_response_text_span_selects_trimmed_original_unicode() {
    for (text, expected) in [
        ("", None),
        (" \t\u{3000}\n", None),
        (
            " \u{2003}previous_response_not_found \u{3000}\t",
            Some("previous_response_not_found"),
        ),
        (
            "previous_response_not_found",
            Some("previous_response_not_found"),
        ),
        (
            " Previous response with id 'resp-雪' not found. ",
            Some("Previous response with id 'resp-雪' not found."),
        ),
        (
            "unrelated previous_response_not_found in documentation",
            None,
        ),
        ("ordinary output", None),
        (" \u{2003}unrelated content\t ", None),
    ] {
        assert_eq!(
            previous_response_text_message_span(text),
            Ok(expected),
            "{text:?}",
        );
    }
}
