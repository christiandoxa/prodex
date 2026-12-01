const TAGS = Object.freeze({
  parallelSafe: "runtime:parallel-safe",
  serial: "runtime:serial",
  stress: "runtime:stress",
  env: "runtime:env",
  quarantine: "runtime:quarantine",
  stressSkip: "runtime-stress:skip",
  stressSerialized: "runtime-stress:serialized",
  stressContinuation: "runtime-stress:continuation",
});

const SERIALIZED_TAGS = Object.freeze([
  TAGS.stress,
  TAGS.stressSkip,
  TAGS.stressSerialized,
  TAGS.serial,
  TAGS.quarantine,
]);
const CONTINUATION_TAGS = Object.freeze([
  TAGS.stress,
  TAGS.stressSkip,
  TAGS.stressContinuation,
  TAGS.serial,
  TAGS.quarantine,
]);
const ADMISSION_PREFIX =
  "main_internal_tests::runtime_proxy_selection_and_pressure::admission::";

export const RUNTIME_TEST_TAGS = TAGS;

export const RUNTIME_SMOKE_TESTS = [
  {
    label: "large-request-affinity",
    filter: "large_codex_image_request_preserves_profile_affinity",
  },
  {
    label: "request-memory-budget",
    filter: "runtime_request_memory::",
  },
  {
    label: "quota-aware-continuation-handoff",
    package: "prodex-app",
    filter: "quota_handoff::",
  },
  {
    label: "provider-conversation-retention",
    package: "prodex-app",
    filter: "conversation_store::tests::",
  },
  {
    label: "broker-live-log-snapshot",
    filter: "runtime_proxy_broker_live_log_snapshot_is_authenticated_and_bounded",
  },
  {
    label: "websocket-precommit-transport-recovery",
    filter: "runtime_proxy::websocket::response_tracking::tests::transport_recovery::",
  },
  {
    label: "websocket-ready-profile-full-context-recovery",
    filter: "websocket_transport_full_history_moves_to_ready_profile_despite_other_quota_blocks",
  },
  {
    label: "log-json",
    filter: "runtime_proxy_log_to_path_preserves_valid_json_format",
  },
  {
    label: "doctor-markers-json",
    filter: "runtime_doctor_json_value_includes_selection_markers",
  },
  {
    label: "header-preservation",
    package: "prodex-runtime-proxy",
    filter: "request_header_skip_list_preserves_codex_metadata_headers",
  },
  {
    label: "selection-hard-affinity",
    filter: "responses_hard_affinity_reaches_upstream_despite_persisted_exhaustion",
  },
  {
    label: "stale-continuation-guard",
    filter: "websocket_previous_response_not_found_requires_stale_continuation_without_turn_state",
  },
  {
    label: "websocket-local-pressure",
    filter: "websocket_local_pressure_connect_error_does_not_mark_profile_transport_failure",
  },
  {
    label: "tuning-snapshot",
    filter: "runtime_tuning_snapshot_reports_effective_policy_and_env_values",
  },
  {
    label: "startup-policy-recovery",
    filter: "malformed_runtime_policy_leaves_recovery_commands_available",
  },
];

export const RUNTIME_CI_WORKFLOW_SHARDS = [
    {
    suite: "selection",
    label: "selection and quota",
    filters: [
      {
        id: "selection",
        filter: "main_internal_tests::runtime_proxy_selection_and_pressure::selection::",
        label: "selection",
      },
    ],
  },
  {
    suite: "rotation",
    label: "rotation and affinity",
    filters: [
      {
        id: "rotation",
        filter: "main_internal_tests::runtime_proxy_selection_and_pressure::rotation::",
        label: "rotation",
      },
    ],
  },
  {
    suite: "state",
    label: "state persistence",
    filters: [
      {
        id: "state",
        filter: "main_internal_tests::runtime_proxy_selection_and_pressure::state::",
        label: "state",
      },
    ],
  },
  {
    suite: "admission-core",
    label: "admission core",
    filters: [
      {
        id: "admission-compact",
        filter: `${ADMISSION_PREFIX}compact::`,
        label: "admission-compact",
      },
      {
        id: "admission-websocket-capacity",
        filter: `${ADMISSION_PREFIX}websocket_capacity::`,
        label: "admission-websocket-capacity",
      },
      {
        id: "admission-continuation-store",
        filter: `${ADMISSION_PREFIX}continuation_store::`,
        label: "admission-continuation-store",
      },
      {
        id: "admission-doctor-summary",
        filter: `${ADMISSION_PREFIX}doctor_summary::`,
        label: "admission-doctor-summary",
      },
      {
        id: "admission-pressure-budget",
        filter: `${ADMISSION_PREFIX}pressure_budget::`,
        label: "admission-pressure-budget",
      },
      {
        id: "admission-turn-state",
        filter: `${ADMISSION_PREFIX}turn_state::`,
        label: "admission-turn-state",
      },
      {
        id: "admission-rotation-matrix",
        filter: `${ADMISSION_PREFIX}rotation_matrix::`,
        label: "admission-rotation-matrix",
      },
    ],
  },
  {
    suite: "admission-affinity",
    label: "admission guards and affinity",
    filters: [
            {
        id: "admission-guards",
        filter: `${ADMISSION_PREFIX}guards::`,
        label: "admission-guards",
      },
      {
        id: "admission-lock-order",
        filter: `${ADMISSION_PREFIX}lock_order::`,
        label: "admission-lock-order",
      },
      {
        id: "admission-pre-send",
        filter: `${ADMISSION_PREFIX}pre_send::`,
        label: "admission-pre-send",
      },
      {
        id: "admission-quota-handoff",
        filter: `${ADMISSION_PREFIX}quota_handoff::`,
        label: "admission-quota-handoff",
      },
      {
        id: "admission-hard-affinity-replay",
        filter: `${ADMISSION_PREFIX}hard_affinity_replay::`,
        label: "admission-hard-affinity-replay",
      },
      {
        id: "admission-standard-session-recovery",
        filter: `${ADMISSION_PREFIX}standard_session_recovery::`,
        label: "admission-standard-session-recovery",
      },
      {
        id: "admission-previous-response",
        filter: `${ADMISSION_PREFIX}previous_response::`,
        label: "admission-previous-response",
      },
      {
        id: "admission-response-affinity",
        filter: `${ADMISSION_PREFIX}response_affinity::`,
        label: "admission-response-affinity",
      },
      {
        id: "admission-sse-tap",
        filter: `${ADMISSION_PREFIX}sse_tap::`,
        label: "admission-sse-tap",
      },
      {
        id: "upstream-payload-too-large",
        filter: `${ADMISSION_PREFIX}responses_missing_content_type::upstream_payload_too_large_is_passed_through_without_rotation`,
        label: "upstream-payload-too-large",
      },
    ],
  },
  {
    suite: "health",
    label: "health and pressure",
    filters: [
      {
        id: "health",
        filter: "main_internal_tests::runtime_proxy_selection_and_pressure::health::",
        label: "health",
      },
      {
        id: "pressure",
        filter: "main_internal_tests::runtime_proxy_selection_and_pressure::pressure::",
        label: "pressure",
      },
    ],
  },
  {
    suite: "persistence",
    label: "persisted backoff selection",
    filters: [
      {
        id: "persistence",
        filter: "main_internal_tests::runtime_proxy_selection_and_pressure::persistence::",
        label: "persistence",
      },
    ],
  },
    {
    suite: "doctor-state-runtime",
    label: "doctor state runtime",
    filters: [
      {
        id: "doctor-state-broker-binary",
        filter:
          "main_internal_tests::runtime_proxy_selection_and_pressure::doctor::state_collect::runtime_doctor_collect_state_flags_runtime_broker_binary_mismatch",
        label: "state-broker-binary",
      },
    ],
  },
  {
    suite: "doctor-state-registry",
    label: "doctor state registry",
    filters: [
      {
        id: "doctor-state-dead-registry",
        filter:
          "main_internal_tests::runtime_proxy_selection_and_pressure::doctor::state_collect::runtime_doctor_collect_state_surfaces_dead_broker_registry_and_stale_leases",
        label: "state-dead-registry",
      },
      {
        id: "doctor-state-unreachable-health",
        filter:
          "main_internal_tests::runtime_proxy_selection_and_pressure::doctor::state_collect::runtime_doctor_collect_state_surfaces_unreachable_live_broker_health",
        label: "state-unreachable-health",
      },
                ],
  },
  {
    suite: "doctor-state-persistence",
    label: "doctor state persistence",
    filters: [
      {
        id: "doctor-state-orphans",
        filter:
          "main_internal_tests::runtime_proxy_selection_and_pressure::doctor::state_collect::collect_orphan_managed_profile_dirs_ignores_tracked_and_fresh_dirs",
        label: "state-orphans",
      },
      {
        id: "doctor-state-persisted",
        filter:
          "main_internal_tests::runtime_proxy_selection_and_pressure::doctor::state_collect::runtime_doctor_state_collects_persisted_degradation_and_orphans",
        label: "state-persisted",
      },
    ],
  },
  {
    suite: "incidents",
    label: "incidents",
    filters: [
      {
        id: "incidents",
        filter: "main_internal_tests::runtime_proxy_selection_and_pressure::incidents::",
        label: "incidents",
      },
    ],
  },
  {
    suite: "runtime-backend-parser",
    label: "runtime backend parser",
    filters: [
      {
        id: "runtime-backend-parser",
        filter: "main_internal_tests::runtime_proxy_backend::request_parsing::",
        label: "request-parsing",
      },
      {
        id: "runtime-backend-websocket-lifecycle",
        filter:
          "main_internal_tests::runtime_proxy_backend::runtime_proxy_backend_shutdown_",
        label: "websocket-lifecycle",
      },
    ],
  },
  {
    suite: "continuation-http-precommit-transport",
    label: "continuation http precommit transport",
    filters: [
      {
        id: "continuation-http-precommit-transport",
        filter:
          "main_internal_tests::runtime_proxy_continuations::http_followups::runtime_proxy_http_precommit_transport_",
        label: "precommit-transport",
      },
    ],
  },
  {
    suite: "continuation-http-followups-affinity",
    label: "continuation http followups affinity",
    filters: [
      {
        id: "continuation-http-empty-session",
        filter:
          "main_internal_tests::runtime_proxy_continuations::http_followups::runtime_proxy_http_empty_session_previous_response_does_not_fresh_fallback",
        label: "empty-session",
      },
      {
        id: "continuation-http-previous-response",
        filter:
          "main_internal_tests::runtime_proxy_continuations::http_followups::runtime_proxy_http_message_followup_previous_response_does_not_fresh_fallback",
        label: "previous-response",
      },
      {
        id: "continuation-http-session-header",
        filter:
          "main_internal_tests::runtime_proxy_continuations::http_followups::runtime_proxy_http_message_followup_with_session_header_does_not_fresh_fallback",
        label: "session-header",
      },
    ],
  },
  {
    suite: "continuation-http-followups-rotation",
    label: "continuation http followups rotation",
    filters: [
      {
        id: "continuation-http-fresh-after-usage",
        filter:
          "main_internal_tests::runtime_proxy_continuations::http_followups::runtime_proxy_http_fresh_request_reaches_later_profile_after_usage_limit_chain",
        label: "fresh-after-usage",
      },
      {
        id: "continuation-http-quota-pool-exhaustion",
        filter:
          "main_internal_tests::runtime_proxy_continuations::http_followups::runtime_proxy_http_quota_tries_every_profile_before_final_429",
        label: "quota-pool-exhaustion",
      },
      {
        id: "continuation-http-keepalive-commit-boundary",
        filter:
          "main_internal_tests::runtime_proxy_continuations::http_followups::runtime_proxy_http_keepalive_",
        label: "keepalive-commit-boundary",
      },
      {
        id: "continuation-http-fresh-sse-preoutput-quota",
        filter:
          "main_internal_tests::runtime_proxy_continuations::http_followups::runtime_proxy_http_fresh_sse_quota_after_output_item_added_rotates_before_model_output",
        label: "fresh-sse-preoutput-quota",
      },
      {
        id: "continuation-http-session-quota",
        filter:
          "main_internal_tests::runtime_proxy_continuations::http_followups::runtime_proxy_http_message_followup_with_session_quota_requests_full_context_replay",
        label: "session-quota",
      },
      {
        id: "continuation-http-restarted-session-quota",
        filter:
          "main_internal_tests::runtime_proxy_continuations::http_followups::runtime_proxy_http_restarted_session_only_affinity_rotates_after_quota",
        label: "restarted-session-quota",
      },
      {
        id: "continuation-http-stale-session",
        filter:
          "main_internal_tests::runtime_proxy_continuations::http_followups::runtime_proxy_http_stale_session_binding_rotates_as_fresh",
        label: "stale-session",
      },
      {
        id: "continuation-http-transport-session-rotation",
        filter:
          "main_internal_tests::runtime_proxy_continuations::http_followups::runtime_proxy_http_transport_backoff_rotation_rebinds_soft_session",
        label: "transport-session-rotation",
      },
      {
        id: "continuation-http-transient-recovery",
        filter:
          "main_internal_tests::runtime_proxy_continuations::http_followups::runtime_proxy_http_waits_for_transient_profiles_then_starts_a_new_sweep",
        label: "transient-recovery",
      },
    ],
  },
  {
    suite: "continuation-http-followups-metadata",
    label: "continuation http followups metadata",
    filters: [
      {
        id: "continuation-http-turn-metadata",
        filter:
          "main_internal_tests::runtime_proxy_continuations::http_followups::runtime_proxy_http_message_followup_with_turn_metadata_session_does_not_fresh_fallback",
        label: "turn-metadata",
      },
      {
        id: "continuation-http-resume-metadata",
        filter:
          "main_internal_tests::runtime_proxy_continuations::http_followups::runtime_proxy_http_resume_continuation_preserves_metadata_headers_and_affinity",
        label: "resume-metadata",
      },
      {
        id: "continuation-http-memory-consolidation-metadata",
        filter:
          "main_internal_tests::runtime_proxy_continuations::http_memory_metadata::runtime_proxy_http_memory_consolidation_metadata_survives_precommit_rotation",
        label: "memory-consolidation-metadata",
      },
      {
        id: "continuation-http-journal-restart",
        filter:
          "main_internal_tests::runtime_proxy_continuations::http_followups::runtime_proxy_http_restart_recovers_previous_response_affinity_from_journal",
        label: "journal-restart",
      },
    ],
  },
  {
    suite: "continuation-http-tool-compact",
    label: "continuation http tool and compact",
    filters: [
      {
        id: "continuation-http-tool-compact",
        filter: "main_internal_tests::runtime_proxy_continuations::http_tool_and_compact::",
        label: "http-tool-and-compact",
      },
      {
        id: "continuation-http-compact-transparency",
        filter:
          "main_internal_tests::runtime_proxy_continuations::http_compact_transparency::",
        label: "http-compact-transparency",
      },
    ],
  },
  {
    suite: "continuation-http-backend-passthrough",
    label: "continuation http backend passthrough",
    filters: [
      {
        id: "continuation-http-backend-passthrough",
        filter: "main_internal_tests::runtime_proxy_continuations::http_backend_passthrough::",
        label: "http-backend-passthrough",
      },
    ],
  },
  {
    suite: "continuation-websocket-precommit",
    label: "continuation websocket precommit",
    filters: [
      {
        id: "continuation-websocket-precommit",
        filter: "main_internal_tests::runtime_proxy_continuations::websocket_precommit::",
        label: "websocket-precommit",
      },
      {
        id: "continuation-websocket-parallel-capacity",
        filter: "main_internal_tests::runtime_proxy_continuations::parallel_capacity::",
        label: "websocket-parallel-capacity",
      },
      {
        id: "continuation-websocket-pool-exhaustion",
        filter:
          "main_internal_tests::runtime_proxy_continuations::websocket_pool_exhaustion::",
        label: "websocket-pool-exhaustion",
      },
      {
        id: "continuation-websocket-recovery",
        filter: "main_internal_tests::runtime_proxy_continuations::websocket_recovery::",
        label: "websocket-recovery",
      },
    ],
  },
  {
    suite: "continuation-post-commit",
    label: "continuation post commit",
    filters: [
      {
        id: "continuation-post-commit",
        filter: "main_internal_tests::runtime_proxy_continuations::post_commit::",
        label: "post-commit",
      },
    ],
  },
        ];

export const RUNTIME_CI_BROAD_SHARD_FILTERS = RUNTIME_CI_WORKFLOW_SHARDS.flatMap(
  (shard) => shard.filters,
);

export const RUNTIME_STRESS_DEFAULT_WEIGHT_SECONDS = 1;

// Static duration hints keep broad runtime-stress shards balanced without
// depending on external CI telemetry at run time. Unknown tests use the default.
// Update from saved CI duration telemetry with:
// node scripts/ci/github-job-durations.mjs --runtime-stress-calibration --write-runtime-stress-hints < ci-job-durations.json
export const RUNTIME_STRESS_WEIGHT_HINTS = Object.freeze([
  {
    filter: "main_internal_tests::runtime_proxy_continuations::",
    weightSeconds: 5,
  },
    {
    filter: "main_internal_tests::runtime_proxy_selection_and_pressure::admission::compact::",
    weightSeconds: 5,
  },
  {
    filter: "main_internal_tests::runtime_proxy_selection_and_pressure::rotation::continuation_cleanup::",
    weightSeconds: 4,
  },
  {
    filter: "main_internal_tests::runtime_proxy_selection_and_pressure::doctor::",
    weightSeconds: 3,
  },
  {
    filter: "main_internal_tests::runtime_proxy_selection_and_pressure::state::",
    weightSeconds: 3,
  },
  {
    filter: "main_internal_tests::runtime_proxy_selection_and_pressure::persistence::",
    weightSeconds: 2,
  },
  {
    filter: "main_internal_tests::runtime_proxy_selection_and_pressure::health::",
    weightSeconds: 2,
  },
      {
    name: "runtime_doctor_summary_counts_recent_runtime_markers",
    weightSeconds: 7,
  },
  {
    name: "runtime_doctor_state_collects_persisted_degradation_and_orphans",
    weightSeconds: 9,
  },
  {
    name: "remove_all_profiles_clears_state_and_continuation_sidecars",
    weightSeconds: 7,
  },
  {
    name: "previous_response_release_preserves_session_and_compact_session_lineage_for_compact_followups",
    weightSeconds: 6,
  },
  {
    name: "runtime_state_save_scheduler_persists_latest_snapshot",
    weightSeconds: 4,
  },
  {
    name: "runtime_affinity_touch_lookups_do_not_requeue_persistence_before_interval",
    weightSeconds: 3,
  },
    {
    name: "runtime_previous_response_not_found_decision_matrix_stays_consistent",
    weightSeconds: 8,
  },
  {
    name: "auto_runtime_housekeeping_removes_runtime_garbage_without_touching_user_state",
    weightSeconds: 4,
  },
      {
    name: "previous_response_negative_cache_boundary_matrix_respects_threshold_and_expiry",
    weightSeconds: 5,
  },
  {
    name: "runtime_state_save_accepts_legacy_backoffs_without_last_good_backup",
    weightSeconds: 6,
  },
]);

export const RUNTIME_CI_TEST_CASES = [
  // Auth/quota recovery exercises shared background queue and persistence boundaries.
  {
    name: "probe_recovery_043714_authenticated_success_clears_stale_auth_penalty",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "probe_recovery_043714_ready_snapshot_releases_only_quota_quarantine",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "probe_recovery_043714_restart_revalidates_auth_despite_fresh_ready_snapshot",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "probe_recovery_043714_cached_ready_dto_cannot_clear_auth_or_newer_failures",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "probe_recovery_043714_ready_probe_preserves_independent_backoffs",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "probe_recovery_043714_failed_or_uninformative_probe_cannot_clear_auth",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "probe_recovery_043714_delayed_success_keeps_newer_quarantine_until_fresh_proof",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "quota_transition_043714_three_profiles_rotate_and_rejoin_after_both_window_resets",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "explicit_session_recovery_then_same_second_rebind_survives_stale_persistence",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "full_history_request_repairs_legacy_session_conflict_and_uses_ready_account",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "newer_live_session_conflict_is_not_erased_by_an_older_release_epoch",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "self_contained_session_request_rotates_away_from_known_exhausted_quota",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "responses_hard_affinity_auth_revalidated_before_replay_can_reuse_owner_04381",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "ready_profile_notification_interrupts_long_recovery_sleep_04381",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "expired_recovery_watchdog_does_not_reopen_a_ready_profile_sweep_04381",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "expired_recovery_watchdog_does_not_enter_admission_after_capacity_returns_04381",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "expired_recovery_watchdog_does_not_enqueue_after_capacity_returns_04381",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "queued_request_keeps_ingress_deadline_and_returns_504_before_upstream_04381",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "standard_retry_scope_stops_expired_work_without_penalizing_ready_profile_04381",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "recovery_watchdog_is_request_local_and_not_reset_by_retry_clones",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "recovery_watchdog_cancels_precommit_async_wait_instead_of_orphaning_it",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "saturated_pool_watchdog_leaves_quota_intact_and_next_request_usable",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "committed_stream_remains_readable_after_precommit_watchdog_expires",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "retryable_profile_cooldown_outliving_one_wait_epoch_does_not_surface_local_503",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "missing_content_type_capacity_must_not_commit_as_unary_success",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "missing_content_type_capacity_rotates_before_stream_commit",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "missing_content_type_streaming_success_keeps_upstream_header_absence",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "missing_content_type_unary_and_explicit_json_contracts_remain_buffered",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "missing_content_type_capacity_in_same_turn_retries_the_bound_profile",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "missing_content_type_capacity_after_output_is_never_replayed",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "missing_content_type_persistent_capacity_has_bounded_same_owner_retries",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "missing_content_type_capacity_preserves_retry_after_beyond_local_budget",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "delayed_capacity_after_http_headers_rotates_without_restart_or_failed_binding",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "delayed_capacity_with_one_ready_profile_recovers_and_keeps_session_usable",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "failed_sse_attempt_releases_slot_while_payload_is_retained",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "weekly_exhausted_profile_is_not_a_ready_quota_fallback",
    tags: [TAGS.parallelSafe],
  },
  {
    name: "fresh_live_quota_does_not_reuse_stale_exhausted_snapshot_reset",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "compact_precommit_blocks_retired_spark_with_hard_affinity_even_when_bypass_allowed",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "standard_precommit_blocks_retired_model_before_auto_redeem",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "compact_precommit_preserves_valid_model_hard_affinity_quota_bypass",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "fresh_responses_keep_recovering_after_multiple_provider_overload_sweeps",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "fresh_responses_keep_recovering_past_old_two_sweep_limit",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "fresh_responses_wait_for_rate_limit_pool_recovery_instead_of_leaking_429",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "probe_wait_ignores_lane_release_and_observes_prior_progress",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "suppressed_probe_refresh_notifies_without_queueing_work",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "profile_inflight_wait_distinguishes_prior_selection_and_release_notifications",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "owner_scoped_inflight_wait_ignores_another_profiles_release",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "responses_wait_past_old_admission_window_for_healthy_saturated_profile",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "responses_keep_waiting_after_capacity_epoch_while_quota_remains_positive",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "responses_rotate_around_saturated_current_when_another_profile_is_ready",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "standard_fresh_request_rotates_around_saturated_current_profile",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "scripted_noncompact_pool_overload_recovers_after_every_profile_temporarily_fails",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "runtime_proxy_websocket_fresh_overload_rotates_without_leaking_retryable_error",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "responses_wait_for_any_saturated_profile_and_reselect_after_release",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "runtime_proxy_pressure_mode_sheds_fresh_compact_requests_before_upstream",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "compact_capacity_saturation_retries_across_epoch_until_profile_relieves",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "compact_final_failure_logs_local_selection_terminal_reason",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "compact_final_failure_logs_overload_terminal_reason",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "compact_final_failure_logs_quota_terminal_reason",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "cold_start_candidate_probe_is_queued_without_blocking_selection",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "fresh_selection_retries_after_scheduled_cold_start_probe",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "sync_probe_pressure_mode_is_route_aware_for_background_queue_pressure",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "runtime_proxy_http_message_followup_with_session_quota_requests_full_context_replay",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "runtime_proxy_http_quota_signals_full_context_replay_for_tool_output_only_requests",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "runtime_proxy_websocket_post_compaction_turn_state_quota_replays_without_user_error",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "runtime_proxy_websocket_post_compaction_transport_close_recovers_on_ready_profile",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "websocket_previous_response_not_found_requires_stale_continuation_without_turn_state",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "websocket_reuse_watchdog_fresh_fallback_stays_blocked_for_locked_affinity",
    tags: SERIALIZED_TAGS,
  },
  {
    name: "runtime_proxy_websocket_previous_response_not_found_after_commit_passes_through",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "runtime_proxy_websocket_previous_response_not_found_after_prelude_surfaces_stale_continuation",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "runtime_proxy_http_invalid_previous_response_id_recovers_on_same_profile_once",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "runtime_proxy_http_invalid_previous_response_id_stops_after_one_recovery",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "runtime_proxy_http_stale_overlay_resume_after_restart_recovers_chain_once",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "runtime_proxy_http_invalid_previous_response_id_requires_owned_binding",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "runtime_proxy_http_sse_invalid_previous_response_id_recovers_once_without_rotation",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "runtime_proxy_websocket_invalid_previous_response_triggers_codex_full_context_replay",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "runtime_proxy_websocket_0_147_reconnect_invalid_previous_response_replays_full_context",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "runtime_proxy_websocket_0_149_reconnect_invalid_previous_response_replays_full_context",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "runtime_proxy_websocket_future_reconnect_invalid_previous_response_replays_full_context",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "runtime_proxy_websocket_owned_quota_replays_on_ready_profile",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "runtime_proxy_websocket_owned_quota_waits_for_busy_fallback_without_quota_leak",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "runtime_proxy_http_compact_previous_response_not_found_surfaces_stale_continuation",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "runtime_proxy_http_tool_output_with_session_surfaces_stale_continuation_without_fresh_retry",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "runtime_state_snapshot_save_retries_stale_continuation_generation",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "runtime_continuation_journal_preserves_concurrent_session_release",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "runtime_state_snapshot_retry_does_not_resurrect_released_response_binding",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "runtime_continuation_journal_does_not_resurrect_released_response_binding",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "runtime_continuation_journal_late_writer_cannot_restore_removed_owner",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "runtime_continuation_journal_late_writer_cannot_bind_recreated_profile",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "full_runtime_snapshot_save_keeps_recreated_registration_bindings",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "selected_runtime_snapshot_save_keeps_recreated_registration_bindings",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "runtime_continuation_journal_preserves_recreated_generation_after_removal",
    tags: CONTINUATION_TAGS,
  },
  {
    name: "runtime_continuation_journal_session_release_leaves_removed_pair_absent",
    tags: CONTINUATION_TAGS,
  },
];

function casesWithTag(tag) {
  return RUNTIME_CI_TEST_CASES.filter((testCase) => testCase.tags.includes(tag));
}

function testNamesWithTag(tag) {
  return casesWithTag(tag).map((testCase) => {
    if (!testCase.name) {
      throw new Error(`runtime CI manifest case ${testCase.id ?? testCase.label ?? testCase.filter} needs a test name for ${tag}`);
    }
    return testCase.name;
  });
}

function cargoFilterFor(testCase) {
  if (testCase.filter) {
    return testCase.filter;
  }
  return testCase.name;
}

export const RUNTIME_STRESS_SKIP_TESTS = testNamesWithTag(TAGS.stressSkip);
export const RUNTIME_STRESS_SERIALIZED_TESTS = testNamesWithTag(TAGS.stressSerialized);
export const RUNTIME_STRESS_CONTINUATION_TESTS = testNamesWithTag(TAGS.stressContinuation);
