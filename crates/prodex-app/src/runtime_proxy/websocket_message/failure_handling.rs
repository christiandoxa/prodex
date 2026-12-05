use super::*;
use runtime_proxy_crate::runtime_proxy_websocket_error_payload_text;
use std::time::Duration;

mod retry_recovery;
mod retryable_failures;

impl<'a> RuntimeWebsocketTextMessageFlow<'a> {
    fn websocket_failure_plan(
        &self,
        failure_class: runtime_proxy_crate::RuntimeWebsocketFailureClass,
        affinity_releasable: bool,
        inflight_saturated: bool,
        full_context_retry_available: bool,
        quota_fallback_available: bool,
        direct_current_fallback: bool,
    ) -> Result<runtime_proxy_crate::RuntimeWebsocketFailureDecisionPlan> {
        runtime_proxy_crate::runtime_websocket_failure_decision(
            runtime_proxy_crate::RuntimeWebsocketFailureDecisionInput {
                failure_class,
                stream_committed: false,
                hard_affinity: !affinity_releasable,
                affinity_releasable,
                inflight_saturated,
                full_context_retry_available,
                quota_fallback_available,
                direct_current_fallback,
                reuse_existing_session: false,
                precommit_transport_retry_allowed: false,
                reset_retry_index: direct_current_fallback,
            },
        )
        .map_err(|error| anyhow::anyhow!("WebSocket failure decision failed: {error:?}"))
    }

    pub(super) fn handle_direct_current_fallback_attempt(
        &mut self,
        reason: RuntimeWebsocketDirectCurrentFallbackReason,
        attempt: RuntimeWebsocketAttempt,
    ) -> Result<RuntimeWebsocketMessageLoopAction> {
        match attempt {
            RuntimeWebsocketAttempt::Delivered => Ok(RuntimeWebsocketMessageLoopAction::Finished),
            RuntimeWebsocketAttempt::MessageTooLarge { close_frame } => {
                self.handle_message_too_large(close_frame)
            }
            RuntimeWebsocketAttempt::QuotaBlocked {
                profile_name,
                payload,
            } => self.handle_direct_current_quota_blocked(profile_name, payload),
            RuntimeWebsocketAttempt::RateLimited {
                profile_name,
                payload,
                retry_after,
            } => self.handle_direct_current_rate_limited(profile_name, payload, retry_after),
            RuntimeWebsocketAttempt::AuthFailed {
                profile_name,
                payload,
            } => self.handle_direct_current_auth_failed(profile_name, payload),
            RuntimeWebsocketAttempt::Overloaded {
                profile_name,
                payload,
            } => self.handle_overloaded(profile_name, payload, Some(reason)),
            RuntimeWebsocketAttempt::Rejected {
                profile_name,
                payload,
            } => self.handle_upstream_rejected(profile_name, payload),
            RuntimeWebsocketAttempt::PreviousResponseNotFound {
                profile_name,
                payload,
                turn_state,
                invalid_previous_response_id,
            } => {
                if invalid_previous_response_id {
                    return self.handle_invalid_previous_response_id(profile_name, payload);
                }
                let action = self.handle_previous_response_not_found(
                    &profile_name,
                    turn_state,
                    Some("direct_current_profile_fallback"),
                    reason.previous_response_not_found_policy(),
                    false,
                )?;
                self.apply_previous_response_not_found_action(action, payload)
            }
            RuntimeWebsocketAttempt::TransportFailed {
                profile_name,
                stage,
            } => self.handle_direct_current_transport_failed(profile_name, stage),
            RuntimeWebsocketAttempt::ReuseWatchdogTripped { profile_name, .. } => {
                self.excluded_profiles.insert(profile_name);
                Ok(RuntimeWebsocketMessageLoopAction::Continue)
            }
            RuntimeWebsocketAttempt::LocalSelectionBlocked {
                profile_name,
                reason: block_reason,
            } => self.handle_local_selection_blocked(profile_name, block_reason, Some(reason)),
        }
    }

    pub(super) fn handle_candidate_attempt(
        &mut self,
        attempt: RuntimeWebsocketAttempt,
        turn_state_override: Option<&str>,
    ) -> Result<RuntimeWebsocketMessageLoopAction> {
        match attempt {
            RuntimeWebsocketAttempt::Delivered => Ok(RuntimeWebsocketMessageLoopAction::Finished),
            RuntimeWebsocketAttempt::MessageTooLarge { close_frame } => {
                self.handle_message_too_large(close_frame)
            }
            RuntimeWebsocketAttempt::QuotaBlocked {
                profile_name,
                payload,
            } => self.handle_candidate_quota_blocked(profile_name, payload),
            RuntimeWebsocketAttempt::RateLimited {
                profile_name,
                payload,
                retry_after,
            } => self.handle_candidate_rate_limited(profile_name, payload, retry_after),
            RuntimeWebsocketAttempt::AuthFailed {
                profile_name,
                payload,
            } => self.handle_candidate_auth_failed(profile_name, payload),
            RuntimeWebsocketAttempt::Overloaded {
                profile_name,
                payload,
            } => self.handle_overloaded(profile_name, payload, None),
            RuntimeWebsocketAttempt::Rejected {
                profile_name,
                payload,
            } => self.handle_upstream_rejected(profile_name, payload),
            RuntimeWebsocketAttempt::LocalSelectionBlocked {
                profile_name,
                reason,
            } => self.handle_local_selection_blocked(profile_name, reason, None),
            RuntimeWebsocketAttempt::ReuseWatchdogTripped {
                profile_name,
                event,
            } => self.handle_reuse_watchdog_tripped(profile_name, event, turn_state_override),
            RuntimeWebsocketAttempt::TransportFailed {
                profile_name,
                stage,
            } => self.handle_candidate_transport_failed(profile_name, stage),
            RuntimeWebsocketAttempt::PreviousResponseNotFound {
                profile_name,
                payload,
                turn_state,
                invalid_previous_response_id,
            } => {
                if invalid_previous_response_id {
                    return self.handle_invalid_previous_response_id(profile_name, payload);
                }
                let action = self.handle_previous_response_not_found(
                    &profile_name,
                    turn_state,
                    None,
                    RuntimePreviousResponseNotFoundPolicy::websocket(false, true),
                    true,
                )?;
                self.apply_previous_response_not_found_action(action, payload)
            }
        }
    }

    fn handle_message_too_large(
        &mut self,
        close_frame: tungstenite::protocol::CloseFrame,
    ) -> Result<RuntimeWebsocketMessageLoopAction> {
        // This ends only the WS transport. Existing response/session bindings
        // continue to own the native HTTP fallback request.
        self.websocket_session.close();
        self.local_socket.close(Some(close_frame))?;
        runtime_proxy_log(
            self.shared,
            format!(
                "request={} websocket_session={} websocket_message_too_large action=http_fallback",
                self.request_id, self.session_id
            ),
        );
        Ok(RuntimeWebsocketMessageLoopAction::Finished)
    }

    fn handle_invalid_previous_response_id(
        &mut self,
        profile_name: String,
        payload: RuntimeWebsocketErrorPayload,
    ) -> Result<RuntimeWebsocketMessageLoopAction> {
        let owner_matches = self.bound_profile.as_deref() == Some(profile_name.as_str());
        let owner_transport_generation =
            self.previous_response_id
                .as_deref()
                .and_then(|response_id| {
                    self.websocket_session
                        .response_transport_generation(response_id)
                });
        let transport_generation = self.websocket_session.transport_generation();
        let recovery_plan =
            runtime_proxy_crate::runtime_websocket_invalid_previous_response_recovery_plan(
                self.previous_response_id.is_some(),
                self.request_session_id.is_some(),
                owner_matches,
                owner_transport_generation.is_some(),
                owner_transport_generation
                    .is_some_and(|owner_generation| owner_generation == transport_generation),
                true,
                false,
            );
        let recovery_signal = recovery_plan.recovery_signal;
        if let Some(previous_response_id) = self.previous_response_id.as_deref() {
            clear_runtime_dead_response_bindings(
                self.shared,
                &profile_name,
                &[previous_response_id.to_string()],
                "invalid_previous_response_id",
            )?;
        }
        if recovery_signal {
            let _ = commit_runtime_proxy_profile_selection_with_policy(
                self.shared,
                &profile_name,
                RuntimeRouteKind::Websocket,
                false,
            )?;
        }
        let (payload, action) = if recovery_signal {
            (
                runtime_proxy_crate::runtime_translate_invalid_previous_response_websocket_error(
                    payload,
                ),
                "codex_full_context_retry_signal",
            )
        } else {
            (payload, "pass_through")
        };
        let (logical_provider, transport_provider_hash) =
            runtime_response_trace_provider_labels(self.shared, &profile_name);
        runtime_proxy_log(
            self.shared,
            runtime_proxy_structured_log_message(
                "invalid_previous_response_id",
                [
                    runtime_proxy_log_field("request", self.request_id.to_string()),
                    runtime_proxy_log_field("websocket_session", self.session_id.to_string()),
                    runtime_proxy_log_field("transport", "websocket"),
                    runtime_proxy_log_field(
                        "owner_transport_generation",
                        owner_transport_generation
                            .map(|generation| generation.to_string())
                            .unwrap_or_else(|| "unknown".to_string()),
                    ),
                    runtime_proxy_log_field(
                        "transport_generation",
                        transport_generation.to_string(),
                    ),
                    runtime_proxy_log_field(
                        "previous_response_id_hash",
                        runtime_proxy_crate::runtime_proxy_identifier_hash(
                            self.previous_response_id.as_deref(),
                        ),
                    ),
                    runtime_proxy_log_field(
                        "owner_profile_hash",
                        runtime_proxy_crate::runtime_proxy_identifier_hash(
                            self.bound_profile.as_deref(),
                        ),
                    ),
                    runtime_proxy_log_field(
                        "failing_profile_hash",
                        runtime_proxy_crate::runtime_proxy_identifier_hash(Some(&profile_name)),
                    ),
                    runtime_proxy_log_field("logical_provider", logical_provider),
                    runtime_proxy_log_field("transport_provider_hash", transport_provider_hash),
                    runtime_proxy_log_field(
                        "session_id_hash",
                        runtime_proxy_crate::runtime_proxy_identifier_hash(
                            self.request_session_id.as_deref(),
                        ),
                    ),
                    runtime_proxy_log_field(
                        "thread_id_hash",
                        runtime_proxy_crate::runtime_proxy_identifier_hash(
                            runtime_proxy_crate::runtime_request_thread_id(&self.handshake_request)
                                .as_deref(),
                        ),
                    ),
                    runtime_proxy_log_field(
                        "turn_id_hash",
                        runtime_proxy_crate::runtime_proxy_identifier_hash(
                            runtime_proxy_crate::runtime_request_turn_id(&self.handshake_request)
                                .as_deref(),
                        ),
                    ),
                    runtime_proxy_log_field("retry_attempt", "0"),
                    runtime_proxy_log_field("rotation_generation", "0"),
                    runtime_proxy_log_field(
                        "compaction_generation",
                        runtime_proxy_crate::runtime_request_compaction_generation(
                            &self.handshake_request,
                        )
                        .map(|generation| generation.to_string())
                        .unwrap_or_else(|| "none".to_string()),
                    ),
                    runtime_proxy_log_field("full_context_request", "false"),
                    runtime_proxy_log_field("stream_committed", "false"),
                    runtime_proxy_log_field(
                        "chain_reuse_reason",
                        match recovery_plan.chain_reuse_reason {
                            runtime_proxy_crate::RuntimeWebsocketChainReuseReason::UpstreamReconnect => {
                                "upstream_websocket_reconnect"
                            }
                            runtime_proxy_crate::RuntimeWebsocketChainReuseReason::BoundProfileAffinity => {
                                "bound_profile_affinity"
                            }
                            runtime_proxy_crate::RuntimeWebsocketChainReuseReason::UnboundPreviousResponse => {
                                "unbound_previous_response"
                            }
                        },
                    ),
                    runtime_proxy_log_field("action", action),
                    runtime_proxy_log_field("compatibility_gate", recovery_signal.to_string()),
                ],
            ),
        );
        self.handle_upstream_rejected(profile_name, payload)
    }

    fn handle_upstream_rejected(
        &mut self,
        profile_name: String,
        payload: RuntimeWebsocketErrorPayload,
    ) -> Result<RuntimeWebsocketMessageLoopAction> {
        runtime_proxy_log(
            self.shared,
            format!(
                "request={} websocket_session={} upstream_rejected profile_hash={} action=pass_through",
                self.request_id,
                self.session_id,
                runtime_proxy_crate::runtime_proxy_identifier_hash(Some(&profile_name)),
            ),
        );
        forward_runtime_proxy_websocket_error(&mut *self.local_socket, &payload)?;
        Ok(RuntimeWebsocketMessageLoopAction::Finished)
    }

    fn quota_recovery_availability(
        &mut self,
        profile_name: &str,
        affinity_releasable: bool,
    ) -> Result<(bool, bool)> {
        if affinity_releasable {
            Ok((false, self.prepare_quota_fallback(profile_name)?))
        } else {
            Ok((self.full_context_retry_available(profile_name)?, false))
        }
    }

    fn apply_quota_affinity_release(
        &mut self,
        profile_name: &str,
        release_affinity: bool,
        clear_affinity: bool,
    ) -> Result<bool> {
        if !release_affinity {
            return Ok(false);
        }
        let released = self.release_quota_blocked_affinity(profile_name)?;
        if clear_affinity {
            self.clear_profile_affinity(profile_name, true);
        }
        Ok(released)
    }

    pub(super) fn handle_candidate_quota_blocked(
        &mut self,
        profile_name: String,
        payload: RuntimeWebsocketErrorPayload,
    ) -> Result<RuntimeWebsocketMessageLoopAction> {
        let quota_message = extract_runtime_proxy_quota_message_from_websocket_payload(&payload);
        runtime_proxy_log(
            self.shared,
            format!(
                "request={} websocket_session={} quota_blocked profile={}",
                self.request_id, self.session_id, profile_name
            ),
        );
        mark_runtime_profile_quota_quarantine(
            self.shared,
            &profile_name,
            RuntimeRouteKind::Websocket,
            quota_message.as_deref(),
        )?;
        let affinity_releasable = self.quota_blocked_affinity_is_releasable(
            &profile_name,
            self.request_requires_previous_response_affinity,
        );
        if !affinity_releasable
            && self.try_rotate_quota_turn_state_full_context(&profile_name, payload.clone())?
        {
            return Ok(RuntimeWebsocketMessageLoopAction::Continue);
        }
        let (full_context_retry_available, quota_fallback_available) =
            self.quota_recovery_availability(&profile_name, affinity_releasable)?;
        let plan = self.websocket_failure_plan(
            runtime_proxy_crate::RuntimeWebsocketFailureClass::QuotaBlocked,
            affinity_releasable,
            false,
            full_context_retry_available,
            quota_fallback_available,
            false,
        )?;
        match plan.action {
            runtime_proxy_crate::RuntimeWebsocketFailureAction::FullContextRetry => {
                if self.try_signal_quota_full_context_retry(&profile_name)? {
                    return Ok(RuntimeWebsocketMessageLoopAction::Finished);
                }
            }
            runtime_proxy_crate::RuntimeWebsocketFailureAction::PassThrough => {}
            runtime_proxy_crate::RuntimeWebsocketFailureAction::Rotate
            | runtime_proxy_crate::RuntimeWebsocketFailureAction::Continue => {
                let released_affinity = self.apply_quota_affinity_release(
                    &profile_name,
                    plan.release_affinity,
                    plan.clear_affinity,
                )?;
                if released_affinity {
                    runtime_proxy_log(
                        self.shared,
                        format!(
                            "request={} websocket_session={} quota_blocked_affinity_released profile={}",
                            self.request_id, self.session_id, profile_name
                        ),
                    );
                }
                if plan.exclude_profile {
                    self.excluded_profiles.insert(profile_name);
                }
                if plan.store_last_failure {
                    self.last_failure = Some((
                        RuntimeUpstreamFailureResponse::Websocket(payload),
                        plan.last_failure_retryable,
                    ));
                }
                return Ok(RuntimeWebsocketMessageLoopAction::Continue);
            }
            action => {
                return Err(anyhow::anyhow!(
                    "invalid quota WebSocket failure action {action:?}"
                ));
            }
        }
        if matches!(
            plan.action,
            runtime_proxy_crate::RuntimeWebsocketFailureAction::FullContextRetry
                | runtime_proxy_crate::RuntimeWebsocketFailureAction::PassThrough
        ) {
            runtime_proxy_log(
                self.shared,
                format!(
                    "request={} websocket_session={} upstream_usage_limit_passthrough route=websocket profile={} reason=hard_affinity affinity_releasable={affinity_releasable} full_context_retry_available={full_context_retry_available} quota_fallback_available={quota_fallback_available}",
                    self.request_id, self.session_id, profile_name
                ),
            );
            forward_runtime_proxy_websocket_error(&mut *self.local_socket, &payload)?;
            return Ok(RuntimeWebsocketMessageLoopAction::Finished);
        }
        Err(anyhow::anyhow!("quota WebSocket failure plan fell through"))
    }

    pub(super) fn handle_overloaded(
        &mut self,
        profile_name: String,
        payload: RuntimeWebsocketErrorPayload,
        direct_current_reason: Option<RuntimeWebsocketDirectCurrentFallbackReason>,
    ) -> Result<RuntimeWebsocketMessageLoopAction> {
        let via_suffix = if direct_current_reason.is_some() {
            " via=direct_current_profile_fallback"
        } else {
            ""
        };
        let overload_message =
            extract_runtime_proxy_overload_message_from_websocket_payload(&payload);
        runtime_proxy_log(
            self.shared,
            format!(
                "request={} websocket_session={} upstream_overloaded route=websocket profile={}{} message={}",
                self.request_id,
                self.session_id,
                profile_name,
                via_suffix,
                overload_message.as_deref().unwrap_or("-"),
            ),
        );
        let affinity_releasable = !self.candidate_has_hard_affinity(&profile_name);
        let full_context_retry_available = if affinity_releasable {
            false
        } else {
            self.full_context_retry_available(&profile_name)?
        };
        let plan = self.websocket_failure_plan(
            runtime_proxy_crate::RuntimeWebsocketFailureClass::Overloaded,
            affinity_releasable,
            false,
            full_context_retry_available,
            true,
            direct_current_reason.is_some(),
        )?;
        if plan.mark_backoff {
            self.mark_overload_backoff(&profile_name)?;
        }
        if direct_current_reason.is_none() {
            self.saw_overload_failure |= plan.record_overload_failure;
        }
        match plan.action {
            runtime_proxy_crate::RuntimeWebsocketFailureAction::FullContextRetry => {
                let released_affinity = release_runtime_retryable_failure_affinity(
                    self.shared,
                    &profile_name,
                    self.previous_response_id.as_deref(),
                    self.request_turn_state.as_deref(),
                    self.request_session_id.as_deref(),
                    "overload_full_context_retry",
                )?;
                self.send_full_context_retry_signal(
                    &profile_name,
                    "upstream_overload_full_context_retry_signal",
                    released_affinity,
                )?;
                return Ok(RuntimeWebsocketMessageLoopAction::Finished);
            }
            runtime_proxy_crate::RuntimeWebsocketFailureAction::PassThrough => {
                runtime_proxy_log(
                    self.shared,
                    format!(
                        "request={} websocket_session={} upstream_overload_passthrough route=websocket profile={} reason=hard_affinity{}",
                        self.request_id, self.session_id, profile_name, via_suffix
                    ),
                );
                forward_runtime_proxy_websocket_error(&mut *self.local_socket, &payload)?;
                return Ok(RuntimeWebsocketMessageLoopAction::Finished);
            }
            runtime_proxy_crate::RuntimeWebsocketFailureAction::Rotate
            | runtime_proxy_crate::RuntimeWebsocketFailureAction::Continue => {}
            action => {
                return Err(anyhow::anyhow!(
                    "invalid overload WebSocket failure action {action:?}"
                ));
            }
        }
        if plan.exclude_profile {
            self.excluded_profiles.insert(profile_name);
        }
        if plan.store_last_failure {
            self.last_failure = Some((
                RuntimeUpstreamFailureResponse::Websocket(payload),
                plan.last_failure_retryable,
            ));
        }
        Ok(RuntimeWebsocketMessageLoopAction::Continue)
    }

    pub(super) fn handle_local_selection_blocked(
        &mut self,
        profile_name: String,
        reason: &'static str,
        direct_current_reason: Option<RuntimeWebsocketDirectCurrentFallbackReason>,
    ) -> Result<RuntimeWebsocketMessageLoopAction> {
        if direct_current_reason.is_none() {
            runtime_proxy_log(
                self.shared,
                format!(
                    "request={} websocket_session={} local_selection_blocked profile={} reason={}",
                    self.request_id, self.session_id, profile_name, reason
                ),
            );
        }
        let via_suffix = if direct_current_reason.is_some() {
            " via=direct_current_profile_fallback"
        } else {
            ""
        };
        let reset_previous_response_retry_index = direct_current_reason.is_none_or(
            RuntimeWebsocketDirectCurrentFallbackReason::reset_previous_response_retry_index_on_local_block,
        );
        let affinity_releasable = !self.candidate_has_hard_affinity(&profile_name);
        let inflight_saturated = reason == "profile_inflight_saturated";
        let full_context_retry_available = if affinity_releasable || inflight_saturated {
            false
        } else {
            self.full_context_retry_available(&profile_name)?
        };
        let plan = self.websocket_failure_plan(
            runtime_proxy_crate::RuntimeWebsocketFailureClass::LocalSelectionBlocked,
            affinity_releasable,
            inflight_saturated,
            full_context_retry_available,
            true,
            direct_current_reason.is_some(),
        )?;
        if plan.mark_backoff {
            mark_runtime_profile_retry_backoff(self.shared, &profile_name)?;
        }
        match plan.action {
            runtime_proxy_crate::RuntimeWebsocketFailureAction::FullContextRetry => {
                let released_affinity = release_runtime_retryable_failure_affinity(
                    self.shared,
                    &profile_name,
                    self.previous_response_id.as_deref(),
                    self.request_turn_state.as_deref(),
                    self.request_session_id.as_deref(),
                    "local_selection_full_context_retry",
                )?;
                self.send_full_context_retry_signal(
                    &profile_name,
                    "local_selection_full_context_retry_signal",
                    released_affinity,
                )?;
                return Ok(RuntimeWebsocketMessageLoopAction::Finished);
            }
            runtime_proxy_crate::RuntimeWebsocketFailureAction::PassThrough => {
                send_runtime_proxy_websocket_error(
                    &mut *self.local_socket,
                    503,
                    "service_unavailable",
                    runtime_proxy_local_selection_failure_message(),
                )?;
                return Ok(RuntimeWebsocketMessageLoopAction::Finished);
            }
            runtime_proxy_crate::RuntimeWebsocketFailureAction::Rotate
            | runtime_proxy_crate::RuntimeWebsocketFailureAction::Continue => {}
            action => {
                return Err(anyhow::anyhow!(
                    "invalid local-pressure WebSocket failure action {action:?}"
                ));
            }
        }
        let released_affinity = if plan.clear_affinity {
            let released_affinity = self.release_quota_blocked_affinity(&profile_name)?;
            self.clear_profile_affinity(&profile_name, reset_previous_response_retry_index);
            released_affinity
        } else {
            false
        };
        if released_affinity {
            runtime_proxy_log(
                self.shared,
                format!(
                    "request={} websocket_session={} quota_blocked_affinity_released profile={} reason={}{}",
                    self.request_id, self.session_id, profile_name, reason, via_suffix
                ),
            );
        }
        if plan.exclude_profile {
            self.excluded_profiles.insert(profile_name);
        }
        Ok(RuntimeWebsocketMessageLoopAction::Continue)
    }
}

#[cfg(test)]
#[path = "../../../tests/src/runtime_proxy/websocket_message/failure_handling.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../tests/src/runtime_proxy/websocket_message/failure_state.rs"]
mod failure_state_tests;
