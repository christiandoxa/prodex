use super::*;
use crate::runtime_background::{
    runtime_load_json_file_or_default, runtime_save_merged_json_file,
    schedule_runtime_smart_context_token_calibration_save_job,
};
use anyhow::Result;
use redaction::redaction_redact_secret_like_text;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct RuntimeSmartContextTokenCalibrationObservation {
    pub(super) bucket_key: runtime_proxy_crate::SmartContextTokenCalibrationBucketKey,
    pub(super) usage: RuntimeTokenUsage,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub(super) struct RuntimeSmartContextPersistedTokenCalibration {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    pub(super) token_usage_history: Vec<RuntimeSmartContextPersistedTokenUsage>,
    #[serde(default)]
    pub(super) token_calibration_history:
        Vec<RuntimeSmartContextPersistedTokenCalibrationObservation>,
    #[serde(default)]
    pub(super) rewrite_safety_history: Vec<RuntimeSmartContextPersistedRewriteSafetyObservation>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct RuntimeSmartContextPersistedTokenUsage {
    #[serde(default)]
    input_tokens: u64,
    #[serde(default)]
    cached_input_tokens: u64,
    #[serde(default)]
    output_tokens: u64,
    #[serde(default)]
    reasoning_tokens: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct RuntimeSmartContextPersistedTokenCalibrationObservation {
    #[serde(default)]
    bucket_key: RuntimeSmartContextPersistedTokenCalibrationBucketKey,
    #[serde(default)]
    usage: RuntimeSmartContextPersistedTokenUsage,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct RuntimeSmartContextPersistedRewriteSafetyObservation {
    #[serde(default)]
    safe: bool,
    #[serde(default)]
    saved_tokens: u64,
    #[serde(default)]
    observed_at_unix_secs: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
struct RuntimeSmartContextPersistedTokenCalibrationBucketKey {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    route: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    model: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    profile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    transport: Option<String>,
}

impl From<RuntimeSmartContextPersistedTokenUsage> for RuntimeTokenUsage {
    fn from(value: RuntimeSmartContextPersistedTokenUsage) -> Self {
        Self {
            input_tokens: value.input_tokens,
            cached_input_tokens: value.cached_input_tokens,
            output_tokens: value.output_tokens,
            reasoning_tokens: value.reasoning_tokens,
        }
    }
}

impl From<RuntimeTokenUsage> for RuntimeSmartContextPersistedTokenUsage {
    fn from(value: RuntimeTokenUsage) -> Self {
        Self {
            input_tokens: value.input_tokens,
            cached_input_tokens: value.cached_input_tokens,
            output_tokens: value.output_tokens,
            reasoning_tokens: value.reasoning_tokens,
        }
    }
}

impl From<RuntimeSmartContextPersistedTokenCalibrationBucketKey>
    for runtime_proxy_crate::SmartContextTokenCalibrationBucketKey
{
    fn from(value: RuntimeSmartContextPersistedTokenCalibrationBucketKey) -> Self {
        Self {
            route: value.route,
            model: value.model,
            profile: value.profile,
            transport: value.transport,
        }
    }
}

impl From<runtime_proxy_crate::SmartContextTokenCalibrationBucketKey>
    for RuntimeSmartContextPersistedTokenCalibrationBucketKey
{
    fn from(value: runtime_proxy_crate::SmartContextTokenCalibrationBucketKey) -> Self {
        Self {
            route: value.route,
            model: value.model,
            profile: value.profile,
            transport: value.transport,
        }
    }
}

impl From<RuntimeSmartContextPersistedTokenCalibrationObservation>
    for RuntimeSmartContextTokenCalibrationObservation
{
    fn from(value: RuntimeSmartContextPersistedTokenCalibrationObservation) -> Self {
        Self {
            bucket_key: value.bucket_key.into(),
            usage: value.usage.into(),
        }
    }
}

impl From<&RuntimeSmartContextTokenCalibrationObservation>
    for RuntimeSmartContextPersistedTokenCalibrationObservation
{
    fn from(value: &RuntimeSmartContextTokenCalibrationObservation) -> Self {
        Self {
            bucket_key: value.bucket_key.clone().into(),
            usage: value.usage.into(),
        }
    }
}

impl From<RuntimeSmartContextPersistedRewriteSafetyObservation>
    for RuntimeSmartContextRewriteSafetyRecord
{
    fn from(value: RuntimeSmartContextPersistedRewriteSafetyObservation) -> Self {
        Self {
            observation: RuntimeSmartContextRewriteSafetyObservation {
                safe: value.safe,
                saved_tokens: value.saved_tokens,
            },
            observed_at_unix_secs: value.observed_at_unix_secs,
        }
    }
}

impl From<RuntimeSmartContextRewriteSafetyRecord>
    for RuntimeSmartContextPersistedRewriteSafetyObservation
{
    fn from(value: RuntimeSmartContextRewriteSafetyRecord) -> Self {
        Self {
            safe: value.observation.safe,
            saved_tokens: value.observation.saved_tokens,
            observed_at_unix_secs: value.observed_at_unix_secs,
        }
    }
}

pub(super) fn runtime_smart_context_token_calibration_path(artifact_path: &Path) -> PathBuf {
    let mut path = artifact_path.to_path_buf();
    let file_name = artifact_path
        .file_name()
        .and_then(|value| value.to_str())
        .map(|value| format!("{value}.token-calibration.json"))
        .unwrap_or_else(|| "smart-context-token-calibration.json".to_string());
    path.set_file_name(file_name);
    path
}

pub(super) fn runtime_smart_context_load_token_calibration_for_artifact_path(
    artifact_path: &Path,
) -> RuntimeSmartContextPersistedTokenCalibration {
    let path = runtime_smart_context_token_calibration_path(artifact_path);
    runtime_smart_context_load_token_calibration_path(&path)
}

pub(super) fn runtime_smart_context_token_calibration_snapshot(
    state: &RuntimeSmartContextProxyState,
) -> RuntimeSmartContextPersistedTokenCalibration {
    let now = runtime_smart_context_unix_secs_now();
    RuntimeSmartContextPersistedTokenCalibration {
        version: SMART_CONTEXT_TOKEN_CALIBRATION_PERSISTENCE_VERSION,
        token_usage_history: state
            .token_usage_history
            .iter()
            .copied()
            .map(RuntimeSmartContextPersistedTokenUsage::from)
            .collect(),
        token_calibration_history: state
            .token_calibration_history
            .iter()
            .map(RuntimeSmartContextPersistedTokenCalibrationObservation::from)
            .collect(),
        rewrite_safety_history: state
            .rewrite_safety_history
            .iter()
            .copied()
            .filter(|record| runtime_smart_context_rewrite_safety_record_fresh(*record, now))
            .map(RuntimeSmartContextPersistedRewriteSafetyObservation::from)
            .collect(),
    }
}

pub(super) fn schedule_runtime_smart_context_token_calibration_save(
    shared: &RuntimeRotationProxyShared,
    path: PathBuf,
    snapshot: RuntimeSmartContextPersistedTokenCalibration,
    reason: &str,
) {
    if !runtime_proxy_persistence_enabled(shared) {
        runtime_proxy_log(
            shared,
            runtime_proxy_structured_log_message(
                "smart_context_token_calibration_save_suppressed",
                [
                    runtime_proxy_log_field("role", "follower"),
                    runtime_proxy_log_field("reason", reason),
                    runtime_proxy_log_field("path", path.display().to_string()),
                ],
            ),
        );
        return;
    }

    if cfg!(test) {
        match runtime_smart_context_save_token_calibration_snapshot(&path, snapshot.clone()) {
            Ok(()) => runtime_proxy_log(
                shared,
                runtime_proxy_structured_log_message(
                    "smart_context_token_calibration_save_ok",
                    [
                        runtime_proxy_log_field("reason", reason),
                        runtime_proxy_log_field("lag_ms", "0"),
                        runtime_proxy_log_field(
                            "samples",
                            snapshot.token_calibration_history.len().to_string(),
                        ),
                    ],
                ),
            ),
            Err(err) => runtime_proxy_log(
                shared,
                runtime_proxy_structured_log_message(
                    "smart_context_token_calibration_save_error",
                    [
                        runtime_proxy_log_field("reason", reason),
                        runtime_proxy_log_field("lag_ms", "0"),
                        runtime_proxy_log_field("stage", "write"),
                        runtime_proxy_log_field(
                            "error",
                            runtime_smart_context_token_calibration_error_log_value(&err),
                        ),
                    ],
                ),
            ),
        }
        return;
    }

    let sample_count = snapshot.token_calibration_history.len();
    let save_snapshot = snapshot;
    let backlog = schedule_runtime_smart_context_token_calibration_save_job(
        path.clone(),
        shared.log_path.clone(),
        reason.to_string(),
        sample_count,
        SMART_CONTEXT_TOKEN_CALIBRATION_SAVE_DELAY_MS,
        move |path| runtime_smart_context_save_token_calibration_snapshot(path, save_snapshot),
    );

    runtime_proxy_log(
        shared,
        runtime_proxy_structured_log_message(
            "smart_context_token_calibration_save_queued",
            [
                runtime_proxy_log_field("reason", reason),
                runtime_proxy_log_field("backlog", backlog.to_string()),
                runtime_proxy_log_field(
                    "ready_in_ms",
                    SMART_CONTEXT_TOKEN_CALIBRATION_SAVE_DELAY_MS.to_string(),
                ),
            ],
        ),
    );
}

fn runtime_smart_context_token_calibration_error_log_value(err: &anyhow::Error) -> String {
    redaction_redact_secret_like_text(&format!("{err:#}")).replace('\n', " ")
}

fn runtime_smart_context_save_token_calibration_snapshot(
    path: &Path,
    snapshot: RuntimeSmartContextPersistedTokenCalibration,
) -> Result<()> {
    runtime_save_merged_json_file(
        path,
        snapshot,
        |calibration: &RuntimeSmartContextPersistedTokenCalibration| {
            calibration.version == SMART_CONTEXT_TOKEN_CALIBRATION_PERSISTENCE_VERSION
        },
        runtime_smart_context_merge_persisted_token_calibration,
    )
}

fn runtime_smart_context_load_token_calibration_path(
    path: &Path,
) -> RuntimeSmartContextPersistedTokenCalibration {
    runtime_load_json_file_or_default(
        path,
        |calibration: &RuntimeSmartContextPersistedTokenCalibration| {
            calibration.version == SMART_CONTEXT_TOKEN_CALIBRATION_PERSISTENCE_VERSION
        },
    )
}

fn runtime_smart_context_merge_persisted_token_calibration(
    mut existing: RuntimeSmartContextPersistedTokenCalibration,
    incoming: RuntimeSmartContextPersistedTokenCalibration,
) -> RuntimeSmartContextPersistedTokenCalibration {
    existing.version = SMART_CONTEXT_TOKEN_CALIBRATION_PERSISTENCE_VERSION;
    existing.token_usage_history = runtime_smart_context_unique_history_tail(
        existing.token_usage_history,
        incoming.token_usage_history,
        SMART_CONTEXT_TOKEN_USAGE_HISTORY_LIMIT,
    );
    existing.token_calibration_history = runtime_smart_context_unique_history_tail(
        existing.token_calibration_history,
        incoming.token_calibration_history,
        SMART_CONTEXT_TOKEN_CALIBRATION_HISTORY_LIMIT,
    );

    let now = runtime_smart_context_unix_secs_now();
    existing
        .rewrite_safety_history
        .extend(incoming.rewrite_safety_history);
    let timestamps = existing
        .rewrite_safety_history
        .iter()
        .map(|record| record.observed_at_unix_secs)
        .collect::<Vec<_>>();
    let selected =
        prodex_kernel::smart_context_rewrite_history::smart_context_rewrite_history_positions(
            &timestamps,
            now,
            SMART_CONTEXT_REWRITE_SAFETY_TTL_SECS,
            SMART_CONTEXT_REWRITE_SAFETY_HISTORY_LIMIT,
        )
        .expect("the shared policy Smart Context rewrite-safety retention planner failed");
    let combined = existing.rewrite_safety_history;
    existing.rewrite_safety_history = selected.into_iter().map(|index| combined[index]).collect();

    existing
}

fn runtime_smart_context_unique_history_tail<T: Serialize>(
    existing: Vec<T>,
    incoming: Vec<T>,
    limit: usize,
) -> Vec<T> {
    let source = |items: &[T]| {
        items
            .iter()
            .map(|item| {
                serde_json::to_vec(item)
                    .expect("persisted Smart Context token history must serialize to JSON")
            })
            .collect::<Vec<_>>()
    };
    // Serde produces canonical, ordered JSON for these deterministic
    // persisted integer/string record types. kernel owns equality, stable
    // append and bounded tail; Rust only materializes selected records.
    let original = source(&existing);
    let additional = source(&incoming);
    let indexes =
        prodex_kernel::smart_context_rewrite_history::smart_context_unique_tail_positions(
            &original,
            &additional,
            limit,
        )
        .expect("the shared policy Smart Context token history merge policy failed");
    let mut records = existing
        .into_iter()
        .chain(incoming)
        .map(Some)
        .collect::<Vec<_>>();
    indexes
        .into_iter()
        .map(|index| {
            records[index]
                .take()
                .expect("the shared policy token history index must be valid and unique")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiled_smart_context_rewrite_history_merge_preserves_freshness_stable_ties_and_other_histories()
     {
        let now = runtime_smart_context_unix_secs_now();
        let historical_usage = RuntimeSmartContextPersistedTokenUsage {
            input_tokens: 20,
            cached_input_tokens: 5,
            output_tokens: 10,
            reasoning_tokens: 2,
        };
        let second_usage = RuntimeSmartContextPersistedTokenUsage {
            input_tokens: 30,
            cached_input_tokens: 10,
            output_tokens: 15,
            reasoning_tokens: 5,
        };
        let bucket = RuntimeSmartContextPersistedTokenCalibrationObservation::default();
        let record = |time: u64, value: u64| RuntimeSmartContextPersistedRewriteSafetyObservation {
            safe: true,
            saved_tokens: value,
            observed_at_unix_secs: time,
        };
        let existing = RuntimeSmartContextPersistedTokenCalibration {
            version: 0,
            token_usage_history: vec![historical_usage],
            token_calibration_history: vec![bucket.clone()],
            rewrite_safety_history: vec![
                record(
                    now.saturating_sub(SMART_CONTEXT_REWRITE_SAFETY_TTL_SECS + 1),
                    99,
                ),
                record(now.saturating_sub(10), 1),
                record(now.saturating_sub(10), 2),
            ],
        };
        let incoming = RuntimeSmartContextPersistedTokenCalibration {
            version: 0,
            token_usage_history: vec![historical_usage, second_usage],
            token_calibration_history: vec![bucket.clone()],
            rewrite_safety_history: vec![
                record(0, 3),
                record(now.saturating_sub(5), 4),
                record(now.saturating_sub(10), 5),
                record(now.saturating_add(5), 6),
            ],
        };
        let merged = runtime_smart_context_merge_persisted_token_calibration(existing, incoming);
        assert_eq!(
            merged.version,
            SMART_CONTEXT_TOKEN_CALIBRATION_PERSISTENCE_VERSION
        );
        assert_eq!(merged.token_usage_history, [historical_usage, second_usage]);
        assert_eq!(merged.token_calibration_history, [bucket]);
        assert_eq!(
            merged
                .rewrite_safety_history
                .iter()
                .map(|record| record.saved_tokens)
                .collect::<Vec<_>>(),
            [2, 5, 4, 6],
        );
        assert!(
            merged
                .rewrite_safety_history
                .iter()
                .all(|record| record.saved_tokens != 99),
            "expired safety records must never be restored",
        );
    }

    #[test]
    fn compiled_smart_context_token_history_merge_preserves_existing_duplicates_and_unicode_buckets()
     {
        fn prior_tail<T: PartialEq>(
            mut existing: Vec<T>,
            incoming: Vec<T>,
            limit: usize,
        ) -> Vec<T> {
            // Test-only historical oracle: never called in production.
            for value in incoming {
                if !existing.contains(&value) {
                    existing.push(value);
                }
            }
            let overflow = existing.len().saturating_sub(limit);
            existing.drain(0..overflow);
            existing
        }

        let usage = |input_tokens| RuntimeSmartContextPersistedTokenUsage {
            input_tokens,
            cached_input_tokens: 0,
            output_tokens: 7,
            reasoning_tokens: 2,
        };
        let existing_usage = [1, 1, 2, 3, 4, 5].map(usage).to_vec();
        let incoming_usage = [2, 6, 6, 7, 8, 9, 10, 3].map(usage).to_vec();

        let bucket = |route: Option<&str>, model: Option<&str>| {
            RuntimeSmartContextPersistedTokenCalibrationBucketKey {
                route: route.map(str::to_owned),
                model: model.map(str::to_owned),
                profile: Some("profile_日本🚀".to_string()),
                transport: None,
            }
        };
        let calibration =
            |route, model, count| RuntimeSmartContextPersistedTokenCalibrationObservation {
                bucket_key: bucket(route, model),
                usage: usage(count),
            };
        let existing_calibration = vec![
            calibration(Some("responses"), Some("gpt-6"), 1),
            calibration(Some("responses"), Some("gpt-6"), 1),
            calibration(None, Some("モデル"), 2),
        ];
        let incoming_calibration = vec![
            calibration(None, Some("モデル"), 2),
            calibration(None, Some("モデル"), 3),
            calibration(Some("Responses"), Some("gpt-6"), 1),
            calibration(Some("responses"), Some("gpt-6"), 1),
            calibration(None, None, 4),
        ];

        let merged = runtime_smart_context_merge_persisted_token_calibration(
            RuntimeSmartContextPersistedTokenCalibration {
                token_usage_history: existing_usage.clone(),
                token_calibration_history: existing_calibration.clone(),
                ..Default::default()
            },
            RuntimeSmartContextPersistedTokenCalibration {
                token_usage_history: incoming_usage.clone(),
                token_calibration_history: incoming_calibration.clone(),
                ..Default::default()
            },
        );
        assert_eq!(
            merged.token_usage_history,
            prior_tail(
                existing_usage,
                incoming_usage,
                SMART_CONTEXT_TOKEN_USAGE_HISTORY_LIMIT
            ),
        );
        assert_eq!(
            merged.token_calibration_history,
            prior_tail(
                existing_calibration,
                incoming_calibration,
                SMART_CONTEXT_TOKEN_CALIBRATION_HISTORY_LIMIT,
            ),
        );
        assert_eq!(
            merged.token_usage_history.len(),
            SMART_CONTEXT_TOKEN_USAGE_HISTORY_LIMIT
        );
        assert_eq!(merged.token_calibration_history.len(), 6);
        assert_eq!(
            merged.token_calibration_history[0]
                .bucket_key
                .route
                .as_deref(),
            Some("responses")
        );
        assert_eq!(
            merged.token_calibration_history[2]
                .bucket_key
                .model
                .as_deref(),
            Some("モデル")
        );
        assert_eq!(
            merged.token_calibration_history[5]
                .bucket_key
                .route
                .as_deref(),
            None
        );
    }

    #[test]
    fn compiled_smart_context_rewrite_history_merge_keeps_last_four_on_equal_timestamps() {
        let now = runtime_smart_context_unix_secs_now();
        let incoming = RuntimeSmartContextPersistedTokenCalibration {
            rewrite_safety_history: (0..6)
                .map(
                    |index| RuntimeSmartContextPersistedRewriteSafetyObservation {
                        safe: true,
                        saved_tokens: index,
                        observed_at_unix_secs: now,
                    },
                )
                .collect(),
            ..Default::default()
        };
        let merged = runtime_smart_context_merge_persisted_token_calibration(
            RuntimeSmartContextPersistedTokenCalibration::default(),
            incoming,
        );
        assert_eq!(
            merged
                .rewrite_safety_history
                .iter()
                .map(|record| record.saved_tokens)
                .collect::<Vec<_>>(),
            [2, 3, 4, 5],
        );
    }

    #[test]
    fn smart_context_token_calibration_error_log_value_redacts_secret_like_chain() {
        let err = anyhow::anyhow!(
            "calibration save failed\nAuthorization: Bearer calibration-token\napi_key=calibration-key"
        )
        .context("smart context calibration persistence failed");
        let message = runtime_smart_context_token_calibration_error_log_value(&err);

        assert!(!message.contains('\n'));
        assert!(
            message.contains("smart context calibration persistence failed"),
            "unexpected redacted error chain: {message}"
        );
        assert!(message.contains("Authorization: Bearer <redacted>"));
        assert!(message.contains("api_key=<redacted>"));
        assert!(!message.contains("calibration-token"));
        assert!(!message.contains("calibration-key"));
    }
}
