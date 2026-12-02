use super::*;

#[test]
fn gemini_rtk_preserves_raw_word_policy_and_wrapping() {
    for (input, expected) in [
        ("git status", Some("rtk git status")),
        ("git branch", None),
        ("echo cargo test", None),
        ("cd /repo && cargo test", Some("cd /repo && rtk cargo test")),
        (
            "X=é　/usr/bin/cargo (test)",
            Some("X=é　rtk /usr/bin/cargo (test)"),
        ),
        (
            "rtk git status || npm test",
            Some("rtk git status || rtk npm test"),
        ),
        ("X=1 rtk cargo test", None),
        ("claw-compactor compact", Some("rtk claw-compactor compact")),
        (
            "claw-compactor summarize",
            Some("rtk claw-compactor summarize"),
        ),
        (
            "prodex-claw-compactor-auto",
            Some("rtk prodex-claw-compactor-auto"),
        ),
        ("'cargo' test", None),
        ("", None),
    ] {
        assert_eq!(
            gemini_rtk_shell_command(input).unwrap().as_deref(),
            expected,
            "{input:?}"
        );
    }
    let long = format!("/{}cargo test", "x/".repeat(5000));
    assert_eq!(
        gemini_rtk_shell_command(&long).unwrap(),
        Some(format!("rtk {long}"))
    );
}
