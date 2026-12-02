use super::*;

#[test]
fn kernel_rate_limit_header_nonempty_matches_unicode_whitespace_contract() {
    for (value, expected) in [
        ("", false),
        (" \t\n", false),
        ("\u{2003}\u{3000}\u{a0}", false),
        ("rate_limit_reached", true),
        (" \u{2003}workspace_member_credits_depleted\u{3000}", true),
        ("-", true),
        ("🧭", true),
    ] {
        assert_eq!(
            rate_limit_header_nonempty(value).unwrap(),
            expected,
            "{value:?}"
        );
    }
    assert_eq!(
        rate_limit_header_class(" rate_limit_reached "),
        Ok(RATE_LIMIT_HEADER_CLASS_RATE)
    );
    assert_eq!(
        rate_limit_header_class("\u{2003}workspace_member_credits_depleted\u{3000}"),
        Ok(RATE_LIMIT_HEADER_CLASS_QUOTA)
    );
}
