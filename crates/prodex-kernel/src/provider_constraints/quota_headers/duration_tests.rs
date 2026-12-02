use super::*;

#[test]
fn quota_duration_preserves_compound_units_whitespace_and_rounding() {
    for (text, expected) in [
        ("", None),
        (" \t\u{2003}", None),
        ("0", Some(0)),
        ("0ms", Some(0)),
        (".5", Some(1)),
        ("1d2h3m4s5ms6", Some(93_791)),
        ("1h30m", Some(5_400)),
        ("500ms500ms", Some(1)),
        ("500ms501ms", Some(2)),
        ("1 2 . 5s", Some(13)),
        ("\u{2003}1\t.\n5h\u{3000}", Some(5_400)),
        ("\u{b}1s\u{b}", Some(1)),
        ("1\u{b}s", None),
        ("1\u{2003}s", None),
        ("1m s", None),
        ("1M", None),
        ("1e3s", None),
        ("-1s", None),
        ("+1s", None),
        ("NaNs", None),
        ("infs", None),
        (".s", None),
        ("1s..s", None),
        ("1s2ss", None),
        ("1s\0", None),
        ("1s東京", None),
        ("9223372036854775808s", Some(i64::MAX)),
    ] {
        assert_eq!(
            provider_quota_duration_seconds(text),
            Ok(expected),
            "{text:?}"
        );
    }
    assert_eq!(
        provider_quota_duration_seconds(&format!("{}d", "9".repeat(400))),
        Ok(Some(i64::MAX))
    );
    assert_eq!(
        provider_quota_duration_seconds(&format!("0.{}1ms", "0".repeat(330))),
        Ok(Some(0))
    );
}

#[test]
fn quota_duration_handles_large_segment_counts() {
    assert_eq!(
        provider_quota_duration_seconds(&"0s".repeat(65_537)),
        Ok(Some(0))
    );
}
