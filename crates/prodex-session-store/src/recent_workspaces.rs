use anyhow::Result;
use std::cmp::Reverse;
use std::collections::HashSet;
use std::path::{Path, PathBuf};

use super::{
    SessionReport, apply_session_json_line, collect_session_paths, file_modified_epoch,
    read_json_session_report, session_line_starts_resume_metadata, visit_session_lines,
};

#[derive(Debug)]
struct RecentWorkspaceCandidate {
    workspace: String,
    modified_epoch: i64,
    absolute: bool,
}

pub fn collect_recent_session_workspaces(
    shared_codex_root: &Path,
    max_workspaces: usize,
) -> Result<Vec<PathBuf>> {
    if max_workspaces == 0 {
        return Ok(Vec::new());
    }

    let mut candidates = collect_recent_workspace_candidates(shared_codex_root)?;
    Ok(select_recent_workspace_candidates(
        &mut candidates,
        max_workspaces,
    ))
}

fn select_recent_workspace_candidates(
    candidates: &mut [RecentWorkspaceCandidate],
    max_workspaces: usize,
) -> Vec<PathBuf> {
    // Stable sorting preserves the discovery order of equal timestamps.
    candidates.sort_by_key(|candidate| Reverse(candidate.modified_epoch));
    let mut seen = HashSet::new();
    candidates
        .iter()
        .filter(|candidate| candidate.absolute && seen.insert(candidate.workspace.as_str()))
        .take(max_workspaces)
        .map(|candidate| PathBuf::from(&candidate.workspace))
        .collect()
}

fn collect_recent_workspace_candidates(
    shared_codex_root: &Path,
) -> Result<Vec<RecentWorkspaceCandidate>> {
    let mut candidates = Vec::new();
    for path in collect_session_paths(shared_codex_root, None)? {
        let Ok(Some(workspace)) = session_cwd_from_path(&path) else {
            continue;
        };
        let absolute = workspace.is_absolute();
        let Some(workspace) = workspace.to_str() else {
            continue;
        };
        candidates.push(RecentWorkspaceCandidate {
            workspace: workspace.to_owned(),
            modified_epoch: file_modified_epoch(&path).unwrap_or(0),
            absolute,
        });
    }
    Ok(candidates)
}

/// Finds a valid exact rollout path without changing the session file.
pub fn session_cwd_from_path(path: &Path) -> Result<Option<PathBuf>> {
    let mut report = SessionReport::from_path(path, file_modified_epoch(path).unwrap_or(0));
    if path.extension().and_then(|extension| extension.to_str()) == Some("json") {
        if !read_json_session_report(path, &mut report)? {
            return Ok(None);
        }
        return Ok(report.cwd.map(PathBuf::from));
    }

    let mut saw_resume_metadata = false;
    visit_session_lines(path, |line| {
        if line.trim().is_empty() {
            return true;
        }
        if !session_line_starts_resume_metadata(line) {
            return false;
        }
        apply_session_json_line(&mut report, line);
        saw_resume_metadata = true;
        false
    })?;
    if !saw_resume_metadata {
        return Ok(None);
    }
    Ok(report.cwd.map(PathBuf::from))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recent_workspaces_preserve_timestamp_ties_and_exact_path_spelling() {
        let mut candidates = [
            ("/home/test-user/a", 10, true),
            ("/home/test-user/b", 30, true),
            ("/home/test-user/a", 20, true),
            ("relative", 40, false),
            ("/home/test-user/a/.", 20, true),
            ("/home/test-user/c", 20, true),
        ]
        .map(
            |(workspace, modified_epoch, absolute)| RecentWorkspaceCandidate {
                workspace: workspace.to_owned(),
                modified_epoch,
                absolute,
            },
        );

        let selected = select_recent_workspace_candidates(&mut candidates, 3);
        assert_eq!(
            selected
                .iter()
                .map(|path| path.to_str().unwrap())
                .collect::<Vec<_>>(),
            [
                "/home/test-user/b",
                "/home/test-user/a",
                "/home/test-user/a/."
            ]
        );
    }
}
