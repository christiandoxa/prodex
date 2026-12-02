//! Codex version, terminal metadata, and User-Agent projections.

mod terminal;

pub use terminal::{
    CodexTerminalInput, CodexTerminalKind, codex_term_program_parts, codex_terminal_kind,
    codex_terminal_token,
};

use crate::KernelError;

const MAX_BYTES: usize = 1_048_576;

fn check_length(value: &str) -> Result<(), KernelError> {
    if value.len() > MAX_BYTES {
        return Err(KernelError::InvalidInput);
    }
    Ok(())
}

/// Select the rightmost whitespace-delimited version-like token and trim
/// trailing punctuation.
pub fn codex_probe_version(output: &str) -> Result<Option<&str>, KernelError> {
    check_length(output)?;
    Ok(output
        .split_whitespace()
        .rev()
        .find(|token| {
            token.as_bytes().first().is_some_and(u8::is_ascii_digit) && token.contains('.')
        })
        .map(|token| {
            token.trim_end_matches(|ch: char| {
                !ch.is_ascii_alphanumeric() && !matches!(ch, '.' | '-')
            })
        }))
}

fn terminal_ascii(ch: char) -> bool {
    ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.' | '/')
}

fn push_projected(output: &mut String, input: &str, accepted: impl Fn(char) -> bool) {
    output.extend(input.chars().map(|ch| if accepted(ch) { ch } else { '_' }));
}

fn project_ascii(input: &str, accepted: impl Fn(char) -> bool) -> Result<String, KernelError> {
    check_length(input)?;
    let mut output = String::new();
    output
        .try_reserve_exact(input.len())
        .map_err(|_| KernelError::Capacity)?;
    push_projected(&mut output, input, accepted);
    Ok(output)
}

/// Printable-ASCII User-Agent fallback when a HeaderValue was rejected.
pub fn codex_user_agent_printable(candidate: &str) -> Result<String, KernelError> {
    project_ascii(candidate, |ch| (' '..='~').contains(&ch))
}

/// Project a terminal token using one underscore per invalid Unicode scalar.
pub fn codex_terminal_header_token(candidate: &str) -> Result<String, KernelError> {
    project_ascii(candidate, terminal_ascii)
}

/// Whether a metadata value contains a non-whitespace character.
pub fn codex_nonwhitespace(value: &str) -> Result<bool, KernelError> {
    check_length(value)?;
    Ok(!value.trim().is_empty())
}

#[cfg(test)]
mod terminal_token_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_version_probe_retains_rightmost_candidate() {
        for (value, expected) in [
            ("codex-cli 0.142.5\n", Some("0.142.5")),
            ("codex-cli 1.2.3 5.6.7,", Some("5.6.7")),
            ("v1.2.3 2.3.4!", Some("2.3.4")),
            (" 0.142.5\u{2003}2.0.0-BETA❄ ", Some("2.0.0-BETA")),
            ("foo\t2.3.4-alpha.1", Some("2.3.4-alpha.1")),
            ("v1.2.3", None),
            ("unknown", None),
            ("", None),
        ] {
            assert_eq!(codex_probe_version(value), Ok(expected), "{value:?}");
        }
        assert_eq!(
            codex_probe_version(&"x".repeat(MAX_BYTES + 1)),
            Err(KernelError::InvalidInput)
        );
    }

    #[test]
    fn terminal_token_projection_and_nonspace_are_unicode_scalar_based() {
        assert_eq!(
            codex_terminal_header_token("Ghostty/1.2 α\t🧭"),
            Ok("Ghostty/1.2____".into())
        );
        assert_eq!(
            codex_terminal_header_token("xterm-256color"),
            Ok("xterm-256color".into())
        );
        assert_eq!(codex_terminal_header_token(""), Ok(String::new()));
        assert_eq!(codex_nonwhitespace(" \u{2003} \u{00a0}"), Ok(false));
        assert_eq!(codex_nonwhitespace(" \u{2003}α "), Ok(true));
        assert_eq!(codex_nonwhitespace(""), Ok(false));
    }

    #[test]
    fn codex_terminal_aliases_preserve_exact_modes() {
        use CodexTerminalInput::{Term, TermProgram};
        use CodexTerminalKind as K;
        for (name, expected) in [
            ("Apple_Terminal", K::AppleTerminal),
            ("  iTerm.app  ", K::Iterm2),
            ("I-TERM_2", K::Iterm2),
            ("WARP terminal", K::WarpTerminal),
            ("gnome-terminal", K::GnomeTerminal),
            ("Windows.Terminal", K::WindowsTerminal),
            ("Ghostty", K::Ghostty),
            ("kitty", K::Kitty),
            ("VsCode", K::VsCode),
            ("WezTerm", K::WezTerm),
            ("alacritty", K::Alacritty),
            ("Konsole", K::Konsole),
            ("VTE", K::Vte),
            ("DUMB", K::Dumb),
            ("unsupported", K::Unknown),
            (" Ghostty\t", K::Ghostty),
            ("\u{2003}Ghostty\u{00a0}", K::Ghostty),
            ("ghostty\tbroken", K::Unknown),
            ("ghostty\0", K::Unknown),
            ("日本語", K::Unknown),
        ] {
            assert_eq!(
                codex_terminal_kind(name, TermProgram),
                Ok(expected),
                "{name:?}"
            );
        }
        for (name, expected) in [
            ("wezterm", K::WezTerm),
            ("wezterm-mux", K::WezTerm),
            ("dumb", K::Dumb),
            ("DUMB", K::Unknown),
            ("ghostty", K::Unknown),
            ("wezterm\n", K::Unknown),
        ] {
            assert_eq!(codex_terminal_kind(name, Term), Ok(expected));
        }
    }

    #[test]
    fn codex_tmux_termtype_split_uses_unicode_whitespace() {
        assert_eq!(codex_term_program_parts(""), Ok(("".into(), None)));
        assert_eq!(
            codex_term_program_parts(" \u{2003}Ghostty\u{00a0}1.2.3 extra"),
            Ok(("Ghostty".into(), Some("1.2.3".into())))
        );
        assert_eq!(
            codex_term_program_parts("wezterm"),
            Ok(("wezterm".into(), None))
        );
        assert_eq!(
            codex_term_program_parts(" \u{2003} "),
            Ok(("".into(), None))
        );
        assert_eq!(
            codex_term_program_parts("日本語\u{2028}2.0"),
            Ok(("日本語".into(), Some("2.0".into())))
        );
    }

    #[test]
    fn codex_terminal_rejects_oversized_input() {
        let oversized = "x".repeat(MAX_BYTES + 1);
        assert_eq!(
            codex_terminal_kind(&oversized, CodexTerminalInput::Term),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(
            codex_term_program_parts(&oversized),
            Err(KernelError::InvalidInput)
        );
    }

    #[test]
    fn codex_agent_projection_is_one_char_per_unicode_scalar() {
        assert_eq!(
            codex_user_agent_printable("hello world"),
            Ok("hello world".into())
        );
        assert_eq!(
            codex_user_agent_printable("Codex/1.0 🚀\tα\n"),
            Ok("Codex/1.0 ____".into())
        );
        assert_eq!(codex_user_agent_printable(""), Ok(String::new()));
        assert_eq!(
            codex_user_agent_printable(&"x".repeat(MAX_BYTES + 1)),
            Err(KernelError::InvalidInput)
        );
    }
}
