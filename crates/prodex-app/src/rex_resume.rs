//! OSC 7577 records belong to the Prodex process across Codex relaunches.
use base64::{Engine, engine::general_purpose::STANDARD};
use prodex_runtime_launch::{RuntimeLaunchPlan, RuntimeLaunchRequest, codex_tui_workspace};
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
    terminal_token().is_some() && workspace(args).is_some()
}

fn workspace(args: &[OsString]) -> Option<PathBuf> {
    let cwd = codex_tui_workspace(args, &std::env::current_dir().ok()?)?;
    (cwd.is_absolute() && !cwd.to_str()?.contains(char::is_control)).then_some(cwd)
}

/// The hook publishes a single UUID atomically. Distinguish a missing
/// marker at startup from a malformed replacement of a known session.
pub(crate) fn read_session_marker(path: &std::path::Path) -> io::Result<Option<Uuid>> {
    let mut raw = String::new();
    std::fs::File::open(path)?
        .take(128)
        .read_to_string(&mut raw)?;
    Ok(Uuid::parse_str(raw.trim()).ok())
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

const RESTORE_PERMISSIONS: [&str; 2] =
    ["--ask-for-approval=on-request", "--sandbox=workspace-write"];

pub(crate) struct RestoreOptions {
    reset_full_access: bool,
    allow_auto_rotate: bool,
    no_proxy: bool,
}

impl RestoreOptions {
    pub(crate) fn from_request(
        request: &RuntimeLaunchRequest<'_>,
        args: &[OsString],
    ) -> Option<Self> {
        // The restore command uses run, which cannot re-enable Super's redaction.
        if request.base_url.is_some()
            || request.external_provider_api_key.is_some()
            || request.presidio_redaction_enabled
        {
            return None;
        }
        // Super's bypass flag moves into the temporary server config during planning.
        // Preserve the reset across another restart before the first resumed turn.
        let flags = args.split(|arg| arg == "--").next().unwrap_or_default();
        let reset_full_access = flags
            .iter()
            .any(|arg| arg == "--dangerously-bypass-approvals-and-sandbox" || arg == "--yolo")
            || flags.windows(2).any(|pair| pair == RESTORE_PERMISSIONS);
        Some(Self {
            reset_full_access,
            allow_auto_rotate: request.allow_auto_rotate,
            no_proxy: request.upstream_no_proxy,
        })
    }
}

pub(crate) struct Reporter {
    token: String,
    marker: PathBuf,
    initial: Option<Uuid>,
    last: Option<Uuid>,
    #[cfg(unix)]
    continued: Option<signal_hook::iterator::Signals>,
    argv: String,
    cwd: String,
}

impl Reporter {
    pub(crate) fn new(
        plan: &RuntimeLaunchPlan,
        profile: Option<&str>,
        options: RestoreOptions,
    ) -> Option<Self> {
        let marker = plan.saved_session_marker.clone()?;
        let token = terminal_token()?;
        let cwd = workspace(&plan.child.args)?;
        // Re-enter through normal approval checks even after Super. Never
        // replay a prompt, transient socket, config override or bypass flag.
        let mut args = vec!["prodex".to_owned(), "run".to_owned()];
        if let Some(profile) = profile {
            prodex_profile_identity::validate_profile_name(profile).ok()?;
            args.push(format!("--profile={profile}"));
        }
        if !options.allow_auto_rotate {
            args.push("--no-auto-rotate".into());
        }
        if options.no_proxy {
            args.push("--no-proxy".into());
        }
        // Omitting the bypass flag alone lets Codex inherit YOLO from the saved turn.
        if options.reset_full_access {
            args.extend(RESTORE_PERMISSIONS.map(String::from));
        }
        args.push("resume".into());
        Some(Self {
            token,
            marker,
            argv: args
                .iter()
                .map(|s| STANDARD.encode(s))
                .collect::<Vec<_>>()
                .join(","),
            cwd: STANDARD.encode(cwd.to_str()?),
            initial: prodex_runtime_launch::codex_resume_session_id(&plan.child.args)
                .and_then(|s| Uuid::parse_str(s).ok()),
            last: None,
            #[cfg(unix)]
            continued: signal_hook::iterator::Signals::new([libc::SIGCONT]).ok(),
        })
    }

    pub(crate) fn poll(&mut self) {
        self.update(&mut send);
    }

    fn update(&mut self, emit: &mut impl FnMut(&str, &str) -> bool) {
        // Only the launch-owned hook can replace the original selector.
        let id = match read_session_marker(&self.marker) {
            Ok(id) => {
                self.initial = None;
                id
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => self.initial,
            Err(_) => return,
        };
        // A foreground job may have replaced our record while we were stopped.
        #[cfg(unix)]
        let refresh = self
            .continued
            .as_mut()
            .is_some_and(|signals| signals.pending().next().is_some());
        #[cfg(not(unix))]
        let refresh = false;
        if self.last == id && !refresh {
            return;
        }
        if let Some(id) = id {
            let fields = format!(
                "argv={},{}:cwd={}",
                self.argv,
                STANDARD.encode(id.to_string()),
                self.cwd
            );
            if emit(&self.token, &fields) {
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
        if self.last.is_some() && io::stderr().is_terminal() {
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
            #[cfg(unix)]
            continued: None,
            last: None,
            argv: ["prodex", "run", "resume"]
                .map(|arg| STANDARD.encode(arg))
                .join(","),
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
