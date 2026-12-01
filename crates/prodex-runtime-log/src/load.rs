const MAX_UNIQUE_RUNS: usize = 256;
const MAX_EVENT_NAME_BYTES: usize = 256;
const MAX_KEY_BYTES: usize = 16_384;
const MAX_RUN_ID_BYTES: usize = 256;
const COALESCE_WINDOW_NS: u64 = 5_000_000_000;

/// An oversized log field or an inconsistent aggregate state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InvalidLogLoadInput;

impl std::fmt::Display for InvalidLogLoadInput {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str("invalid load aggregation input")
    }
}

impl std::error::Error for InvalidLogLoadInput {}

/// State and monotonic-time inputs for one bounded load-event aggregation decision.
pub struct LogLoadAggregateInput<'a> {
    /// Runtime event name to classify.
    pub event_name: &'a str,
    /// Existing aggregate key, or `None` when starting a new aggregate.
    pub previous_key: Option<&'a str>,
    /// Key for the incoming observation.
    pub observation_key: &'a str,
    /// Monotonic elapsed time since the previous observation, in nanoseconds.
    pub elapsed_ns: u64,
    /// Existing aggregate occurrence count, or zero when no aggregate exists.
    pub occurrences: u64,
    /// Existing unique run IDs, bounded to 256 entries.
    pub unique_run_ids: &'a [String],
    /// Whether the existing unique-run count exceeded its bound.
    pub run_count_overflow: bool,
    /// Run ID for the incoming observation, if present.
    pub run_id: Option<&'a str>,
}

/// Routine-event and bounded aggregate update decisions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LogLoadAggregatePlan {
    /// Whether the event is routine telemetry hidden from the human timeline.
    pub routine: bool,
    /// Whether the incoming observation extends the existing aggregate.
    pub coalesce: bool,
    /// Occurrence count after applying the observation.
    pub occurrences: u64,
    /// Whether the caller should append the incoming run ID to its bounded vector.
    pub append_run: bool,
    /// Overflow state after applying the observation.
    pub run_count_overflow: bool,
}

/// Identify exact activity markers that the human timeline hides.
pub fn try_is_routine_event(event_name: &str) -> Result<bool, InvalidLogLoadInput> {
    if event_name.len() > MAX_EVENT_NAME_BYTES {
        return Err(InvalidLogLoadInput);
    }
    Ok(matches!(
        event_name,
        "profile_inflight_saturated"
            | "runtime_proxy_active_limit_reached"
            | "runtime_proxy_lane_limit_reached"
    ))
}

/// Validate an observation and plan classification, coalescing, and run deduplication.
pub fn aggregate_update(
    input: LogLoadAggregateInput<'_>,
) -> Result<LogLoadAggregatePlan, InvalidLogLoadInput> {
    let routine = try_is_routine_event(input.event_name)?;
    if input.observation_key.len() > MAX_KEY_BYTES
        || input
            .previous_key
            .is_some_and(|key| key.len() > MAX_KEY_BYTES)
        || input.unique_run_ids.len() > MAX_UNIQUE_RUNS
        || (input.run_count_overflow && input.unique_run_ids.len() != MAX_UNIQUE_RUNS)
        || input
            .unique_run_ids
            .iter()
            .any(|run_id| run_id.len() > MAX_RUN_ID_BYTES)
        || input
            .run_id
            .is_some_and(|run_id| run_id.len() > MAX_RUN_ID_BYTES)
        || (input.previous_key.is_none()
            && (input.occurrences != 0
                || !input.unique_run_ids.is_empty()
                || input.run_count_overflow))
        || (input.previous_key.is_some() && input.occurrences == 0)
    {
        return Err(InvalidLogLoadInput);
    }
    if routine {
        return Ok(LogLoadAggregatePlan {
            routine,
            coalesce: false,
            occurrences: 0,
            append_run: false,
            run_count_overflow: false,
        });
    }

    let coalesce =
        input.previous_key == Some(input.observation_key) && input.elapsed_ns <= COALESCE_WINDOW_NS;
    let new_run = input.run_id.is_some_and(|run_id| {
        !coalesce
            || !input
                .unique_run_ids
                .iter()
                .any(|previous| previous == run_id)
    });
    let full = coalesce && input.unique_run_ids.len() == MAX_UNIQUE_RUNS;
    Ok(LogLoadAggregatePlan {
        routine,
        coalesce,
        occurrences: if coalesce {
            input.occurrences.saturating_add(1)
        } else {
            1
        },
        append_run: new_run && !full,
        run_count_overflow: (coalesce && input.run_count_overflow) || (new_run && full),
    })
}

/// Format the count suffix of a coalesced load event.
pub fn aggregate_summary(
    occurrences: usize,
    unique_run_count: usize,
    run_count_overflow: bool,
) -> Result<String, InvalidLogLoadInput> {
    if unique_run_count > MAX_UNIQUE_RUNS
        || (run_count_overflow && unique_run_count != MAX_UNIQUE_RUNS)
    {
        return Err(InvalidLogLoadInput);
    }
    let overflow = if run_count_overflow { "+" } else { "" };
    Ok(format!(
        " · ×{occurrences} · {unique_run_count}{overflow} runs"
    ))
}

#[cfg(test)]
#[path = "../tests/src/load.rs"]
mod tests;
