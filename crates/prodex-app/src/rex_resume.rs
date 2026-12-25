//! OSC 7577 records belong to the Prodex process across Codex relaunches.
use base64::{Engine, engine::general_purpose::STANDARD};
use prodex_runtime_launch::{ChildProcessPlan, RuntimeLaunchRequest};
use sha2::{Digest, Sha256};
use std::ffi::OsString;
use std::io::{self, IsTerminal, Read, Write};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use uuid::Uuid;

fn valid_token(token: &str) -> bool {
    (22..=64).contains(&token.len())
        && token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn terminal_token() -> Option<String> {
    std::env::var("OSC7577_TOKEN").ok().filter(|token| {
        valid_token(token)
            && io::stdin().is_terminal()
            && io::stderr().is_terminal()
            && io::stdout().is_terminal()
    })
}

pub(crate) fn eligible(args: &[OsString]) -> bool {
    terminal_token().is_some() && is_session(args)
}

fn is_session(args: &[OsString]) -> bool {
    !prodex_runtime_launch::is_codex_exec_invocation(args)
        && !prodex_runtime_launch::is_review_invocation(args)
        && !prodex_runtime_launch::codex_cloud_requested(args)
        && !args.iter().any(|arg| arg == "--ephemeral")
}

fn frame(token: &str, pid: u32, time: u64, fields: &str) -> String {
    let body = format!("pid={pid}:time={time}:{fields}");
    let mac = Sha256::new()
        .chain_update(&body)
        .chain_update(b":")
        .chain_update(token)
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<String>();
    format!("\x1b]7577;{body}:mac={mac}\x1b\\")
}

fn send(token: &str, fields: &str) -> bool {
    let Ok(now) = SystemTime::now().duration_since(UNIX_EPOCH) else {
        return false;
    };
    let report = frame(token, std::process::id(), now.as_secs(), fields);
    let mut terminal = io::stderr().lock();
    report.len() <= 2048
        && terminal
            .write_all(report.as_bytes())
            .and_then(|_| terminal.flush())
            .is_ok()
}

pub(crate) struct Reporter {
    token: String,
    marker: PathBuf,
    initial: Option<Uuid>,
    last: Option<Uuid>,
    args: Vec<String>,
    cwd: String,
}

impl Reporter {
    pub(crate) fn new(
        marker: &std::path::Path,
        child: &ChildProcessPlan,
        request: &RuntimeLaunchRequest<'_>,
    ) -> Option<Self> {
        let token = terminal_token()?;
        if !child.reset_terminal_keyboard_enhancement
            || request.base_url.is_some()
            || request.external_provider_api_key.is_some()
            || !is_session(&child.args)
        {
            return None;
        }
        let cwd = std::env::current_dir().ok()?;
        let cwd = cwd.to_str().filter(|s| !s.contains(char::is_control))?;
        // Re-enter through normal approval checks even after Super. Never
        // replay a prompt, transient socket, config override or bypass flag.
        let mut args = vec!["prodex".to_owned(), "run".to_owned()];
        if let Some(profile) = request.profile {
            prodex_profile_identity::validate_profile_name(profile).ok()?;
            args.push(format!("--profile={profile}"));
        }
        if !request.allow_auto_rotate {
            args.push("--no-auto-rotate".into());
        }
        args.push("resume".into());
        Some(Self {
            token,
            marker: marker.to_owned(),
            args,
            cwd: STANDARD.encode(cwd),
            initial: prodex_runtime_launch::codex_resume_session_id(&child.args)
                .and_then(|s| Uuid::parse_str(s).ok()),
            last: None,
        })
    }

    pub(crate) fn poll(&mut self) {
        self.update(&mut send);
    }

    fn update(&mut self, emit: &mut impl FnMut(&str, &str) -> bool) {
        // Only the launch-owned hook can replace the original selector.
        let id = match std::fs::File::open(&self.marker) {
            Ok(file) => {
                self.initial = None;
                let mut raw = String::new();
                file.take(128)
                    .read_to_string(&mut raw)
                    .ok()
                    .and_then(|_| Uuid::parse_str(raw.trim()).ok())
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => self.initial,
            Err(_) => return,
        };
        if self.last == id {
            return;
        }
        if let Some(id) = id {
            let argv = self
                .args
                .iter()
                .map(|s| STANDARD.encode(s))
                .collect::<Vec<_>>()
                .join(",");
            if emit(
                &self.token,
                &format!(
                    "argv={argv},{}:cwd={}",
                    STANDARD.encode(id.to_string()),
                    self.cwd
                ),
            ) {
                self.last = Some(id);
                return;
            }
        }
        if self.last.is_some() && emit(&self.token, "clear=1") {
            self.last = None;
        }
    }

    pub(crate) fn clear(self) {
        // Never clear on Drop: hangup and termination are restore events.
        if io::stderr().is_terminal() {
            send(&self.token, "clear=1");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signed_clear_matches_protocol_example() {
        let token = "dummy-token-replace-me";
        assert!(valid_token(token));
        assert!(!valid_token("too-short"));
        assert!(!valid_token(&"a".repeat(65)));
        assert!(!valid_token(&format!("{token}:")));
        assert_eq!(
            frame(token, 74877, 1795543200, "clear=1"),
            "\x1b]7577;pid=74877:time=1795543200:clear=1:mac=c30603369f98fef581a4098be889175b0c74f0641e49f8b25f4326cb38f97c93\x1b\\"
        );
    }

    #[test]
    fn original_resume_remains_until_marker_replaces_it() {
        let dir = crate::TestTempDir::new("rex-resume");
        let marker = dir.path().join("session.id");
        let mut reporter = Reporter {
            token: "dummy-token-replace-me".into(),
            marker: marker.clone(),
            initial: Some(Uuid::from_u128(1)),
            last: None,
            args: vec!["prodex".into(), "run".into(), "resume".into()],
            cwd: STANDARD.encode("/workspace"),
        };
        let mut reports = Vec::new();
        let mut emit = |_: &str, fields: &str| {
            reports.push(fields.to_owned());
            true
        };
        reporter.update(&mut emit);
        reporter.update(&mut emit);
        std::fs::write(&marker, Uuid::from_u128(2).to_string()).unwrap();
        reporter.update(&mut emit);
        reporter.update(&mut emit);
        std::fs::write(&marker, "invalid").unwrap();
        reporter.update(&mut emit);
        std::fs::remove_file(marker).unwrap();
        reporter.update(&mut emit);
        assert_eq!(reports.len(), 3);
        assert!(reports[0].contains(&STANDARD.encode(Uuid::from_u128(1).to_string())));
        assert!(reports[1].contains(&STANDARD.encode(Uuid::from_u128(2).to_string())));
        assert_eq!(reports[2], "clear=1");
    }
}
