use super::{check_length, push_projected, terminal_ascii};
use crate::KernelError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CodexTerminalInput {
    TermProgram,
    Term,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum CodexTerminalKind {
    AppleTerminal = 0,
    Ghostty = 1,
    Iterm2 = 2,
    WarpTerminal = 3,
    VsCode = 4,
    WezTerm = 5,
    Kitty = 6,
    Alacritty = 7,
    Konsole = 8,
    GnomeTerminal = 9,
    Vte = 10,
    WindowsTerminal = 11,
    Dumb = 12,
    Unknown = 13,
}

impl CodexTerminalKind {
    fn token(self) -> (&'static str, bool) {
        match self {
            Self::AppleTerminal => ("Apple_Terminal", true),
            Self::Ghostty => ("Ghostty", true),
            Self::Iterm2 => ("iTerm.app", true),
            Self::WarpTerminal => ("WarpTerminal", true),
            Self::VsCode => ("vscode", true),
            Self::WezTerm => ("WezTerm", true),
            Self::Kitty => ("kitty", false),
            Self::Alacritty => ("Alacritty", false),
            Self::Konsole => ("Konsole", true),
            Self::GnomeTerminal => ("gnome-terminal", false),
            Self::Vte => ("VTE", true),
            Self::WindowsTerminal => ("WindowsTerminal", false),
            Self::Dumb => ("dumb", false),
            Self::Unknown => ("unknown", false),
        }
    }
}

/// Render and sanitize a terminal token. An explicitly empty program still
/// takes precedence over TERM and the detected terminal kind.
pub fn codex_terminal_token(
    kind: CodexTerminalKind,
    program: Option<&str>,
    version: Option<&str>,
    term: Option<&str>,
) -> Result<String, KernelError> {
    for part in [program, version, term].into_iter().flatten() {
        check_length(part)?;
    }
    let version = version.filter(|value| !value.is_empty());
    let (base, version) = if let Some(program) = program {
        (program, version)
    } else if let Some(term) = term.filter(|value| !value.is_empty()) {
        (term, None)
    } else {
        let (label, has_version) = kind.token();
        (label, version.filter(|_| has_version))
    };
    let mut output = String::new();
    output
        .try_reserve_exact(base.len() + version.map_or(0, |value| value.len() + 1))
        .map_err(|_| KernelError::Capacity)?;
    push_projected(&mut output, base, terminal_ascii);
    if let Some(version) = version {
        output.push('/');
        push_projected(&mut output, version, terminal_ascii);
    }
    Ok(output)
}

/// Classify normalized TERM_PROGRAM names or exact TERM aliases.
pub fn codex_terminal_kind(
    input: &str,
    source: CodexTerminalInput,
) -> Result<CodexTerminalKind, KernelError> {
    use CodexTerminalKind::*;
    check_length(input)?;
    if source == CodexTerminalInput::Term {
        return Ok(match input {
            "wezterm" | "wezterm-mux" => WezTerm,
            "dumb" => Dumb,
            _ => Unknown,
        });
    }
    let name = input
        .trim()
        .bytes()
        .filter(|&byte| !matches!(byte, b' ' | b'-' | b'_' | b'.'))
        .map(|byte| byte.to_ascii_lowercase());
    let kind = [
        ("appleterminal", AppleTerminal),
        ("ghostty", Ghostty),
        ("iterm", Iterm2),
        ("iterm2", Iterm2),
        ("itermapp", Iterm2),
        ("warp", WarpTerminal),
        ("warpterminal", WarpTerminal),
        ("vscode", VsCode),
        ("wezterm", WezTerm),
        ("kitty", Kitty),
        ("alacritty", Alacritty),
        ("konsole", Konsole),
        ("gnometerminal", GnomeTerminal),
        ("vte", Vte),
        ("windowsterminal", WindowsTerminal),
        ("dumb", Dumb),
    ]
    .into_iter()
    .find_map(|(alias, kind)| name.clone().eq(alias.bytes()).then_some(kind))
    .unwrap_or(Unknown);
    Ok(kind)
}

/// Return the first two Unicode whitespace-delimited tmux termtype tokens.
pub fn codex_term_program_parts(text: &str) -> Result<(String, Option<String>), KernelError> {
    check_length(text)?;
    let mut parts = text.split_whitespace();
    Ok((
        parts.next().unwrap_or_default().to_owned(),
        parts.next().map(str::to_owned),
    ))
}
