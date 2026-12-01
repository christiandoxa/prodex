use super::{
    RuntimeLogCleanupReport, RuntimeLogFileEntry, RuntimeLogPolicy, remove_runtime_log_file,
    runtime_log_is_removable,
};
use std::collections::BTreeSet;
use std::ffi::OsStr;
use std::path::PathBuf;

pub(super) fn remove_expired_runtime_logs(
    logs: &[RuntimeLogFileEntry],
    oldest_allowed: i64,
    protected_paths: &BTreeSet<&PathBuf>,
    removed_paths: &mut BTreeSet<PathBuf>,
    report: &mut RuntimeLogCleanupReport,
    total_bytes: &mut u64,
    remaining_count: &mut usize,
) {
    let expired = logs
        .iter()
        .filter(|log| {
            runtime_log_is_removable(&log.path, protected_paths)
                && log.modified_epoch_seconds < oldest_allowed
        })
        .collect::<Vec<_>>();
    for log in expired {
        if remove_runtime_log_file(log, report, total_bytes, remaining_count) {
            removed_paths.insert(log.path.clone());
        }
    }
}

pub(super) fn remove_over_budget_runtime_logs(
    logs: &[RuntimeLogFileEntry],
    policy: RuntimeLogPolicy,
    protected_paths: &BTreeSet<&PathBuf>,
    removed_paths: &mut BTreeSet<PathBuf>,
    report: &mut RuntimeLogCleanupReport,
    total_bytes: &mut u64,
    remaining_count: &mut usize,
) {
    let mut unavailable_paths = removed_paths.clone();
    loop {
        // Recheck writer locks before retrying after a failed removal.
        let mut candidates = logs
            .iter()
            .filter(|log| {
                runtime_log_is_removable(&log.path, protected_paths)
                    && !unavailable_paths.contains(&log.path)
            })
            .collect::<Vec<_>>();
        candidates.sort_by_key(|&log| {
            (
                log.modified_epoch_seconds,
                log.path.file_name().map(OsStr::as_encoded_bytes),
            )
        });
        let mut failed = false;
        for log in candidates {
            if *remaining_count <= policy.max_files && *total_bytes <= policy.total_bytes {
                return;
            }
            let removed = remove_runtime_log_file(log, report, total_bytes, remaining_count);
            unavailable_paths.insert(log.path.clone());
            if removed {
                removed_paths.insert(log.path.clone());
            } else {
                failed = true;
                break;
            }
        }
        if !failed {
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn expiry_keeps_the_exact_cutoff_and_protected_paths() {
        let root = std::env::temp_dir().join(format!(
            "prodex-runtime-log-expiry-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let logs = [("older", -11), ("cutoff", -10), ("protected", -12)].map(|(name, time)| {
            let path = root.join(format!("prodex-runtime-{name}.log"));
            fs::write(&path, b"x").unwrap();
            RuntimeLogFileEntry {
                path,
                size: 1,
                modified_epoch_seconds: time,
            }
        });
        let mut report = RuntimeLogCleanupReport::default();
        let mut removed = BTreeSet::new();
        let mut total_bytes = 3;
        let mut count = 3;
        remove_expired_runtime_logs(
            &logs,
            -10,
            &BTreeSet::from([&logs[2].path]),
            &mut removed,
            &mut report,
            &mut total_bytes,
            &mut count,
        );
        assert_eq!(removed, BTreeSet::from([logs[0].path.clone()]));
        assert!(!logs[0].path.exists());
        assert!(logs[1].path.exists());
        assert!(logs[2].path.exists());
        assert_eq!((report.removed, total_bytes, count), (1, 2, 2));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn budget_selection_replans_after_an_oldest_file_cannot_be_removed() {
        let root = std::env::temp_dir().join(format!(
            "prodex-runtime-log-replan-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos()
        ));
        fs::create_dir(&root).unwrap();
        let failed_path = root.join("prodex-runtime-a-fail.log");
        let removable_path = root.join("prodex-runtime-b-remove.log");
        fs::create_dir(&failed_path).unwrap();
        fs::write(&removable_path, b"12345").unwrap();
        let logs = [
            RuntimeLogFileEntry {
                path: removable_path.clone(),
                size: 5,
                modified_epoch_seconds: 1,
            },
            RuntimeLogFileEntry {
                path: failed_path.clone(),
                size: 5,
                modified_epoch_seconds: 1,
            },
        ];
        let policy = RuntimeLogPolicy {
            max_files: 1,
            total_bytes: 5,
            ..RuntimeLogPolicy::default()
        };
        let mut removed_paths = BTreeSet::new();
        let mut report = RuntimeLogCleanupReport::default();
        let mut total_bytes = 10;
        let mut remaining_count = 2;

        remove_over_budget_runtime_logs(
            &logs,
            policy,
            &BTreeSet::new(),
            &mut removed_paths,
            &mut report,
            &mut total_bytes,
            &mut remaining_count,
        );

        assert!(failed_path.is_dir());
        assert!(!removable_path.exists());
        assert_eq!(report.removed, 1);
        assert_eq!(report.delete_failures, 1);
        assert_eq!(total_bytes, 5);
        assert_eq!(remaining_count, 1);
        assert_eq!(removed_paths, BTreeSet::from([removable_path]));
        fs::remove_dir_all(root).unwrap();
    }
}
