use super::session_selector::{full_codex_session_id, session_id_candidates};
use super::{SESSION_STORE_FILE_MAX_BYTES, repair_transaction::same_named_file};
use anyhow::{Context, Result, bail};
use std::fs;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;

const COMPRESSED_SESSION_SUFFIX: &str = ".jsonl.zst";
const MAX_COMPRESSED_SESSION_NAME_BYTES: usize = 1_048_576;
const MAX_PROMPT_ROLLOUT_NAME_BYTES: usize = 4_096;

/// Classify a bounded rollout filename for session prompt delivery.
pub fn is_prompt_rollout_file_name(name: &str, allow_compressed: bool) -> bool {
    prompt_rollout_stem(name, allow_compressed).is_some()
}

/// Return the unique legacy thread ID from a plain or compressed rollout filename.
pub fn prompt_rollout_thread_id(name: &str) -> Option<&str> {
    let stem = prompt_rollout_stem(name, true)?;
    let mut ids = session_id_candidates(stem).filter_map(full_codex_session_id);
    let first = ids.next()?;
    ids.next().is_none().then_some(first)
}

fn prompt_rollout_stem(name: &str, allow_compressed: bool) -> Option<&str> {
    if name.len() > MAX_PROMPT_ROLLOUT_NAME_BYTES || !name.starts_with("rollout-") {
        return None;
    }
    if allow_compressed && let Some(stem) = name.strip_suffix(COMPRESSED_SESSION_SUFFIX) {
        return Some(stem);
    }
    name.strip_suffix(".jsonl")
}

pub(super) fn read_session_file_to_string(path: &Path) -> Result<String> {
    let file = open_session_regular_file(path)?;
    let compressed = is_compressed_session_file(path);
    if !compressed && file.metadata()?.len() > SESSION_STORE_FILE_MAX_BYTES {
        bail!(
            "session {} exceeds safe size limit ({} bytes)",
            path.display(),
            SESSION_STORE_FILE_MAX_BYTES
        );
    }
    let mut input: Box<dyn Read> = if compressed {
        Box::new(zstd::stream::read::Decoder::new(file)?)
    } else {
        Box::new(file)
    };
    let mut bytes = Vec::new();
    input
        .by_ref()
        .take(SESSION_STORE_FILE_MAX_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .with_context(|| format!("failed to read session {}", path.display()))?;
    if bytes.len() as u64 > SESSION_STORE_FILE_MAX_BYTES {
        bail!(
            "session {} exceeds safe size limit ({} bytes)",
            path.display(),
            SESSION_STORE_FILE_MAX_BYTES
        );
    }
    String::from_utf8(bytes).with_context(|| format!("failed to decode session {}", path.display()))
}

pub(super) fn visit_session_lines(path: &Path, visit: impl FnMut(&str) -> bool) -> Result<()> {
    visit_session_lines_limited(path, SESSION_STORE_FILE_MAX_BYTES, visit)
}

pub(super) fn visit_session_lines_limited(
    path: &Path,
    max_line_bytes: u64,
    visit: impl FnMut(&str) -> bool,
) -> Result<()> {
    let file = open_session_regular_file(path)?;
    visit_open_session_lines_limited(path, file, max_line_bytes, visit)
}

pub(super) fn visit_open_session_lines_limited(
    path: &Path,
    file: fs::File,
    max_line_bytes: u64,
    mut visit: impl FnMut(&str) -> bool,
) -> Result<()> {
    let input: Box<dyn Read> = if is_compressed_session_file(path) {
        Box::new(zstd::stream::read::Decoder::new(file)?)
    } else {
        Box::new(file)
    };
    let mut reader = BufReader::new(input);
    let mut line = String::new();
    loop {
        line.clear();
        let read = (&mut reader)
            .take(max_line_bytes.saturating_add(1))
            .read_line(&mut line)
            .with_context(|| format!("failed to read session {}", path.display()))?;
        if read == 0 {
            break;
        }
        if read as u64 > max_line_bytes {
            bail!(
                "session line {} exceeds safe size limit ({} bytes)",
                path.display(),
                max_line_bytes
            );
        }
        if !visit(&line) {
            break;
        }
    }
    Ok(())
}

/// Returns the decoded byte length of a session file.
///
/// Plain JSONL uses the validated open file's metadata: a recovery cursor must
/// not load or reject the historical document just because it is large.
/// Compressed rollouts retain bounded decoding and use decoded offsets, so
/// markers before and after a child attempt share one coordinate system.
pub fn session_file_logical_len(path: &Path) -> Result<u64> {
    if !is_compressed_session_file(path) {
        return Ok(open_session_regular_file(path)?.metadata()?.len());
    }
    Ok(read_session_file_to_string(path)?.len() as u64)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
/// Result of scanning newline-complete session records.
pub struct SessionFileScan {
    /// Whether the visitor accepted a complete record.
    pub matched: bool,
    /// Decoded byte offset immediately after the last complete record read.
    pub complete_offset: u64,
}

/// Scans complete decoded session lines after a decoded byte offset.
pub fn session_file_scan_since(
    path: &Path,
    offset: u64,
    visit: impl FnMut(&str) -> bool,
) -> Result<SessionFileScan> {
    let file = open_session_regular_file(path)?;
    if !is_compressed_session_file(path) {
        let file_len = file.metadata()?.len();
        let start = offset.min(file_len);
        if file_len.saturating_sub(start) > SESSION_STORE_FILE_MAX_BYTES {
            bail!(
                "session tail {} exceeds safe size limit ({} bytes)",
                path.display(),
                SESSION_STORE_FILE_MAX_BYTES
            );
        }
        let mut file = file;
        file.seek(SeekFrom::Start(start))?;
        let mut reader = BufReader::new(file);
        return visit_session_lines_from_reader(path, &mut reader, start, start, visit);
    }

    if offset > SESSION_STORE_FILE_MAX_BYTES {
        bail!(
            "session {} offset exceeds safe size limit ({} bytes)",
            path.display(),
            SESSION_STORE_FILE_MAX_BYTES
        );
    }
    let mut decoder = zstd::stream::read::Decoder::new(file)?;
    {
        let mut remaining = offset;
        let mut discarded = [0_u8; 8 * 1024];
        while remaining > 0 {
            let chunk_len = remaining.min(discarded.len() as u64) as usize;
            let read = decoder.read(&mut discarded[..chunk_len])?;
            if read == 0 {
                return Ok(SessionFileScan {
                    matched: false,
                    complete_offset: offset.saturating_sub(remaining),
                });
            }
            remaining = remaining.saturating_sub(read as u64);
        }
    }

    let mut reader = BufReader::new(decoder);
    visit_session_lines_from_reader(path, &mut reader, offset, offset, visit)
}

/// Returns whether a predicate matched a decoded complete session line after an offset.
pub fn session_file_has_line_since(
    path: &Path,
    offset: u64,
    visit: impl FnMut(&str) -> bool,
) -> Result<bool> {
    Ok(session_file_scan_since(path, offset, visit)?.matched)
}

fn visit_session_lines_from_reader<R: Read>(
    path: &Path,
    reader: &mut BufReader<R>,
    mut decoded_bytes: u64,
    scan_start: u64,
    mut visit: impl FnMut(&str) -> bool,
) -> Result<SessionFileScan> {
    let mut line = String::new();
    loop {
        line.clear();
        let read = reader
            .read_line(&mut line)
            .with_context(|| format!("failed to read session {}", path.display()))?;
        if read == 0 {
            return Ok(SessionFileScan {
                matched: false,
                complete_offset: decoded_bytes,
            });
        }
        decoded_bytes = decoded_bytes.saturating_add(read as u64);
        if decoded_bytes.saturating_sub(scan_start) > SESSION_STORE_FILE_MAX_BYTES {
            bail!(
                "session exceeds safe size limit ({} bytes)",
                SESSION_STORE_FILE_MAX_BYTES
            );
        }
        if !line.ends_with('\n') {
            return Ok(SessionFileScan {
                matched: false,
                complete_offset: decoded_bytes.saturating_sub(read as u64),
            });
        }
        if visit(&line) {
            return Ok(SessionFileScan {
                matched: true,
                complete_offset: decoded_bytes,
            });
        }
    }
}

pub(super) fn session_metadata_file_stem(name: &str) -> Option<&str> {
    name.strip_suffix(COMPRESSED_SESSION_SUFFIX)
        .or_else(|| name.strip_suffix(".jsonl"))
        .or_else(|| name.strip_suffix(".json"))
}

pub(super) fn is_compressed_session_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| {
            name.len() <= MAX_COMPRESSED_SESSION_NAME_BYTES
                && name.ends_with(COMPRESSED_SESSION_SUFFIX)
        })
}

pub(super) fn open_session_regular_file(path: &Path) -> Result<fs::File> {
    let metadata = fs::symlink_metadata(path)
        .with_context(|| format!("failed to inspect session {}", path.display()))?;
    if metadata.file_type().is_symlink() {
        bail!(
            "refusing to read session through symlink {}",
            path.display()
        );
    }
    if !metadata.file_type().is_file() {
        bail!("session path {} is not a file", path.display());
    }
    let file = fs::File::open(path)
        .with_context(|| format!("failed to read session {}", path.display()))?;
    if !same_named_file(path, &file)? {
        bail!("session path changed while opening {}", path.display());
    }
    Ok(file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn prompt_rollout_name_preserves_suffix_and_unique_thread_boundaries() {
        let thread = "01900000-0000-7000-8000-000000000901";
        let plain = format!("rollout-雪--{thread}-memo.jsonl");
        let compressed = format!("rollout-{thread}.jsonl.zst");
        let duplicate = format!("rollout-{thread}-{thread}.jsonl");
        assert_eq!(prompt_rollout_thread_id(&plain), Some(thread));
        assert_eq!(prompt_rollout_thread_id(&compressed), Some(thread));
        assert_eq!(prompt_rollout_thread_id(&duplicate), None);
        assert_eq!(prompt_rollout_thread_id("rollout-.jsonl"), None);
        assert!(is_prompt_rollout_file_name(&plain, false));
        assert!(is_prompt_rollout_file_name(&duplicate, false));
        assert!(is_prompt_rollout_file_name(&compressed, true));
        assert!(!is_prompt_rollout_file_name(&compressed, false));
        assert!(!is_prompt_rollout_file_name("Rollout-example.jsonl", true));

        let bounded = format!("rollout-{}.jsonl", "x".repeat(4_082));
        assert!(is_prompt_rollout_file_name(&bounded, false));
        let oversized = format!("rollout-{}.jsonl", "x".repeat(4_083));
        assert!(!is_prompt_rollout_file_name(&oversized, false));
    }

    #[test]
    fn session_compression_classifier_preserves_suffix_and_opaque_names() {
        assert!(is_compressed_session_file(Path::new(
            "/tmp/rollout-1.jsonl.zst"
        )));
        assert!(!is_compressed_session_file(Path::new(
            "/tmp/rollout-1.jsonl"
        )));
        assert!(!is_compressed_session_file(Path::new(
            "/tmp/rollout-1.jsonl.zst.bak"
        )));
        assert!(!is_compressed_session_file(Path::new(
            "/tmp/ROLLout.JSONL.ZST"
        )));
        let oversized_name = "a".repeat(MAX_COMPRESSED_SESSION_NAME_BYTES) + ".jsonl.zst";
        assert!(!is_compressed_session_file(Path::new(&oversized_name)));
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt;
            assert!(!is_compressed_session_file(Path::new(
                std::ffi::OsStr::from_bytes(b"/tmp/name-\xff.jsonl.zst",)
            )));
        }
    }

    #[test]
    fn decoded_scan_checks_oversized_partial_frames_and_saturates_offsets() {
        let path = Path::new("/home/test-user/session.jsonl");
        let oversized_line = vec![b'a'; SESSION_STORE_FILE_MAX_BYTES as usize + 1];
        let mut reader = BufReader::new(oversized_line.as_slice());
        let error = visit_session_lines_from_reader(path, &mut reader, 0, 0, |_| {
            panic!("an oversized record must not reach the visitor")
        })
        .unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("session exceeds safe size limit ({SESSION_STORE_FILE_MAX_BYTES} bytes)")
        );

        let partial = b"partial";
        let mut reader = BufReader::new(partial.as_slice());
        let scan = visit_session_lines_from_reader(path, &mut reader, u64::MAX, u64::MAX, |_| {
            panic!("an incomplete record must not reach the visitor")
        })
        .unwrap();
        assert_eq!(
            scan,
            SessionFileScan {
                matched: false,
                complete_offset: u64::MAX - partial.len() as u64,
            }
        );
    }

    #[test]
    fn compressed_rollout_is_read_as_jsonl() {
        let root = std::env::temp_dir().join(format!(
            "prodex-session-file-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("rollout-00000000-0000-0000-0000-000000000001.jsonl.zst");
        fs::write(
            &path,
            zstd::stream::encode_all(&b"{\"id\":1}\n"[..], 3).unwrap(),
        )
        .unwrap();
        assert_eq!(read_session_file_to_string(&path).unwrap(), "{\"id\":1}\n");
        let mut lines = Vec::new();
        visit_session_lines(&path, |line| {
            lines.push(line.to_string());
            true
        })
        .unwrap();
        assert_eq!(lines, ["{\"id\":1}\n"]);
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn compressed_rollout_metadata_repair_preserves_compression() {
        let root = std::env::temp_dir().join(format!(
            "prodex-session-repair-zst-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dir = root.join("sessions/2026/08/19");
        fs::create_dir_all(&dir).unwrap();
        let id = "01900000-0000-7000-8000-000000000001";
        let path = dir.join(format!("rollout-{id}.jsonl.zst"));
        let contents = format!(
            "{{\"type\":\"event\"}}\n{{\"type\":\"session_meta\",\"payload\":{{\"id\":\"{id}\"}}}}\n"
        );
        fs::write(
            &path,
            zstd::stream::encode_all(contents.as_bytes(), 3).unwrap(),
        )
        .unwrap();
        assert_eq!(
            crate::repair_resume_session_metadata_prefix(&root, id).unwrap(),
            Some(path)
        );
        let repaired =
            read_session_file_to_string(&dir.join(format!("rollout-{id}.jsonl.zst"))).unwrap();
        let first_line = repaired.lines().next().unwrap();
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(first_line).unwrap()["type"],
            "session_meta"
        );
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn compressed_rollout_line_scan_uses_decoded_offsets() {
        let root = std::env::temp_dir().join(format!(
            "prodex-session-file-scan-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("rollout-00000000-0000-0000-0000-000000000001.jsonl.zst");
        let before = b"{\"type\":\"session_meta\"}\n";
        let after = b"{\"type\":\"usage_limit_reached\"}\n";
        let mut contents = before.to_vec();
        contents.extend_from_slice(after);
        fs::write(
            &path,
            zstd::stream::encode_all(contents.as_slice(), 3).unwrap(),
        )
        .unwrap();

        assert_eq!(
            session_file_logical_len(&path).unwrap(),
            contents.len() as u64
        );
        assert!(
            session_file_has_line_since(&path, before.len() as u64, |line| {
                line.contains("usage_limit_reached")
            })
            .unwrap()
        );
        assert!(!session_file_has_line_since(&path, contents.len() as u64, |_| true).unwrap());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn line_scan_keeps_cursor_before_an_incomplete_record() {
        let root = std::env::temp_dir().join(format!(
            "prodex-session-file-partial-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("rollout-00000000-0000-0000-0000-000000000001.jsonl");
        fs::write(&path, b"{\"type\":\"session_meta\"}\n{\"type\":\"error\"").unwrap();
        let first = session_file_scan_since(&path, 0, |line| line.contains("error")).unwrap();
        assert!(!first.matched);
        assert_eq!(
            first.complete_offset,
            b"{\"type\":\"session_meta\"}\n".len() as u64
        );

        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        use std::io::Write as _;
        file.write_all(b"}\n").unwrap();
        let second =
            session_file_scan_since(&path, first.complete_offset, |line| line.contains("error"))
                .unwrap();
        assert!(second.matched);
        assert_eq!(second.complete_offset, fs::metadata(&path).unwrap().len());
        let _ = fs::remove_dir_all(root);
    }

    #[test]
    fn line_scan_tails_a_large_sparse_rollout_without_reading_history() {
        let root = std::env::temp_dir().join(format!(
            "prodex-session-file-large-tail-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&root).unwrap();
        let path = root.join("rollout-00000000-0000-0000-0000-000000000001.jsonl");
        let offset = SESSION_STORE_FILE_MAX_BYTES + 1;
        let file = fs::File::create(&path).unwrap();
        file.set_len(offset).unwrap();
        drop(file);
        // Recovery must obtain this cursor through the production length API,
        // not inject a known offset that bypasses the large-file failure.
        assert_eq!(session_file_logical_len(&path).unwrap(), offset);
        assert!(
            read_session_file_to_string(&path).is_err(),
            "obtaining a cursor must not relax whole-document allocation limits"
        );
        let observed_offset = session_file_logical_len(&path).unwrap();
        let mut file = fs::OpenOptions::new().append(true).open(&path).unwrap();
        use std::io::Write as _;
        file.write_all(b"{\"type\":\"error\"}\n").unwrap();

        let scan =
            session_file_scan_since(&path, observed_offset, |line| line.contains("error")).unwrap();
        assert!(scan.matched);
        assert_eq!(scan.complete_offset, fs::metadata(&path).unwrap().len());
        let _ = fs::remove_dir_all(root);
    }
}
