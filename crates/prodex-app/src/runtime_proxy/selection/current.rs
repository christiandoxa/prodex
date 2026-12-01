use super::*;
use runtime_proxy_crate::{
    RuntimeOptimisticCurrentCandidateDecision, RuntimeOptimisticCurrentCandidateInput,
    RuntimeOptimisticCurrentCandidateSkipReason, runtime_optimistic_current_candidate_decision,
};

#[cfg(test)]
pub(crate) fn runtime_proxy_optimistic_current_candidate_for_route(
    shared: &RuntimeRotationProxyShared,
    excluded_profiles: &BTreeSet<String>,
    route_kind: RuntimeRouteKind,
) -> Result<Option<String>> {
    runtime_proxy_optimistic_current_candidate_for_route_with_selection(
        shared,
        excluded_profiles,
        route_kind,
        None,
        None,
    )
}

pub(super) fn runtime_proxy_optimistic_current_candidate_for_route_with_selection(
    shared: &RuntimeRotationProxyShared,
    excluded_profiles: &BTreeSet<String>,
    route_kind: RuntimeRouteKind,
    prompt_cache_key: Option<&str>,
    requested_model: Option<&str>,
) -> Result<Option<String>> {
    let pressure_mode = runtime_proxy_pressure_mode_active(shared);
    let prompt_cache_owner_profile = runtime_prompt_cache_bound_profile(prompt_cache_key);
    let profile_inflight = shared.lane_admission.profile_inflight_snapshot();
    let (
        current_profile,
        in_selection_backoff,
        circuit_open_until,
        inflight_count,
        health_score,
        performance_score,
        auth_failure_active,
        cached_usage_auth_entry,
        probe_cache_entry,
    ) = {
        let mut runtime = shared
            .runtime
            .lock()
            .map_err(|_| anyhow::anyhow!("runtime auto-rotate state is poisoned"))?;
        let now = Local::now().timestamp();
        prune_runtime_profile_selection_backoff(&mut runtime, now);

        if excluded_profiles.contains(&runtime.current_profile) {
            return Ok(None);
        }

        if !runtime
            .state
            .profiles
            .contains_key(&runtime.current_profile)
        {
            return Ok(None);
        }
        (
            runtime.current_profile.clone(),
            runtime_profile_in_selection_backoff(
                &runtime,
                &runtime.current_profile,
                route_kind,
                now,
            ),
            runtime_profile_route_circuit_open_until(
                &runtime,
                &runtime.current_profile,
                route_kind,
                now,
            ),
            runtime_profile_inflight_sort_key(&runtime.current_profile, &profile_inflight),
            runtime_profile_health_score(&runtime, &runtime.current_profile, now, route_kind),
            runtime_profile_route_performance_score(
                &runtime.profile_health,
                &runtime.current_profile,
                now,
                route_kind,
            ),
            runtime_profile_auth_failure_active_from_map(
                &runtime.profile_health,
                &runtime.current_profile,
                now,
            ),
            runtime
                .profile_usage_auth
                .get(&runtime.current_profile)
                .cloned(),
            runtime
                .profile_probe_cache
                .get(&runtime.current_profile)
                .cloned(),
        )
    };
    let has_alternative_quota_compatible_profile =
        runtime_has_route_ready_quota_fallback_for_model(
            shared,
            &current_profile,
            excluded_profiles,
            route_kind,
            requested_model,
        )?;
    let current_profile_quota_compatible = runtime_profile_cached_auth_summary_for_selection(
        cached_usage_auth_entry,
        probe_cache_entry,
    )
    .is_some_and(|summary| summary.quota_compatible);
    let (quota_summary, quota_source) = runtime_profile_quota_summary_for_route_with_model(
        shared,
        &current_profile,
        route_kind,
        requested_model,
    )?;
    let inflight_soft_limit =
        runtime_profile_inflight_soft_limit_for_shared(shared, route_kind, pressure_mode);
    if runtime_profile_inflight_hard_limited_for_context(
        shared,
        &current_profile,
        runtime_route_kind_inflight_context(route_kind),
    )? {
        runtime_proxy_log(
            shared,
            runtime_proxy_structured_log_message(
                "selection_skip_current",
                runtime_selection_log_fields_with_quota(
                    [
                        runtime_proxy_log_field("route", runtime_route_kind_label(route_kind)),
                        runtime_proxy_log_field("profile", current_profile.as_str()),
                        runtime_proxy_log_field("reason", "profile_inflight_saturated"),
                        runtime_proxy_log_field("inflight", inflight_count.to_string()),
                        runtime_proxy_log_field(
                            "hard_limit",
                            shared
                                .runtime_config
                                .tuning
                                .profile_inflight_hard_limit
                                .to_string(),
                        ),
                        runtime_proxy_log_field(
                            "quota_source",
                            runtime_selection_quota_source_label(quota_source),
                        ),
                    ],
                    quota_summary,
                ),
            ),
        );
        return Ok(None);
    }
    if let RuntimeOptimisticCurrentCandidateDecision::Skip(skip) =
        runtime_optimistic_current_candidate_decision(RuntimeOptimisticCurrentCandidateInput {
            current_profile: current_profile.as_str(),
            route_kind,
            auth_failure_active,
            in_selection_backoff,
            circuit_open: circuit_open_until.is_some(),
            health_score,
            performance_score,
            current_profile_quota_compatible,
            has_alternative_quota_compatible_profile,
            quota_summary: prodex_runtime_quota::runtime_selection_quota_summary_to_proxy(
                quota_summary,
            ),
            quota_source: quota_source.map(prodex_runtime_quota::runtime_quota_source_to_proxy),
            inflight_count,
            inflight_soft_limit,
            prompt_cache_key,
            prompt_cache_owner_profile: prompt_cache_owner_profile.as_deref(),
        })
    {
        let reason = skip.reason_label();
        if skip.reason == RuntimeOptimisticCurrentCandidateSkipReason::PromptCacheAffinity {
            runtime_proxy_log(
                shared,
                runtime_proxy_structured_log_message(
                    "selection_skip_current",
                    runtime_selection_log_fields_with_quota(
                        [
                            runtime_proxy_log_field("route", runtime_route_kind_label(route_kind)),
                            runtime_proxy_log_field("profile", current_profile.as_str()),
                            runtime_proxy_log_field("reason", reason),
                            runtime_proxy_log_field("inflight", inflight_count.to_string()),
                            runtime_proxy_log_field("health", health_score.to_string()),
                            runtime_proxy_log_field("performance", performance_score.to_string()),
                            runtime_proxy_log_field(
                                "quota_source",
                                runtime_selection_quota_source_label(quota_source),
                            ),
                        ],
                        quota_summary,
                    ),
                ),
            );
        } else if skip.include_quota_fields() {
            runtime_proxy_log(
                shared,
                runtime_proxy_structured_log_message(
                    "selection_skip_current",
                    runtime_selection_log_fields_with_quota(
                        [
                            runtime_proxy_log_field("route", runtime_route_kind_label(route_kind)),
                            runtime_proxy_log_field("profile", current_profile.as_str()),
                            runtime_proxy_log_field("reason", reason),
                            runtime_proxy_log_field("inflight", inflight_count.to_string()),
                            runtime_proxy_log_field("health", health_score.to_string()),
                            runtime_proxy_log_field("performance", performance_score.to_string()),
                            runtime_proxy_log_field("soft_limit", inflight_soft_limit.to_string()),
                            runtime_proxy_log_field(
                                "circuit_until",
                                circuit_open_until.unwrap_or_default().to_string(),
                            ),
                            runtime_proxy_log_field(
                                "quota_source",
                                runtime_selection_quota_source_label(quota_source),
                            ),
                        ],
                        quota_summary,
                    ),
                ),
            );
        } else {
            runtime_proxy_log(
                shared,
                runtime_proxy_structured_log_message(
                    "selection_skip_current",
                    [
                        runtime_proxy_log_field("route", runtime_route_kind_label(route_kind)),
                        runtime_proxy_log_field("profile", current_profile.as_str()),
                        runtime_proxy_log_field("reason", reason),
                    ],
                ),
            );
        }
        return Ok(None);
    }

    runtime_proxy_log(
        shared,
        runtime_proxy_structured_log_message(
            "selection_keep_current",
            runtime_selection_log_fields_with_quota(
                [
                    runtime_proxy_log_field("route", runtime_route_kind_label(route_kind)),
                    runtime_proxy_log_field("profile", current_profile.as_str()),
                    runtime_proxy_log_field("inflight", inflight_count.to_string()),
                    runtime_proxy_log_field("health", health_score.to_string()),
                    runtime_proxy_log_field("performance", performance_score.to_string()),
                    runtime_proxy_log_field(
                        "quota_source",
                        runtime_selection_quota_source_label(quota_source),
                    ),
                ],
                quota_summary,
            ),
        ),
    );
    if !reserve_runtime_profile_route_circuit_half_open_probe(shared, &current_profile, route_kind)?
    {
        runtime_proxy_log(
            shared,
            runtime_proxy_structured_log_message(
                "selection_skip_current",
                runtime_selection_log_fields_with_quota(
                    [
                        runtime_proxy_log_field("route", runtime_route_kind_label(route_kind)),
                        runtime_proxy_log_field("profile", current_profile.as_str()),
                        runtime_proxy_log_field("reason", "route_circuit_half_open_probe_wait"),
                        runtime_proxy_log_field("inflight", inflight_count.to_string()),
                        runtime_proxy_log_field("health", health_score.to_string()),
                        runtime_proxy_log_field("performance", performance_score.to_string()),
                        runtime_proxy_log_field(
                            "quota_source",
                            runtime_selection_quota_source_label(quota_source),
                        ),
                    ],
                    quota_summary,
                ),
            ),
        );
        return Ok(None);
    }
    Ok(Some(current_profile))
}
