use super::*;

use runtime_proxy_crate::{
    runtime_buffered_response_metadata, runtime_forward_text_response_headers,
    runtime_response_header_value, runtime_responses_should_inspect_sse,
    runtime_sse_forwarding_commit_detail,
};
pub(crate) use runtime_proxy_crate::{
    runtime_token_usage_event_is_live, runtime_token_usage_event_is_loggable,
};

#[path = "response_forwarding/sse_tap.rs"]
mod sse_tap;
#[path = "response_forwarding/streaming_writer.rs"]
mod streaming_writer;

pub(crate) use sse_tap::{RuntimeSseTapReader, RuntimeSseTapReaderInit};
pub(crate) use streaming_writer::write_runtime_streaming_response;

pub(super) fn handle_runtime_responses_precommit_transport_error(
    shared: &RuntimeRotationProxyShared,
    profile_name: &str,
    stage: &'static str,
    err: anyhow::Error,
) -> Result<RuntimeResponsesAttempt> {
    note_runtime_profile_transport_failure(
        shared,
        profile_name,
        RuntimeRouteKind::Responses,
        stage,
        &err,
    );
    if is_runtime_proxy_transport_failure(&err) {
        return Ok(RuntimeResponsesAttempt::TransportFailed {
            profile_name: profile_name.to_string(),
            stage,
        });
    }
    Err(err)
}

pub(super) async fn forward_runtime_proxy_response(
    response: reqwest::Response,
    prelude: Vec<u8>,
) -> Result<tiny_http::ResponseBox> {
    let parts = buffer_runtime_proxy_async_response_parts(response, prelude).await?;
    Ok(build_runtime_proxy_response_from_parts(parts))
}

pub(super) async fn forward_runtime_proxy_response_with_limit(
    response: reqwest::Response,
    prelude: Vec<u8>,
    max_bytes: usize,
) -> Result<tiny_http::ResponseBox> {
    let parts =
        buffer_runtime_proxy_async_response_parts_with_limit(response, prelude, max_bytes).await?;
    Ok(build_runtime_proxy_response_from_parts(parts))
}

pub(crate) struct RuntimeResponsesSuccessContext<'a> {
    pub(crate) request_id: u64,
    pub(crate) request_model_name: Option<&'a str>,
    pub(crate) request_streaming: bool,
    pub(crate) request_previous_response_id: Option<&'a str>,
    pub(crate) request_prompt_cache_key: Option<&'a str>,
    pub(crate) request_session_id: Option<&'a str>,
    pub(crate) request_thread_id: Option<&'a str>,
    pub(crate) request_turn_id: Option<&'a str>,
    pub(crate) request_turn_state: Option<&'a str>,
    pub(crate) turn_state_override: Option<&'a str>,
    pub(crate) selection_attempt: usize,
    pub(crate) retry_number: usize,
    pub(crate) request_compaction_generation: Option<u64>,
    pub(crate) shared: &'a RuntimeRotationProxyShared,
    pub(crate) profile_name: &'a str,
    pub(crate) inflight_guard: RuntimeProfileInFlightGuard,
}

pub(crate) async fn prepare_runtime_proxy_responses_success(
    context: RuntimeResponsesSuccessContext<'_>,
    response: reqwest::Response,
) -> Result<RuntimeResponsesAttempt> {
    let RuntimeResponsesSuccessContext {
        request_id,
        request_model_name,
        request_streaming,
        request_previous_response_id,
        request_prompt_cache_key,
        request_session_id,
        request_thread_id,
        request_turn_id,
        request_turn_state,
        turn_state_override,
        selection_attempt,
        retry_number,
        request_compaction_generation,
        shared,
        profile_name,
        inflight_guard,
    } = context;

    let response_header_turn_state =
        runtime_proxy_header_value(response.headers(), "x-codex-turn-state");
    let response_content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok());
    let is_sse = runtime_responses_should_inspect_sse(response_content_type, request_streaming);
    runtime_proxy_log(
        shared,
        format!(
            "request={request_id} transport=http prepare_success profile={profile_name} sse={is_sse} request_streaming={request_streaming} content_type_present={} turn_state_present={}",
            response_content_type.is_some(),
            response_header_turn_state.is_some()
        ),
    );
    if !is_sse {
        let buffered_started_at = Instant::now();
        let parts = buffer_runtime_proxy_async_response_parts(response, Vec::new()).await?;
        remember_runtime_successful_previous_response_owner(
            shared,
            profile_name,
            request_previous_response_id,
            RuntimeRouteKind::Responses,
        )?;
        remember_runtime_session_id(
            shared,
            profile_name,
            request_session_id,
            RuntimeRouteKind::Responses,
        )?;
        let response_turn_state = response_header_turn_state
            .or_else(|| turn_state_override.map(str::to_string))
            .or_else(|| extract_runtime_turn_state_from_body_bytes(&parts.body));
        remember_runtime_turn_state(
            shared,
            profile_name,
            response_turn_state.as_deref(),
            RuntimeRouteKind::Responses,
        )?;
        let response_metadata = runtime_buffered_response_metadata(
            parts.status,
            parts
                .headers
                .iter()
                .map(|(name, value)| (name.as_str(), value.as_slice())),
            parts.body.len(),
        );
        runtime_proxy_log(
            shared,
            format!(
                "request={request_id} transport=http buffered_response_complete profile={profile_name} phase=responses_unary status={} content_type={} body_bytes={} elapsed_ms={}",
                response_metadata.status,
                response_metadata.content_type.unwrap_or("-"),
                response_metadata.body_bytes,
                buffered_started_at.elapsed().as_millis(),
            ),
        );
        let response_ids = extract_runtime_response_ids_from_body_bytes(&parts.body);
        log_runtime_responses_continuation_trace(
            shared,
            RuntimeResponsesContinuationTrace {
                request_id,
                profile_name,
                session_id: request_session_id,
                thread_id: request_thread_id,
                turn_id: request_turn_id,
                turn_state: request_turn_state,
                previous_response_id: request_previous_response_id,
                returned_response_id: response_ids.first().map(String::as_str),
                rotation_generation: selection_attempt,
                retry_number,
                compaction_generation: request_compaction_generation,
                stream_committed: true,
            },
        );
        if !response_ids.is_empty() {
            remember_runtime_response_ids_with_turn_state(
                shared,
                profile_name,
                &response_ids,
                response_turn_state.as_deref(),
                RuntimeRouteKind::Responses,
            )?;
        }
        log_runtime_token_usage(RuntimeTokenUsageLog {
            shared,
            request_id,
            transport: "http",
            profile_name,
            source: "responses_unary",
            prompt_cache_key: request_prompt_cache_key,
            model_name: request_model_name,
            usage: extract_runtime_token_usage_from_body_bytes(&parts.body),
            generation_ms: None,
        });
        if !response_ids.is_empty() && response_turn_state.is_some() {
            let _ = release_runtime_compact_lineage(
                shared,
                profile_name,
                request_session_id,
                request_turn_state,
                "response_committed",
            );
        }
        return Ok(RuntimeResponsesAttempt::Success {
            profile_name: profile_name.to_string(),
            response: RuntimeResponsesReply::Buffered(parts),
        });
    }

    let status = response.status().as_u16();
    let headers = runtime_forward_text_response_headers(
        response
            .headers()
            .iter()
            .filter_map(|(name, value)| value.to_str().ok().map(|value| (name.as_str(), value))),
    );

    let prefetch = RuntimePrefetchStream::spawn(
        response,
        Arc::clone(&shared.async_runtime),
        shared.log_path.clone(),
        request_id,
        &shared.runtime_config,
    );
    let (lookahead, prefetch) =
        match inspect_runtime_sse_lookahead_async(prefetch, shared.log_path.clone(), request_id)
            .await
        {
            Ok(result) => result,
            Err(err) => {
                return handle_runtime_responses_precommit_transport_error(
                    shared,
                    profile_name,
                    "responses_sse_lookahead",
                    err,
                );
            }
        };

    let (prelude, response_ids, lookahead_turn_state) = match lookahead {
        RuntimeSseInspection::Commit {
            prelude,
            response_ids,
            turn_state,
        } => {
            let detail = runtime_sse_forwarding_commit_detail(prelude.len(), response_ids.len());
            runtime_proxy_log(
                shared,
                format!(
                    "request={request_id} transport=http sse_commit profile={profile_name} prelude_bytes={} response_ids={}",
                    detail.prelude_bytes, detail.response_id_count
                ),
            );
            (prelude, response_ids, turn_state)
        }
        RuntimeSseInspection::QuotaBlocked(prelude) => {
            runtime_proxy_log(
                shared,
                format!(
                    "request={request_id} transport=http sse_quota_blocked profile={profile_name} prelude_bytes={}",
                    prelude.len()
                ),
            );
            // The upstream attempt has failed. Retaining its payload must not
            // retain admission capacity while the retry loop selects a profile.
            drop(inflight_guard);
            return Ok(RuntimeResponsesAttempt::QuotaBlocked {
                profile_name: profile_name.to_string(),
                response: RuntimeResponsesReply::Streaming(RuntimeStreamingResponse {
                    status,
                    headers: headers.clone(),
                    body: Box::new(prefetch.into_reader(prelude)?),
                    request_id,
                    profile_name: profile_name.to_string(),
                    log_path: shared.log_path.clone(),
                    shared: shared.clone(),
                    _inflight_guard: None,
                }),
            });
        }
        RuntimeSseInspection::RateLimited {
            prelude,
            retry_after,
        } => {
            runtime_proxy_log(
                shared,
                format!(
                    "request={request_id} transport=http sse_rate_limited profile={profile_name} prelude_bytes={} retry_after_ms={}",
                    prelude.len(),
                    retry_after.map_or(0, |delay| delay.as_millis()),
                ),
            );
            // The upstream attempt has failed. Retaining its payload must not
            // retain admission capacity while the retry loop selects a profile.
            drop(inflight_guard);
            return Ok(RuntimeResponsesAttempt::RateLimited {
                profile_name: profile_name.to_string(),
                response: RuntimeResponsesReply::Streaming(RuntimeStreamingResponse {
                    status,
                    headers: headers.clone(),
                    body: Box::new(prefetch.into_reader(prelude)?),
                    request_id,
                    profile_name: profile_name.to_string(),
                    log_path: shared.log_path.clone(),
                    shared: shared.clone(),
                    _inflight_guard: None,
                }),
                retry_after: retry_after.or_else(|| {
                    runtime_proxy_crate::runtime_retry_after_from_headers(
                        headers
                            .iter()
                            .map(|(name, value)| (name.as_str(), value.as_bytes())),
                    )
                }),
            });
        }
        RuntimeSseInspection::Overloaded(prelude) => {
            let retry_after = runtime_proxy_crate::runtime_retry_after_from_headers(
                headers
                    .iter()
                    .map(|(name, value)| (name.as_str(), value.as_bytes())),
            )
            .or_else(|| {
                let mut line = Vec::new();
                let mut data = Vec::new();
                let mut advice = None;
                let mut found_overload = false;
                let mut observe = |event: runtime_proxy_crate::RuntimeParsedSseEvent| {
                    if event.overloaded && !found_overload {
                        advice = event.retry_after;
                        found_overload = true;
                    }
                };
                runtime_proxy_crate::runtime_sse_consume_chunk(
                    &mut line,
                    &mut data,
                    runtime_proxy_crate::runtime_sse_without_initial_bom(&prelude),
                    &mut observe,
                );
                runtime_proxy_crate::runtime_sse_finish_pending(&mut line, &mut data, observe);
                advice
            });
            runtime_proxy_log(
                shared,
                format!(
                    "request={request_id} transport=http sse_overloaded profile={profile_name} prelude_bytes={}",
                    prelude.len()
                ),
            );
            // The upstream attempt has failed. Retaining its payload must not
            // retain admission capacity while the retry loop selects a profile.
            drop(inflight_guard);
            return Ok(RuntimeResponsesAttempt::Overloaded {
                profile_name: profile_name.to_string(),
                retry_after,
                response: RuntimeResponsesReply::Streaming(RuntimeStreamingResponse {
                    status,
                    headers: headers.clone(),
                    body: Box::new(prefetch.into_reader(prelude)?),
                    request_id,
                    profile_name: profile_name.to_string(),
                    log_path: shared.log_path.clone(),
                    shared: shared.clone(),
                    _inflight_guard: None,
                }),
            });
        }
        RuntimeSseInspection::PreviousResponseNotFound(prelude) => {
            let invalid_previous_response_id =
                runtime_proxy_crate::runtime_sse_body_is_invalid_previous_response_id(&prelude);
            runtime_proxy_log(
                shared,
                format!(
                    "request={request_id} transport=http route=responses previous_response_not_found profile={profile_name} stage=sse_prelude prelude_bytes={}",
                    prelude.len()
                ),
            );
            return Ok(RuntimeResponsesAttempt::PreviousResponseNotFound {
                profile_name: profile_name.to_string(),
                response: RuntimeResponsesReply::Streaming(RuntimeStreamingResponse {
                    status,
                    headers: headers.clone(),
                    body: Box::new(prefetch.into_reader(prelude)?),
                    request_id,
                    profile_name: profile_name.to_string(),
                    log_path: shared.log_path.clone(),
                    shared: shared.clone(),
                    _inflight_guard: Some(inflight_guard),
                }),
                turn_state: response_header_turn_state,
                invalid_previous_response_id,
            });
        }
    };
    remember_runtime_successful_previous_response_owner(
        shared,
        profile_name,
        request_previous_response_id,
        RuntimeRouteKind::Responses,
    )?;
    remember_runtime_session_id(
        shared,
        profile_name,
        request_session_id,
        RuntimeRouteKind::Responses,
    )?;
    let response_turn_state = response_header_turn_state
        .or_else(|| turn_state_override.map(str::to_string))
        .or(lookahead_turn_state);
    remember_runtime_turn_state(
        shared,
        profile_name,
        response_turn_state.as_deref(),
        RuntimeRouteKind::Responses,
    )?;
    remember_runtime_response_ids_with_turn_state(
        shared,
        profile_name,
        &response_ids,
        response_turn_state.as_deref(),
        RuntimeRouteKind::Responses,
    )?;
    log_runtime_responses_continuation_trace(
        shared,
        RuntimeResponsesContinuationTrace {
            request_id,
            profile_name,
            session_id: request_session_id,
            thread_id: request_thread_id,
            turn_id: request_turn_id,
            turn_state: request_turn_state,
            previous_response_id: request_previous_response_id,
            returned_response_id: response_ids.first().map(String::as_str),
            rotation_generation: selection_attempt,
            retry_number,
            compaction_generation: request_compaction_generation,
            stream_committed: true,
        },
    );
    if !response_ids.is_empty() && response_turn_state.is_some() {
        let _ = release_runtime_compact_lineage(
            shared,
            profile_name,
            request_session_id,
            request_turn_state,
            "response_committed",
        );
    }

    let reader = prefetch.into_reader(prelude.clone())?;
    let reader = RuntimeSseTapReader::new(
        reader,
        RuntimeSseTapReaderInit {
            shared: shared.clone(),
            profile_name: profile_name.to_string(),
            prelude: &prelude,
            remembered_response_ids: &response_ids,
            request_previous_response_id,
            turn_state: response_turn_state.as_deref(),
            request_id,
            prompt_cache_key: request_prompt_cache_key,
            model_name: request_model_name,
        },
    );
    let response = RuntimeResponsesAttempt::Success {
        profile_name: profile_name.to_string(),
        response: RuntimeResponsesReply::Streaming(RuntimeStreamingResponse {
            status,
            headers,
            body: Box::new(reader),
            request_id,
            profile_name: profile_name.to_string(),
            log_path: shared.log_path.clone(),
            shared: shared.clone(),
            _inflight_guard: Some(inflight_guard),
        }),
    };
    Ok(response)
}

impl Read for RuntimePrefetchReader {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if buf.is_empty() || self.finished {
            return Ok(0);
        }

        loop {
            let read = self.pending.read(buf)?;
            if read > 0 {
                return Ok(read);
            }

            let next = self.receive_next_chunk()?;

            match next {
                Some(RuntimePrefetchChunk::Data(chunk)) => {
                    self.pending = Cursor::new(chunk);
                }
                Some(RuntimePrefetchChunk::End) | None => {
                    self.finished = true;
                    return Ok(0);
                }
                Some(RuntimePrefetchChunk::Error(kind, message)) => {
                    self.finished = true;
                    return Err(io::Error::new(kind, message));
                }
            }
        }
    }
}

impl RuntimePrefetchReader {
    fn receive_next_chunk(&mut self) -> io::Result<Option<RuntimePrefetchChunk>> {
        if let Some(chunk) = self.backlog.pop_front() {
            return Ok(Some(chunk));
        }
        match self.receiver.recv_timeout(Duration::from_millis(
            self.shared.config.stream_idle_timeout_ms,
        )) {
            Ok(chunk) => {
                if let RuntimePrefetchChunk::Data(bytes) = &chunk {
                    runtime_prefetch_release_queued_bytes(&self.shared, bytes.len());
                }
                Ok(Some(chunk))
            }
            Err(RecvTimeoutError::Timeout) => {
                self.finished = true;
                Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "runtime upstream stream idle timed out",
                ))
            }
            Err(RecvTimeoutError::Disconnected) => {
                if let Some((kind, message)) = runtime_prefetch_terminal_error(&self.shared) {
                    self.finished = true;
                    return Err(io::Error::new(kind, message));
                }
                Ok(None)
            }
        }
    }
}

impl Drop for RuntimePrefetchReader {
    fn drop(&mut self) {
        self.worker_abort.abort();
    }
}

pub(super) fn runtime_proxy_header_value(
    headers: &reqwest::header::HeaderMap,
    name: &str,
) -> Option<String> {
    runtime_response_header_value(
        headers.iter().filter_map(|(candidate_name, value)| {
            value
                .to_str()
                .ok()
                .map(|value| (candidate_name.as_str(), value))
        }),
        name,
    )
}

pub(super) fn runtime_proxy_tungstenite_header_value(
    headers: &tungstenite::http::HeaderMap,
    name: &str,
) -> Option<String> {
    runtime_response_header_value(
        headers.iter().filter_map(|(candidate_name, value)| {
            value
                .to_str()
                .ok()
                .map(|value| (candidate_name.as_str(), value))
        }),
        name,
    )
}

#[cfg(test)]
#[path = "../../tests/src/runtime_proxy/response_forwarding.rs"]
mod tests;
