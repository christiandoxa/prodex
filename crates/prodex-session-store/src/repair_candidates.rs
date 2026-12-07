use super::*;

pub(super) fn oversized_session_already_repaired(path: &Path, selector: &str) -> Result<bool> {
    if fs::symlink_metadata(path)
        .with_context(|| format!("failed to inspect session {}", path.display()))?
        .len()
        <= SESSION_STORE_FILE_MAX_BYTES
    {
        return Ok(false);
    }
    native_metadata_prefix_matches(path, selector)
}

fn native_metadata_prefix_matches(path: &Path, selector: &str) -> Result<bool> {
    let mut first_line_is_matching_codex_metadata = false;
    visit_session_lines(path, |line| {
        if line.trim().is_empty() {
            return true;
        }
        let metadata = report::session_line_metadata(line);
        first_line_is_matching_codex_metadata = metadata.starts_resume_metadata()
            && metadata
                .resume_id
                .is_some_and(|id| session_id_matches_selector(&id, selector, false))
            && session_meta::line_starts_codex_rollout_metadata(line);
        false
    })?;
    Ok(first_line_is_matching_codex_metadata)
}

pub(super) fn collect_repair_candidates(
    candidates: &[SessionRepairCandidate],
    selector: &str,
    kind: SessionRepairMatchKind,
) -> Result<Vec<SessionRepairCandidate>> {
    let exact = kind == SessionRepairMatchKind::Exact;
    let skip_unreadable = exact && full_codex_session_id(selector).is_some();
    let mut matching = Vec::new();
    for candidate in candidates {
        if candidate.state_db_match_kind == Some(kind) {
            matching.push(candidate.clone());
            continue;
        }
        let matches = match session_file_matches_selector(&candidate.path, selector, exact) {
            Ok(matches) => matches,
            Err(_) if skip_unreadable => false,
            Err(error) => return Err(error),
        };
        if matches {
            matching.push(SessionRepairCandidate {
                path: candidate.path.clone(),
                state_db_match_kind: None,
                resolved_session_id: None,
            });
        }
    }
    Ok(matching)
}

pub(super) fn repair_session_candidate(
    shared_codex_root: &Path,
    candidate: &SessionRepairCandidate,
    selector: &str,
) -> Result<bool> {
    let repair_selector = candidate.resolved_session_id.as_deref().unwrap_or(selector);
    // Startup owns the metadata prefix, not a second replay of all native history.
    // This also handles a small compressed file with a multi-GiB decoded transcript.
    let repaired = if native_metadata_prefix_matches(&candidate.path, repair_selector)? {
        false
    } else {
        repair_session_file_metadata_prefix(shared_codex_root, &candidate.path, repair_selector)?
    };
    let _ = repair_state_db_rollout_path(shared_codex_root, &candidate.path)?;
    Ok(repaired)
}
