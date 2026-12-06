use anyhow::{Context, Result};
use prodex_state::AppState;
use std::env;
use std::fs;
use std::path::{Path, PathBuf};

mod provider_identity;
mod recent_workspaces;
mod repair_candidates;
mod repair_plan;
mod repair_transaction;
mod report;
mod resolve_error;
mod resume_metadata;
mod session_file;
mod session_meta;
mod session_root;
mod session_selector;
mod state_db_index;

pub use provider_identity::{ProviderIdentityMigration, migrate_legacy_openai_provider};
pub use recent_workspaces::{collect_recent_session_workspaces, session_cwd_from_path};
pub use report::{
    SessionReport, apply_session_json_line, apply_session_json_lines, apply_session_value,
    first_string_value, format_epoch, is_session_metadata_file, session_id_from_path,
    sort_session_reports, timestamp_label_sort_key, value_at_path,
};
pub use resolve_error::*;
pub use resume_metadata::{collect_resume_launch_reports, resolve_resume_launch_report};
pub use session_root::{SessionResumeTarget, resolve_native_resume_target, resolve_session_root};
pub use session_selector::thread_index_session_id;

use repair_candidates::{
    collect_repair_candidates, oversized_session_already_repaired, repair_session_candidate,
};
use repair_plan::{SessionRepairLine, session_repair_plan};
use repair_transaction::SessionRepairTransaction;
pub use session_file::{
    SessionFileScan, is_prompt_rollout_file_name, prompt_rollout_thread_id,
    session_file_has_line_since, session_file_logical_len, session_file_scan_since,
};
use session_file::{read_session_file_to_string, visit_session_lines};
use session_selector::{
    codex_session_id_from_path, full_codex_session_id, session_id_matches_selector,
    session_line_resume_id_matches, session_line_resume_id_matches_mode,
    session_line_starts_resume_metadata, session_lines_start_resume_metadata,
    session_path_id_matches_selector, session_path_id_matching_selector,
};
use state_db_index::collect_state_db_rollout_paths;
pub use state_db_index::{
    repair_stale_overlay_rollout_path_for_session, repair_stale_overlay_rollout_paths,
    repair_state_db_rollout_path,
};

const SESSIONS_DIR: &str = "sessions";
const ARCHIVED_SESSIONS_DIR: &str = "archived_sessions";
const SESSION_STORE_FILE_MAX_BYTES: u64 = if cfg!(test) {
    64 * 1024
} else {
    64 * 1024 * 1024
};

#[derive(Debug, Clone, Copy, Default)]
pub struct SessionReportFilter<'a> {
    pub current_dir: Option<&'a Path>,
    pub profile: Option<&'a str>,
    pub query: Option<&'a str>,
    pub include_subagents: bool,
}

#[derive(Debug, Clone)]
struct SessionRepairCandidate {
    path: PathBuf,
    state_db_match_kind: Option<SessionRepairMatchKind>,
    resolved_session_id: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum SessionRepairMatchKind {
    Prefix,
    Exact,
}

pub fn collect_session_reports(
    shared_codex_root: &Path,
    current_dir: Option<&Path>,
    state: &AppState,
) -> Result<Vec<SessionReport>> {
    collect_session_reports_with_filter(
        shared_codex_root,
        SessionReportFilter {
            current_dir,
            ..SessionReportFilter::default()
        },
        state,
    )
}

pub fn collect_session_reports_with_filter(
    shared_codex_root: &Path,
    filter: SessionReportFilter<'_>,
    state: &AppState,
) -> Result<Vec<SessionReport>> {
    let mut session_paths = collect_session_paths(shared_codex_root, None)?;
    session_paths.sort();

    let mut reports = Vec::new();
    for path in session_paths {
        let Some(report) = read_session_report(&path, state)? else {
            continue;
        };
        if !session_report_matches_filter(&report, &filter) {
            continue;
        }
        reports.push(report);
    }

    sort_session_reports(&mut reports);
    Ok(reports)
}

pub fn session_report_matches_filter(
    report: &SessionReport,
    filter: &SessionReportFilter<'_>,
) -> bool {
    const MAX_TEXT_BYTES: usize = 1_048_576;

    if filter
        .current_dir
        .is_some_and(|directory| !report.matches_current_dir(directory))
        || (!filter.include_subagents && report.is_subagent())
        || filter
            .profile
            .is_some_and(|profile| report.profile.as_deref() != Some(profile))
        || report
            .profile
            .as_ref()
            .is_some_and(|profile| profile.len() > MAX_TEXT_BYTES)
    {
        return false;
    }

    let Some(query) = filter.query else {
        return true;
    };
    let lowered = query.to_lowercase();
    if lowered.len() > MAX_TEXT_BYTES {
        return false;
    }
    let query = lowered.trim();
    let mut matched = query.is_empty();
    for field in session_report_search_fields(report).into_iter().flatten() {
        let field = field.to_lowercase();
        if field.len() > MAX_TEXT_BYTES {
            return false;
        }
        matched = matched || field.contains(query);
    }
    matched
}

pub fn session_report_matches_query(report: &SessionReport, query: &str) -> bool {
    let query = query.to_lowercase();
    query.is_empty()
        || session_report_search_fields(report)
            .into_iter()
            .flatten()
            .any(|field| field.to_lowercase().contains(&query))
}

fn session_report_search_fields(report: &SessionReport) -> [Option<&str>; 6] {
    [
        Some(report.id.as_str()),
        report.thread_name.as_deref(),
        report.cwd.as_deref(),
        report.profile.as_deref(),
        report.model_provider.as_deref(),
        Some(report.path.as_str()),
    ]
}

pub fn resolve_session_report_by_id<'a>(
    reports: &'a [SessionReport],
    selector: &str,
) -> std::result::Result<&'a SessionReport, SessionResolveError> {
    let selector = selector.trim();
    if selector.is_empty() {
        return Err(SessionResolveError::Missing {
            selector: selector.to_string(),
        });
    }

    let matches = reports
        .iter()
        .filter(|report| session_id_matches_selector(&report.id, selector, false));
    let (exact, prefix): (Vec<_>, Vec<_>) =
        matches.partition(|report| report.id.len() == selector.len());
    let matches = if exact.is_empty() { prefix } else { exact };
    match matches.as_slice() {
        [] => Err(SessionResolveError::Missing {
            selector: selector.to_string(),
        }),
        [report] => Ok(report),
        matches => Err(SessionResolveError::Ambiguous {
            selector: selector.to_string(),
            matches: matches.iter().map(|report| report.id.clone()).collect(),
        }),
    }
}

pub fn resolve_session_report_by_id_in_store(
    shared_codex_root: &Path,
    state: &AppState,
    selector: &str,
) -> std::result::Result<SessionReport, SessionResolveError> {
    let selector = selector.trim();
    if selector.is_empty() {
        return Err(SessionResolveError::Missing {
            selector: selector.to_string(),
        });
    }

    if full_codex_session_id(selector).is_some() {
        let exact_matches =
            resolve_exact_session_reports_by_id_in_store(shared_codex_root, state, selector)?;
        if prodex_debug_resume_repair_enabled() {
            eprintln!(
                "prodex-session-store: resolve exact selector={} matches={}",
                selector,
                exact_matches.len()
            );
        }
        return match exact_matches.len() {
            0 => resolve_session_report_by_id_in_store_slow(shared_codex_root, state, selector),
            1 => Ok(exact_matches
                .into_iter()
                .next()
                .expect("exact match should exist")),
            _ => Err(SessionResolveError::Ambiguous {
                selector: selector.to_string(),
                matches: exact_matches.into_iter().map(|report| report.id).collect(),
            }),
        };
    }

    resolve_session_report_by_id_in_store_slow(shared_codex_root, state, selector)
}

pub fn repair_resume_session_metadata_prefix(
    shared_codex_root: &Path,
    selector: &str,
) -> Result<Option<PathBuf>> {
    let selector = selector.trim();
    if selector.is_empty() {
        return Ok(None);
    }
    let selector_is_full = full_codex_session_id(selector).is_some();

    let session_paths = collect_resume_repair_candidate_paths(shared_codex_root, selector)?;
    if prodex_debug_resume_repair_enabled() {
        eprintln!(
            "prodex-session-store: repair selector={} full={} candidates={}",
            selector,
            selector_is_full,
            session_paths.len()
        );
    }

    let exact_paths =
        collect_repair_candidates(&session_paths, selector, SessionRepairMatchKind::Exact)?;
    for candidate in exact_paths {
        if repair_session_candidate(shared_codex_root, &candidate, selector)? {
            return Ok(Some(candidate.path));
        }
    }
    if prodex_debug_resume_repair_enabled() {
        eprintln!(
            "prodex-session-store: repair selector={} exact_paths_done full={}",
            selector, selector_is_full
        );
    }
    if selector_is_full {
        return Ok(None);
    }

    let prefix_paths =
        collect_repair_candidates(&session_paths, selector, SessionRepairMatchKind::Prefix)?;
    if prefix_paths.len() == 1
        && repair_session_candidate(shared_codex_root, &prefix_paths[0], selector)?
    {
        return Ok(Some(prefix_paths[0].path.clone()));
    }

    Ok(None)
}

pub fn find_resume_session_path(
    shared_codex_root: &Path,
    selector: &str,
) -> Result<Option<PathBuf>> {
    let selector = selector.trim();
    if selector.is_empty() || full_codex_session_id(selector).is_none() {
        return Ok(None);
    }
    let session_paths = collect_resume_repair_candidate_paths(shared_codex_root, selector)?;
    let exact_paths =
        collect_repair_candidates(&session_paths, selector, SessionRepairMatchKind::Exact)?;
    for candidate in exact_paths {
        if session_file_has_resume_metadata_for_selector(&candidate.path, selector)? {
            return Ok(Some(candidate.path));
        }
    }
    Ok(None)
}

pub fn repair_codex_session_metadata_prefix(path: &Path, _contents: &str) -> Result<bool> {
    let Some(selector) = codex_session_id_from_path(path) else {
        return Ok(false);
    };
    repair_session_file_metadata_prefix(
        repair_transaction::repository_root(path),
        path,
        selector,
        true,
    )
}

pub fn find_unrepairable_resume_session(
    shared_codex_root: &Path,
    selector: &str,
) -> Result<Option<PathBuf>> {
    let selector = selector.trim();
    if selector.is_empty() {
        return Ok(None);
    }
    let selector_is_full = full_codex_session_id(selector).is_some();

    let session_paths = collect_resume_repair_candidate_paths(shared_codex_root, selector)?;
    if prodex_debug_resume_repair_enabled() {
        eprintln!(
            "prodex-session-store: unrepairable selector={} full={} candidates={}",
            selector,
            selector_is_full,
            session_paths.len()
        );
    }

    for candidate in session_paths {
        let matches = candidate.state_db_match_kind == Some(SessionRepairMatchKind::Exact)
            || if selector_is_full {
                session_path_id_matches_selector(&candidate.path, selector, true)
            } else {
                session_file_matches_selector(&candidate.path, selector, true)?
            };
        if matches && !session_file_has_resume_metadata_for_selector(&candidate.path, selector)? {
            return Ok(Some(candidate.path));
        }
    }

    Ok(None)
}

fn resolve_session_report_by_id_in_store_slow(
    shared_codex_root: &Path,
    state: &AppState,
    selector: &str,
) -> std::result::Result<SessionReport, SessionResolveError> {
    let reports = collect_session_reports(shared_codex_root, None, state).map_err(|_| {
        SessionResolveError::Missing {
            selector: selector.to_string(),
        }
    })?;
    resolve_session_report_by_id(&reports, selector).cloned()
}

fn resolve_exact_session_reports_by_id_in_store(
    shared_codex_root: &Path,
    state: &AppState,
    selector: &str,
) -> std::result::Result<Vec<SessionReport>, SessionResolveError> {
    let missing = || SessionResolveError::Missing {
        selector: selector.to_string(),
    };
    let mut session_paths = collect_exact_session_paths_for_selector(shared_codex_root, selector)
        .map_err(|_| missing())?;
    session_paths.sort();
    session_paths.dedup();

    let mut matches = Vec::new();
    for path in session_paths {
        let Some(report) = read_session_report(&path, state).map_err(|_| missing())? else {
            continue;
        };
        if session_id_matches_selector(&report.id, selector, true) {
            matches.push(report);
        }
    }
    Ok(matches)
}

fn collect_session_paths(root: &Path, exact_selector: Option<&str>) -> Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    for directory in [SESSIONS_DIR, ARCHIVED_SESSIONS_DIR] {
        collect_session_paths_in_directory(&root.join(directory), exact_selector, &mut paths)?;
    }
    Ok(paths)
}

fn collect_session_paths_in_directory(
    root: &Path,
    exact_selector: Option<&str>,
    paths: &mut Vec<PathBuf>,
) -> Result<()> {
    if !root.exists() {
        return Ok(());
    }

    for entry in fs::read_dir(root).with_context(|| format!("failed to read {}", root.display()))? {
        let entry = entry.with_context(|| format!("failed to read entry in {}", root.display()))?;
        let path = entry.path();
        let file_type = entry
            .file_type()
            .with_context(|| format!("failed to inspect {}", path.display()))?;
        if file_type.is_dir() {
            collect_session_paths_in_directory(&path, exact_selector, paths)?;
        } else if file_type.is_file()
            && is_session_metadata_file(&path)
            && exact_selector
                .is_none_or(|selector| session_path_id_matches_selector(&path, selector, true))
        {
            paths.push(path);
        }
    }

    Ok(())
}

fn collect_exact_session_paths_for_selector(root: &Path, selector: &str) -> Result<Vec<PathBuf>> {
    let mut paths = collect_session_paths(root, Some(selector))?;
    let mut state_db_paths = Vec::new();
    collect_state_db_rollout_paths(root, selector, &mut state_db_paths);
    paths.extend(state_db_paths.into_iter().map(|candidate| candidate.path));
    Ok(paths)
}

fn collect_resume_repair_candidate_paths(
    root: &Path,
    selector: &str,
) -> Result<Vec<SessionRepairCandidate>> {
    let exact_selector = full_codex_session_id(selector);
    let from_path = |path| SessionRepairCandidate {
        path,
        state_db_match_kind: None,
        resolved_session_id: None,
    };
    let mut paths: Vec<_> = collect_session_paths(root, exact_selector)?
        .into_iter()
        .map(from_path)
        .collect();
    collect_state_db_rollout_paths(root, selector, &mut paths);
    if exact_selector.is_some() && paths.is_empty() {
        paths.extend(
            collect_session_paths(root, None)?
                .into_iter()
                .map(from_path),
        );
    }
    paths.sort_by(|left, right| left.path.cmp(&right.path));

    let mut deduped: Vec<SessionRepairCandidate> = Vec::with_capacity(paths.len());
    for candidate in paths {
        if let Some(existing) = deduped.last_mut()
            && existing.path == candidate.path
        {
            existing.state_db_match_kind = existing
                .state_db_match_kind
                .max(candidate.state_db_match_kind);
            if existing.resolved_session_id.is_none() {
                existing.resolved_session_id = candidate.resolved_session_id;
            }
            continue;
        }
        deduped.push(candidate);
    }
    Ok(deduped)
}

fn read_session_report(path: &Path, state: &AppState) -> Result<Option<SessionReport>> {
    let mut report = SessionReport::from_path(path, file_modified_epoch(path).unwrap_or(0));

    if path.extension().and_then(|extension| extension.to_str()) == Some("json") {
        if !read_json_session_report(path, &mut report)? {
            return Ok(None);
        }
    } else if !read_jsonl_session_report(path, &mut report)? {
        return Ok(None);
    }

    if let Some(binding) = state.session_profile_bindings.get(&report.id) {
        report.set_profile(Some(binding.profile_name.clone()));
    }
    Ok(Some(report))
}

fn read_json_session_report(path: &Path, report: &mut SessionReport) -> Result<bool> {
    let raw = read_session_file_to_string(path)?;
    if let Ok(value) = serde_json::from_str::<serde_json::Value>(&raw) {
        if !report::session_value_metadata(&value).starts_resume_metadata() {
            return Ok(false);
        }
        apply_session_value(report, &value);
        return Ok(true);
    }
    if !session_lines_start_resume_metadata(raw.lines()) {
        return Ok(false);
    }
    apply_session_json_lines(report, raw.lines());
    Ok(true)
}

fn read_jsonl_session_report(path: &Path, report: &mut SessionReport) -> Result<bool> {
    let mut saw_resume_metadata = false;
    let mut valid_resume_metadata = true;
    visit_session_lines(path, |line| {
        if !saw_resume_metadata {
            if line.trim().is_empty() {
                return true;
            }
            if !session_line_starts_resume_metadata(line) {
                valid_resume_metadata = false;
                return false;
            }
            saw_resume_metadata = true;
        }
        apply_session_json_line(report, line);
        true
    })?;
    Ok(saw_resume_metadata && valid_resume_metadata)
}

fn repair_session_file_metadata_prefix(
    repository_root: &Path,
    path: &Path,
    selector: &str,
    synthesize_missing_metadata: bool,
) -> Result<bool> {
    if oversized_session_already_repaired(path, selector)? {
        return Ok(false);
    }
    let transaction =
        SessionRepairTransaction::begin(repository_root, path, SESSION_STORE_FILE_MAX_BYTES)?;
    let raw = transaction.contents();
    if raw.trim().is_empty() {
        return Ok(false);
    }
    let line_facts = raw
        .lines()
        .map(|line| {
            let value = serde_json::from_str(line).ok();
            let metadata = value
                .as_ref()
                .map(report::session_value_metadata)
                .unwrap_or_default();
            let starts_resume_metadata = metadata.starts_resume_metadata();
            SessionRepairLine {
                text: line,
                blank: line.trim().is_empty(),
                valid_json: value.is_some(),
                starts_resume_metadata,
                matches_selector: metadata
                    .resume_id
                    .as_deref()
                    .is_some_and(|id| session_id_matches_selector(id, selector, false)),
                starts_codex_metadata: starts_resume_metadata
                    && session_meta::line_starts_codex_rollout_metadata(line),
            }
        })
        .collect::<Vec<_>>();
    let plan = session_repair_plan(selector, &line_facts, synthesize_missing_metadata)
        .expect("session repair planner rejected the observed lines");
    if !plan.should_repair {
        return Ok(false);
    }
    let mut repaired = String::new();
    if plan.synthesize_metadata {
        let Some(line) = session_meta::synthetic_session_metadata_line(path, selector, &line_facts)
        else {
            return Ok(false);
        };
        repaired.push_str(&line);
    } else {
        let Some(selected_line) = plan.selected_line.and_then(|index| line_facts.get(index)) else {
            return Ok(false);
        };
        repaired.push_str(selected_line.text);
    }
    repaired.push('\n');
    for (line, keep) in line_facts.iter().zip(plan.keep_lines) {
        if keep {
            repaired.push_str(line.text);
            repaired.push('\n');
        }
    }

    transaction.commit(repaired.as_bytes())?;

    Ok(true)
}

fn session_file_matches_selector(path: &Path, selector: &str, exact: bool) -> Result<bool> {
    if session_path_id_matches_selector(path, selector, exact) {
        return Ok(true);
    }
    let mut matched = false;
    visit_session_lines(path, |line| {
        matched = session_line_resume_id_matches_mode(line, selector, exact);
        !matched
    })?;
    Ok(matched)
}

fn session_file_has_resume_metadata_for_selector(path: &Path, selector: &str) -> Result<bool> {
    let mut matched = false;
    visit_session_lines(path, |line| {
        matched = session_meta::line_starts_codex_rollout_metadata(line)
            && session_line_resume_id_matches(line, selector);
        !matched
    })?;
    Ok(matched)
}

fn prodex_debug_resume_repair_enabled() -> bool {
    env::var_os("PRODEX_DEBUG_RESUME_REPAIR").is_some()
}

fn file_modified_epoch(path: &Path) -> Option<i64> {
    fs::metadata(path)
        .ok()
        .and_then(|metadata| metadata.modified().ok())
        .and_then(prodex_core::system_time_to_unix_seconds)
}

#[cfg(test)]
#[path = "../tests/src/lib.rs"]
mod tests;
