use super::*;

#[test]
fn codebase_version_accepts_dev_and_requires_exact_release_syntax() {
    for (line, expected) in [
        ("codebase-memory-mcp dev", true),
        ("codebase-memory-mcp 0.9.1-rc.1", true),
        ("codebase-memory-mcp 0.9.1", true),
        ("codebase-memory-mcp 1.0.0-alpha+build.01", true),
        ("codebase-memory-mcp 0.9.1-rc.0", false),
        ("codebase-memory-mcp 0.9.0", false),
        ("codebase-memory-mcp v0.9.1", false),
        ("codebase-memory-mcp 0.9.1 ", false),
        ("codebase-memory-mcp \u{2003}0.9.1", false),
        ("codebase-memory-mcp 0.9.1 extra", false),
        (" codebase-memory-mcp 0.9.1", false),
        ("codebase-memory-mcp DEV", false),
    ] {
        assert_eq!(
            codebase_memory_version_supported(line, "0.9.1-rc.1"),
            Ok(expected),
            "{line}"
        );
    }
    assert_eq!(
        codebase_memory_version_supported("codebase-memory-mcp dev", "invalid"),
        Ok(true)
    );
    assert_eq!(
        codebase_memory_version_supported("codebase-memory-mcp 1.0.0", "invalid"),
        Ok(false)
    );
}

#[test]
fn daemon_status_preserves_success_and_prefix_semantics() {
    for success in [false, true] {
        for (line, expected) in [
            ("daemon: active (permanent)", success),
            ("daemon: active-other", success),
            ("daemon: not running", true),
            ("daemon: not running yet", true),
            (" daemon: active", false),
            ("Daemon: active", false),
            ("usage: daemon <command>", false),
            ("", false),
        ] {
            assert_eq!(
                codebase_memory_daemon_status_supported(success, line),
                Ok(expected)
            );
        }
    }
}

#[test]
fn newest_stable_version_preserves_total_order_and_first_ties() {
    for (names, expected) in [
        (&[][..], None),
        (&["v99.0.0", " 9.0.0", "2.0.0-rc.1", "01.2.3"][..], None),
        (&["1.9.0", "1.10.0", "2.0.0-rc.1"][..], Some(1)),
        (&["1.2.3", "1.2.3"][..], Some(0)),
        (
            &["1.2.3+build.01", "1.2.3+build.2", "1.2.3+build.002"][..],
            Some(2),
        ),
        (&["1.2.3+0", "1.2.3+00", "1.2.3+000"][..], Some(2)),
        (
            &["18446744073709551616.0.0", "18446744073709551615.0.0"][..],
            Some(1),
        ),
    ] {
        assert_eq!(optional_tool_newest_stable_version(names), Ok(expected));
    }
}

#[test]
fn stable_manifest_version_distinguishes_syntax_from_compatibility() {
    use OptionalToolStableVersion::*;
    for (version, minimum, expected) in [
        ("1.2.3", "1.2.3", Ok(Supported)),
        ("1.2.3+build.01", "1.2.3", Ok(Supported)),
        ("1.2.3+build.01", "1.2.3+build.2", Ok(Incompatible)),
        ("1.2.2", "1.2.3", Ok(Incompatible)),
        ("2.0.0-rc.1", "1.2.3", Ok(Incompatible)),
        ("v1.2.3", "1.2.3", Ok(Malformed)),
        ("1.2.03", "1.2.3", Ok(Malformed)),
        ("1.2.3\u{a0}", "1.2.3", Ok(Malformed)),
        ("invalid", "invalid", Ok(Malformed)),
        ("2.0.0-rc.1", "invalid", Err(InvalidInput)),
    ] {
        assert_eq!(optional_tool_stable_version(version, minimum), expected);
    }
    assert_eq!(
        optional_tool_version_at_least("0.9.1-rc.1", "0.9.1-rc.1"),
        Ok(true)
    );
    assert_eq!(optional_tool_version_at_least("v1.0.0", "0.9.1"), Ok(false));
    assert_eq!(
        optional_tool_version_at_least("invalid", "invalid"),
        Err(InvalidInput)
    );
}

#[test]
fn probe_version_preserves_first_valid_token_and_total_order() {
    use OptionalToolProbeVersion::*;
    for (text, minimum, expected) in [
        (
            " tool\u{2003}v1.2.3\u{a0}[vv2.3.4] ",
            "1.2.3",
            Supported("1.2.3"),
        ),
        ("[vv2.3.4]", "\u{a0}v2.3.4\u{2003}", Supported("2.3.4")),
        ("0.0.1 999.0.0", "1.0.0", TooOld("0.0.1")),
        ("1.2.3-rc.1 1.2.3", "1.2.3", TooOld("1.2.3-rc.1")),
        ("invalid 01.2.3 1.2.3", "1.2.3", Supported("1.2.3")),
        ("1.2.3+build.01", "1.2.3", Supported("1.2.3+build.01")),
        ("1.2.3+build.01", "1.2.3+build.2", TooOld("1.2.3+build.01")),
        (
            "1.2.3+build.002",
            "1.2.3+build.2",
            Supported("1.2.3+build.002"),
        ),
        ("1.2.3+0", "1.2.3+00", TooOld("1.2.3+0")),
        ("V1.2.3", "1.2.3", Missing),
        ("18446744073709551616.0.0", "1.0.0", Missing),
        ("\u{2002} ", "invalid", Missing),
        ("", "1.0.0", Missing),
    ] {
        assert_eq!(
            optional_tool_probe_version(text, minimum),
            Ok(expected),
            "{text}"
        );
    }
    assert_eq!(
        optional_tool_probe_version("1.2.3", "vv1.2.3"),
        Err(InvalidInput)
    );
}

#[test]
fn version_policy_enforces_individual_and_batch_limits() {
    let max = "x".repeat(MAX_TEXT_BYTES);
    let oversized = format!("{max}x");
    assert_eq!(
        optional_tool_probe_version(&oversized, "1.0.0"),
        Err(InvalidInput)
    );
    assert_eq!(
        optional_tool_probe_version("", &oversized),
        Err(InvalidInput)
    );
    assert_eq!(
        optional_tool_newest_stable_version(&[&oversized]),
        Err(InvalidInput)
    );

    let mut names = vec![max.as_str(); 64];
    assert_eq!(optional_tool_newest_stable_version(&names), Ok(None));
    names.push("x");
    assert_eq!(
        optional_tool_newest_stable_version(&names),
        Err(InvalidInput)
    );

    let names = vec![""; MAX_NAMES + 1];
    assert_eq!(
        optional_tool_newest_stable_version(&names),
        Err(InvalidInput)
    );
}
