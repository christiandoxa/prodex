//! Post-child terminal output and launch-owned session identity acquisition.
use crate::RuntimeLaunchPlan;
use std::io::{self, IsTerminal, Read, Write};
use uuid::Uuid;

pub(crate) fn print_saved_session_guidance(plan: &RuntimeLaunchPlan) {
    if plan.companion.is_none()
        || !plan.child.reset_terminal_keyboard_enhancement
        || !io::stdin().is_terminal()
        || !io::stdout().is_terminal()
        || !io::stderr().is_terminal()
    {
        return;
    }
    let session_id = saved_session_id(plan);
    // The child has exited and terminal modes are restored. Do not create a
    // Ratatui inline viewport: its blank diff buffer overwrites native output
    // while leaving old glyphs in every unwritten space. CRLF text is appended
    // intact, with no cursor query/movement, width truncation or screen clear.
    let _ = io::stdout().lock().flush();
    let _ = write_saved_session_guidance(&mut io::stderr().lock(), session_id);
}

fn saved_session_id(plan: &RuntimeLaunchPlan) -> Option<Uuid> {
    // The hook's root identity is authoritative, including /new or /resume
    // inside this TUI. Never choose another terminal's newest session file.
    if let Some(path) = plan.saved_session_marker.as_ref()
        && let Ok(file) = std::fs::File::open(path)
    {
        let mut raw = String::new();
        if file.take(128).read_to_string(&mut raw).is_ok()
            && let Ok(id) = Uuid::parse_str(raw.trim())
        {
            return resumable_root_id(&plan.child.codex_home, id);
        }
    }
    prodex_runtime_launch::codex_resume_session_id(&plan.child.args)
        .and_then(|id| Uuid::parse_str(id).ok())
        .and_then(|id| resumable_root_id(&plan.child.codex_home, id))
}

fn resumable_root_id(home: &std::path::Path, id: Uuid) -> Option<Uuid> {
    // Old markers may contain a child. Never print a known broken parent chain.
    match prodex_session_store::resolve_session_root(home, &id.to_string()) {
        Ok(Some(root)) => Uuid::parse_str(&root.id).ok(),
        Ok(None) => Some(id),
        Err(_) => None,
    }
}

pub(super) fn write_saved_session_guidance(
    writer: &mut impl Write,
    session_id: Option<Uuid>,
) -> io::Result<()> {
    writer.write_all(b"\r\nProdex saved session\r\n")?;
    if let Some(id) = session_id {
        write!(writer, "Session ID: {id}\r\nResume: prodex s {id}\r\n")?;
    } else {
        writer.write_all(
            b"Session ID was not reported by this launch.\r\nResume: prodex s resume\r\n",
        )?;
    }
    writer.write_all(
        concat!(
            "The temporary app-server has stopped; its socket is closed.\r\n",
            "Saved conversation and attachments remain available.\r\n",
            "Do not reuse the temporary codex --remote socket.\r\n",
            "Paused goals stay paused until /goal resume.\r\n",
        )
        .as_bytes(),
    )?;
    writer.flush()
}

#[cfg(test)]
#[path = "child_process_saved_session_tests.rs"]
mod tests;
