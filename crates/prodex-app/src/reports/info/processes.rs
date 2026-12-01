//! Process classification and runtime-log selection.

use super::{BTreeMap, Path, PathBuf, ProcessRow, ProdexProcessInfo, SystemTime};
use anyhow::{Result, ensure};
use prodex_cli::Commands;

pub(crate) const MAX_PROCESS_TABLE_ROWS: usize = 131_072;
const MAX_PROCESS_TABLE_BYTES: usize = 1024 * 1024;

pub fn parse_ps_process_rows(text: &str) -> Result<Vec<ProcessRow>> {
    ensure!(
        text.len() <= MAX_PROCESS_TABLE_BYTES,
        "ps output exceeds {MAX_PROCESS_TABLE_BYTES} bytes"
    );
    let mut rows = Vec::new();
    for line in text.split('\n') {
        let mut fields = process_fields(line);
        let Some(pid) = fields
            .next()
            .and_then(parse_process_unsigned)
            .and_then(|pid| u32::try_from(pid).ok())
        else {
            continue;
        };
        let Some(command) = fields.next() else {
            continue;
        };
        ensure!(
            rows.len() < MAX_PROCESS_TABLE_ROWS,
            "ps output has too many process rows"
        );
        rows.push(ProcessRow {
            pid,
            command: command.to_owned(),
            args: fields.map(str::to_owned).collect(),
        });
    }
    Ok(rows)
}

pub(crate) fn process_fields(text: &str) -> impl Iterator<Item = &str> {
    text.split(is_process_whitespace)
        .filter(|field| !field.is_empty())
}

pub(crate) fn is_process_whitespace(character: char) -> bool {
    matches!(character, ' ' | '\t'..='\r')
}

pub(crate) fn parse_process_unsigned(text: &str) -> Option<u64> {
    if !text.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    // Preserve the status counter range when parsing unsigned tokens.
    text.parse::<i64>().ok().map(|value| value as u64)
}

pub fn classify_prodex_process_row(
    row: ProcessRow,
    current_pid: u32,
    current_basename: Option<&str>,
) -> Option<ProdexProcessInfo> {
    if row.pid == current_pid || !is_prodex_process_row(&row, current_basename) {
        return None;
    }

    let command = prodex_process_row_command(&row, current_basename);
    Some(ProdexProcessInfo {
        pid: row.pid,
        command: command
            .as_ref()
            .map(Commands::process_label)
            .unwrap_or("unknown")
            .to_string(),
        runtime: command.as_ref().is_some_and(Commands::launches_runtime),
    })
}

pub fn is_prodex_process_row(row: &ProcessRow, current_basename: Option<&str>) -> bool {
    let command_base = process_basename(&row.command);
    process_basename_matches(command_base, current_basename)
        || prodex_process_row_argv_span(row, current_basename).is_some()
}

fn prodex_process_row_command(
    row: &ProcessRow,
    current_basename: Option<&str>,
) -> Option<Commands> {
    let args = prodex_process_row_argv_span(row, current_basename)?;
    prodex_cli::parse_cli_command_from(args.iter().cloned()).ok()
}

pub fn prodex_process_row_argv_span<'a>(
    row: &'a ProcessRow,
    current_basename: Option<&str>,
) -> Option<&'a [String]> {
    row.args.iter().enumerate().find_map(|(index, arg)| {
        process_basename_matches(process_basename(arg), current_basename)
            .then_some(&row.args[index..])
    })
}

pub fn process_basename_matches(candidate: &str, current_basename: Option<&str>) -> bool {
    candidate == "prodex" || current_basename.is_some_and(|name| candidate == name)
}

pub fn process_basename(input: &str) -> &str {
    Path::new(input)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or(input)
}

pub fn runtime_log_pid_from_path_with_prefix(path: &Path, prefix: &str) -> Option<u32> {
    let name = path.file_name()?.to_str()?;
    let rest = name.strip_prefix(prefix)?.strip_prefix('-')?;
    let (pid, _) = rest.split_once('-')?;
    pid.parse::<u32>().ok()
}

pub fn select_active_runtime_log_paths_with_prefix<I>(
    processes: &[ProdexProcessInfo],
    log_paths: I,
    prefix: &str,
) -> Vec<PathBuf>
where
    I: IntoIterator<Item = PathBuf>,
{
    let mut active_logs = processes
        .iter()
        .filter(|process| process.runtime)
        .map(|process| (process.pid, None))
        .collect::<BTreeMap<_, _>>();
    if active_logs.is_empty() {
        return Vec::new();
    }
    for path in log_paths {
        if let Some(pid) = runtime_log_pid_from_path_with_prefix(&path, prefix)
            && let Some(previous) = active_logs.get_mut(&pid)
        {
            *previous = Some(path);
        }
    }
    active_logs.into_values().flatten().collect()
}

pub fn select_recent_runtime_log_paths<I>(log_paths: I, limit: usize) -> Vec<PathBuf>
where
    I: IntoIterator<Item = (PathBuf, SystemTime)>,
{
    let mut paths: Vec<_> = log_paths.into_iter().collect();
    paths.sort_by(|(lhs_path, lhs_time), (rhs_path, rhs_time)| {
        lhs_time.cmp(rhs_time).then_with(|| {
            lhs_path
                .as_os_str()
                .as_encoded_bytes()
                .cmp(rhs_path.as_os_str().as_encoded_bytes())
        })
    });
    paths
        .into_iter()
        .rev()
        .take(limit)
        .map(|(path, _)| path)
        .collect()
}

#[cfg(test)]
mod recent_runtime_log_tests {
    use super::*;

    #[test]
    fn runtime_info_log_order_preserves_subsecond_pre_epoch_and_unicode_path_ties() {
        let base = std::time::UNIX_EPOCH;
        let newer = base + std::time::Duration::from_secs(6);
        let same = base + std::time::Duration::from_secs(5);
        // Windows SystemTime preserves 100-nanosecond increments.
        let newer_nanos = same + std::time::Duration::from_nanos(100);
        let past = base - std::time::Duration::from_nanos(100);
        let ancient = base - std::time::Duration::from_secs(2);
        let selected = select_recent_runtime_log_paths(
            [
                (PathBuf::from("a.log"), same),
                (PathBuf::from("z.log"), same),
                (PathBuf::from("雪.log"), same),
                (PathBuf::from("newest.log"), newer),
                (PathBuf::from("subsecond.log"), newer_nanos),
                (PathBuf::from("past.log"), past),
                (PathBuf::from("ancient.log"), ancient),
            ],
            6,
        );
        assert_eq!(
            selected,
            [
                "newest.log",
                "subsecond.log",
                "雪.log",
                "z.log",
                "a.log",
                "past.log",
            ]
            .map(PathBuf::from)
            .to_vec(),
        );
        assert_eq!(
            select_recent_runtime_log_paths(
                [
                    (PathBuf::from("a.log"), same),
                    (PathBuf::from("z.log"), same),
                ],
                0,
            ),
            Vec::<PathBuf>::new(),
        );
    }
}

#[cfg(test)]
#[path = "active_paths_tests.rs"]
mod active_paths_tests;
