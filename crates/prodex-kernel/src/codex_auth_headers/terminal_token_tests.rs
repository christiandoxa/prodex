use super::*;

#[test]
fn terminal_token_preserves_all_labels_and_version_rules() {
    use CodexTerminalKind as K;
    for (kind, label, versioned) in [
        (K::AppleTerminal, "Apple_Terminal", "Apple_Terminal/1.2"),
        (K::Ghostty, "Ghostty", "Ghostty/1.2"),
        (K::Iterm2, "iTerm.app", "iTerm.app/1.2"),
        (K::WarpTerminal, "WarpTerminal", "WarpTerminal/1.2"),
        (K::VsCode, "vscode", "vscode/1.2"),
        (K::WezTerm, "WezTerm", "WezTerm/1.2"),
        (K::Kitty, "kitty", "kitty"),
        (K::Alacritty, "Alacritty", "Alacritty"),
        (K::Konsole, "Konsole", "Konsole/1.2"),
        (K::GnomeTerminal, "gnome-terminal", "gnome-terminal"),
        (K::Vte, "VTE", "VTE/1.2"),
        (K::WindowsTerminal, "WindowsTerminal", "WindowsTerminal"),
        (K::Dumb, "dumb", "dumb"),
        (K::Unknown, "unknown", "unknown"),
    ] {
        assert_eq!(
            codex_terminal_token(kind, None, None, None).as_deref(),
            Ok(label)
        );
        assert_eq!(
            codex_terminal_token(kind, None, Some(""), Some("")).as_deref(),
            Ok(label)
        );
        assert_eq!(
            codex_terminal_token(kind, None, Some("1.2"), None).as_deref(),
            Ok(versioned)
        );
    }
}

#[test]
fn terminal_token_preserves_precedence_and_scalar_sanitizing() {
    use CodexTerminalKind as K;
    for (program, version, term, expected) in [
        (Some("Program"), Some("2"), Some("term"), "Program/2"),
        (Some(""), None, Some("term"), ""),
        (Some(""), Some("2"), Some("term"), "/2"),
        (Some("Program"), Some(""), Some("term"), "Program"),
        (None, Some("2"), Some("xterm-256color"), "xterm-256color"),
        (None, Some("2"), Some(""), "Ghostty/2"),
        (Some("AZaz09-_./"), None, None, "AZaz09-_./"),
        (Some("a🦀é\u{301}\n\0z"), Some("β 1"), None, "a_____z/__1"),
    ] {
        assert_eq!(
            codex_terminal_token(K::Ghostty, program, version, term).as_deref(),
            Ok(expected)
        );
    }
}

#[test]
fn terminal_token_checks_the_bound_for_all_supplied_fields() {
    let oversized = "x".repeat(MAX_BYTES + 1);
    for (program, version, term) in [
        (Some(oversized.as_str()), None, None),
        (None, Some(oversized.as_str()), None),
        (Some("Ghostty"), None, Some(oversized.as_str())),
    ] {
        assert_eq!(
            codex_terminal_token(CodexTerminalKind::Unknown, program, version, term),
            Err(KernelError::InvalidInput)
        );
    }
}
