use crate::audit_log::append_audit_event;
use anyhow::Result;
use prodex_kernel::super_provider_config::runtime_ci_truth_token;
use ratatui::Terminal;
use ratatui::backend::CrosstermBackend;
use std::cell::RefCell;
use std::env;
use std::io::{self, IsTerminal, Write};

#[cfg(test)]
pub(crate) use prodex_core::select_default_codex_home;
pub(crate) use prodex_core::{absolutize, default_codex_home};

pub(crate) fn audit_log_event(
    component: &str,
    action: &str,
    outcome: &str,
    details: serde_json::Value,
) {
    if append_audit_event(component, action, outcome, details).is_err() {
        let message = format!("Warning: failed to persist local audit event {component}/{action}.");
        let _ = print_user_stderr_panel(
            "Prodex Warning",
            std::slice::from_ref(&message),
            std::slice::from_ref(&message),
        );
    }
}

pub(crate) fn print_user_stdout_panel(
    title: &str,
    fields: &[(String, String)],
    fallback_lines: &[String],
) -> Result<()> {
    if io::stdout().is_terminal()
        && env::var_os("CODEX_CI").is_none()
        && terminal_ui::print_panel(title, fields).is_ok()
    {
        return Ok(());
    }
    for line in fallback_lines {
        terminal_ui::print_stdout_line(line)?;
    }
    Ok(())
}

pub(crate) fn print_user_stderr_panel(
    title: &str,
    messages: &[String],
    fallback_lines: &[String],
) -> Result<()> {
    if io::stderr().is_terminal()
        && env::var_os("CODEX_CI").is_none()
        && terminal_ui::print_stderr_panel(title, messages).is_ok()
    {
        return Ok(());
    }
    for line in fallback_lines {
        terminal_ui::print_stderr_line(line)?;
    }
    Ok(())
}

pub(crate) fn print_user_stdout_text_panel(title: &str, body: &str) -> Result<()> {
    if io::stdout().is_terminal()
        && env::var_os("CODEX_CI").is_none()
        && terminal_ui::print_text_panel(title, body).is_ok()
    {
        return Ok(());
    }
    for line in body.lines() {
        terminal_ui::print_stdout_line(line)?;
    }
    Ok(())
}

pub(crate) fn print_launch_status(message: &str) {
    LAUNCH_STATUS_TUI.with(|state| {
        let mut state = state.borrow_mut();
        match state.render(message) {
            Ok(()) => {}
            Err(_) => {
                let fallback = format!("Prodex launch: {message}");
                let _ =
                    print_user_stderr_panel("Prodex Launch", &[message.to_string()], &[fallback]);
            }
        }
    });
}

/// Relinquish the inline preflight viewport before a child TUI takes over.
/// Keeping its saved cursor alive across the child's alternate screen makes
/// shutdown/reconnect output overwrite the old three-line launch panel.
pub(crate) fn finish_launch_status() {
    LAUNCH_STATUS_TUI.with(|state| {
        if let Some(mut terminal) = state.borrow_mut().terminal.take() {
            let _ = terminal.clear();
            let _ = terminal.show_cursor();
        }
    });
}

pub(crate) fn try_inline_terminal<W: Write + IsTerminal>(
    output: W,
    height: u16,
) -> Option<Terminal<CrosstermBackend<W>>> {
    if !inline_tui_allowed() || !output.is_terminal() {
        return None;
    }
    Terminal::with_options(
        CrosstermBackend::new(output),
        ratatui::TerminalOptions {
            viewport: ratatui::Viewport::Inline(height),
        },
    )
    .ok()
}

fn inline_tui_allowed() -> bool {
    if env::var_os("PRODEX_FORCE_TUI").is_some() {
        return true;
    }
    env::var_os("CODEX_CI").is_none()
        && env::var("PRODEX_TUI_STRICT")
            .map(|value| {
                !runtime_ci_truth_token(value.trim())
                    .expect("runtime CI truth classifier should accept Rust strings")
            })
            .unwrap_or(true)
}

thread_local! {
    static LAUNCH_STATUS_TUI: RefCell<LaunchStatusTui> = RefCell::new(LaunchStatusTui::default());
}

#[derive(Default)]
struct LaunchStatusTui {
    terminal: Option<Terminal<CrosstermBackend<io::Stderr>>>,
    disabled: bool,
}

impl LaunchStatusTui {
    fn render(&mut self, message: &str) -> Result<()> {
        if self.disabled {
            anyhow::bail!("launch status TUI disabled");
        }
        if self.terminal.is_none() {
            self.terminal = try_inline_terminal(io::stderr(), 3);
        }
        let Some(terminal) = self.terminal.as_mut() else {
            self.disabled = true;
            anyhow::bail!("stderr is not an inline-capable terminal");
        };
        if let Err(error) = terminal_ui::draw_status_panel_terminal(
            terminal,
            "Prodex Launch",
            "preflight",
            "Status",
            message,
        ) {
            self.disabled = true;
            return Err(error);
        }
        Ok(())
    }
}
