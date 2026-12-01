use super::*;

pub fn required_main_window_snapshot(
    usage: &UsageResponse,
    label: &str,
) -> Option<MainWindowSnapshot> {
    required_main_window_snapshot_at(usage, label, Local::now().timestamp())
}

pub fn required_main_window_snapshot_at(
    usage: &UsageResponse,
    label: &str,
    now: i64,
) -> Option<MainWindowSnapshot> {
    required_window_snapshot_at(usage.rate_limit.as_ref()?, label, now)
}

pub(super) fn required_window_snapshot_at(
    pair: &WindowPair,
    label: &str,
    now: i64,
) -> Option<MainWindowSnapshot> {
    let window = find_main_window(pair, label)?;
    let capacity = crate::capacity::quota_capacity_for_window_pair(pair)
        .expect("Mojo quota capacity classification failed");
    if !capacity.admission_allowed && !capacity.any_window_exhausted {
        return None;
    }

    let remaining_percent = remaining_percent(Some(window.used_percent?));
    let reset_at = window.reset_at.unwrap_or(i64::MAX);
    let pressure_score = crate::mojo::quota_window_pressure(remaining_percent, reset_at, now)
        .expect("Mojo quota window pressure failed");
    Some(MainWindowSnapshot {
        remaining_percent,
        reset_at,
        pressure_score,
    })
}

pub use crate::capacity::additional_rate_limit_is_usable;

pub fn window_pair_has_ready_limit(pair: &WindowPair) -> bool {
    crate::capacity::quota_capacity_for_window_pair(pair)
        .expect("Mojo quota capacity classification failed")
        .usable
}

pub(crate) fn window_pair_has_blocking_admission(pair: &WindowPair) -> bool {
    !crate::capacity::quota_capacity_for_window_pair(pair)
        .expect("Mojo quota capacity classification failed")
        .admission_allowed
}

/// Rust acquires the original quota pairs; the compiled planner selects the
/// first routing-eligible lane and, when none exists, the first main lane.
fn compiled_capacity_choice(
    candidates: &[crate::capacity::QuotaCapacityCandidate<'_>],
) -> prodex_mojo_core::quota::QuotaCapacityChoice {
    let inputs = candidates
        .iter()
        .map(
            |candidate| prodex_mojo_core::quota::QuotaCapacityChoiceInput {
                lane: candidate.output.lane,
                routing_eligible: candidate.output.routing_eligible,
            },
        )
        .collect::<Vec<_>>();
    prodex_mojo_core::quota::quota_capacity_choice(&inputs)
        .expect("compiled Mojo quota capacity ordering returned invalid output")
}

pub fn openai_quota_runtime_window_pair(usage: &UsageResponse) -> Option<&WindowPair> {
    let candidates = quota_window_capacity_candidates_at(usage, Local::now().timestamp())
        .expect("Mojo quota capacity classification failed");
    compiled_capacity_choice(&candidates)
        .selected_index
        .map(|index| candidates[index].pair)
}

pub fn openai_quota_has_ready_limit(usage: &UsageResponse) -> bool {
    let candidates = quota_window_capacity_candidates_at(usage, Local::now().timestamp())
        .expect("Mojo quota capacity classification failed");
    compiled_capacity_choice(&candidates).any_routing_eligible
}

fn quota_window_capacity_candidates_at(
    usage: &UsageResponse,
    now: i64,
) -> Result<Vec<crate::capacity::QuotaCapacityCandidate<'_>>, prodex_mojo_core::MojoError> {
    crate::capacity::quota_capacity_candidates_for_usage_at(
        usage,
        prodex_runtime_state::RuntimeRouteKind::Standard,
        now,
    )
}

#[cfg(test)]
#[path = "../../tests/src/render/windows.rs"]
mod tests;

fn openai_quota_has_ready_runtime_limit(usage: &UsageResponse) -> bool {
    openai_quota_has_ready_limit(usage)
}

pub fn quota_window_summary(usage: &UsageResponse, label: &str) -> RuntimeQuotaWindowSummary {
    let Some(window) = required_main_window_snapshot(usage, label) else {
        return RuntimeQuotaWindowSummary {
            status: RuntimeQuotaWindowStatus::Unknown,
            remaining_percent: 0,
            reset_at: i64::MAX,
        };
    };

    let status = quota_window_status(window.remaining_percent, true);

    RuntimeQuotaWindowSummary {
        status,
        remaining_percent: window.remaining_percent,
        reset_at: window.reset_at,
    }
}

pub fn quota_summary(usage: &UsageResponse) -> RuntimeQuotaSummary {
    let five_hour = quota_window_summary(usage, "5h");
    let weekly = quota_window_summary(usage, "weekly");
    RuntimeQuotaSummary {
        five_hour,
        weekly,
        route_band: quota_pressure_band_from_windows(five_hour, weekly),
    }
}

pub fn quota_reset_at_from_message(message: &str) -> Option<i64> {
    if let Some(reset_at) = quota_reset_at_from_json_message(message) {
        return Some(reset_at);
    }

    const MARKER: &str = "try again at ";
    let marker = find_ascii_case_insensitive(message, MARKER)?;
    let candidate = message[marker + MARKER.len()..]
        .trim()
        .trim_end_matches('.');
    match quota_retry_time_candidate(candidate)? {
        QuotaRetryTimeCandidate::LocalClock(clock) => {
            let time = chrono::NaiveTime::parse_from_str(&clock, "%I:%M %p").ok()?;
            let now = Local::now();
            let mut naive = now.date_naive().and_time(time);
            let mut parsed = Local
                .resolve_local_datetime(&naive)
                .single()
                .or_else(|| Local.resolve_local_datetime(&naive).earliest())?;
            if parsed.timestamp() <= now.timestamp() {
                naive = naive.checked_add_signed(chrono::Duration::days(1))?;
                parsed = Local
                    .resolve_local_datetime(&naive)
                    .single()
                    .or_else(|| Local.resolve_local_datetime(&naive).earliest())?;
            }
            Some(parsed.timestamp())
        }
        QuotaRetryTimeCandidate::LocalDateTime(normalized) => {
            let naive =
                chrono::NaiveDateTime::parse_from_str(&normalized, "%b %d, %Y %I:%M %p").ok()?;
            Local
                .resolve_local_datetime(&naive)
                .single()
                .or_else(|| Local.resolve_local_datetime(&naive).earliest())
                .map(|datetime| datetime.timestamp())
        }
    }
}

enum QuotaRetryTimeCandidate {
    LocalClock(String),
    LocalDateTime(String),
}

fn quota_retry_time_candidate(candidate: &str) -> Option<QuotaRetryTimeCandidate> {
    if candidate.len() > 8192 {
        return None;
    }
    let mut tokens = candidate
        .split([' ', '\t', '\r', '\n'])
        .filter(|token| !token.is_empty());
    let first = tokens.next()?;
    let second = tokens.next()?;
    if first.contains(':') {
        let clock = format!("{first} {second}");
        return (clock.len() <= 1024).then_some(QuotaRetryTimeCandidate::LocalClock(clock));
    }

    let day_end = second
        .find(|ch: char| !ch.is_ascii_digit())
        .unwrap_or(second.len());
    if day_end == 0 {
        return None;
    }
    let day = &second[..day_end];
    let year = tokens.next()?;
    let time = tokens.next()?;
    let period = tokens.next()?;
    let timestamp = format!("{first} {day}, {year} {time} {period}");
    (timestamp.len() <= 1024).then_some(QuotaRetryTimeCandidate::LocalDateTime(timestamp))
}

fn quota_reset_at_from_json_message(message: &str) -> Option<i64> {
    let value = serde_json::from_str::<serde_json::Value>(message.trim()).ok()?;
    let object = value.as_object()?;
    if serde_json::to_vec(&value).ok()?.len() > 16 * 1024 * 1024 {
        return None;
    }

    let object_reset = |object: &serde_json::Map<String, serde_json::Value>| {
        ["resets_at", "reset_at"]
            .into_iter()
            .filter_map(|key| object.get(key))
            .find_map(quota_reset_number)
    };
    if let Some(reset) =
        object_reset(object).or_else(|| object_reset(object.get("error")?.as_object()?))
    {
        return Some(reset);
    }

    let headers = object.get("headers")?.as_object()?;
    let header = |name: &str| {
        let (_, value) = headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))?;
        quota_reset_number(value)
    };
    if header("X-Codex-Primary-Used-Percent").is_some_and(|used| used >= 100) {
        header("X-Codex-Primary-Reset-At")
    } else if header("X-Codex-Secondary-Used-Percent").is_some_and(|used| used >= 100) {
        header("X-Codex-Secondary-Reset-At")
    } else {
        header("X-Codex-Primary-Reset-At").or_else(|| header("X-Codex-Secondary-Reset-At"))
    }
}

fn quota_reset_number(value: &serde_json::Value) -> Option<i64> {
    // Canonical JSON escaped tabs and line breaks before the numeric scan.
    value
        .as_i64()
        .or_else(|| value.as_str()?.trim_matches(' ').parse().ok())
}

pub fn earliest_required_main_reset_epoch(usage: &UsageResponse) -> Option<i64> {
    ["5h", "weekly"]
        .into_iter()
        .filter_map(|label| {
            find_main_window(usage.rate_limit.as_ref()?, label).and_then(|window| window.reset_at)
        })
        .min()
}

pub fn format_main_windows(usage: &UsageResponse) -> String {
    format_window_pair_for_display(usage.rate_limit.as_ref(), false)
}

pub fn format_main_windows_compact(usage: &UsageResponse) -> String {
    format_window_pair_for_display(usage.rate_limit.as_ref(), true)
}

pub fn format_main_reset_summary(usage: &UsageResponse) -> String {
    let five_hour_window = usage
        .rate_limit
        .as_ref()
        .and_then(|pair| find_main_window(pair, "5h"));
    let weekly_window = usage
        .rate_limit
        .as_ref()
        .and_then(|pair| find_main_window(pair, "weekly"));
    let five_hour_reset = five_hour_window.and_then(|window| {
        window
            .reset_at
            .map(|epoch| format_precise_reset_time(Some(epoch)))
    });
    let weekly_reset = weekly_window.and_then(|window| {
        window
            .reset_at
            .map(|epoch| format_precise_reset_time(Some(epoch)))
    });
    prodex_mojo_core::quota::quota_reset_summary_display(
        five_hour_window.map(|_| prodex_mojo_core::quota::QuotaResetWindowDisplayInput {
            reset: five_hour_reset.as_deref(),
        }),
        weekly_window.map(|_| prodex_mojo_core::quota::QuotaResetWindowDisplayInput {
            reset: weekly_reset.as_deref(),
        }),
    )
    .expect("Mojo quota reset summary display returned invalid output")
}

pub(super) fn format_window_pair(rate_limit: &WindowPair) -> String {
    format_window_pair_for_display(Some(rate_limit), false)
}

pub(super) fn format_window_pair_compact(rate_limit: &WindowPair) -> String {
    format_window_pair_for_display(Some(rate_limit), true)
}

pub fn format_window_status(window: &UsageWindow) -> String {
    let label = window_label(window.limit_window_seconds);
    let reset = format_reset_time(window.reset_at);
    prodex_mojo_core::quota::quota_window_status_display(
        prodex_mojo_core::quota::QuotaWindowDisplayInput {
            label: &label,
            used_percent: window.used_percent,
            reset: Some(&reset),
        },
    )
    .expect("Mojo quota window status display returned invalid output")
}

pub fn format_window_status_compact(window: &UsageWindow) -> String {
    let label = window_label(window.limit_window_seconds);
    prodex_mojo_core::quota::quota_window_status_compact_display(&label, window.used_percent)
        .expect("Mojo compact quota window display returned invalid output")
}

pub(super) fn format_window_details(window: &UsageWindow) -> String {
    let reset = format_reset_time(window.reset_at);
    prodex_mojo_core::quota::quota_window_details_display(window.used_percent, &reset)
        .expect("Mojo quota window details display returned invalid output")
}

fn format_window_pair_for_display(pair: Option<&WindowPair>, compact: bool) -> String {
    let primary = pair
        .and_then(|pair| pair.primary_window.as_ref())
        .map(|window| {
            (
                window_label(window.limit_window_seconds),
                window.used_percent,
                (!compact).then(|| format_reset_time(window.reset_at)),
            )
        });
    let secondary = pair
        .and_then(|pair| pair.secondary_window.as_ref())
        .map(|window| {
            (
                window_label(window.limit_window_seconds),
                window.used_percent,
                (!compact).then(|| format_reset_time(window.reset_at)),
            )
        });
    let primary_input = primary.as_ref().map(|(label, used_percent, reset)| {
        prodex_mojo_core::quota::QuotaWindowDisplayInput {
            label,
            used_percent: *used_percent,
            reset: reset.as_deref(),
        }
    });
    let secondary_input = secondary.as_ref().map(|(label, used_percent, reset)| {
        prodex_mojo_core::quota::QuotaWindowDisplayInput {
            label,
            used_percent: *used_percent,
            reset: reset.as_deref(),
        }
    });
    prodex_mojo_core::quota::quota_window_pair_display(primary_input, secondary_input, compact)
        .expect("Mojo quota window pair display returned invalid output")
}

pub fn collect_blocked_limits(
    usage: &UsageResponse,
    include_code_review: bool,
) -> Vec<BlockedLimit> {
    let mut blocked = Vec::new();
    if !openai_quota_has_ready_runtime_limit(usage) {
        if let Some(main) = usage.rate_limit.as_ref() {
            for label in ["5h", "weekly"] {
                let Some(window) = find_main_window(main, label) else {
                    continue;
                };
                match window.used_percent {
                    None => blocked.push(BlockedLimit {
                        message: format!("{label} quota unknown"),
                    }),
                    Some(used) if used >= 100 => blocked.push(exhausted_window(window, "")),
                    Some(_) => {}
                }
            }
        } else {
            blocked.extend(
                ["5h quota unavailable", "weekly quota unavailable"].map(|message| BlockedLimit {
                    message: message.to_owned(),
                }),
            );
        }
        for additional in &usage.additional_rate_limits {
            let label = additional
                .limit_name
                .as_deref()
                .or(additional.metered_feature.as_deref())
                .or(additional.limit_id.as_deref())
                .unwrap_or_default();
            blocked.extend(exhausted_pair(&additional.rate_limit, label));
        }
        if blocked.is_empty() {
            blocked.push(BlockedLimit {
                message: "quota unavailable".to_owned(),
            });
        }
    }
    if include_code_review && let Some(pair) = usage.code_review_rate_limit.as_ref() {
        blocked.extend(exhausted_pair(pair, "code-review"));
    }
    blocked
}

fn exhausted_pair<'a>(
    pair: &'a WindowPair,
    label: &'a str,
) -> impl Iterator<Item = BlockedLimit> + 'a {
    [pair.primary_window.as_ref(), pair.secondary_window.as_ref()]
        .into_iter()
        .flatten()
        .filter(|window| window.used_percent.is_some_and(|used| used >= 100))
        .map(move |window| exhausted_window(window, label))
}

fn exhausted_window(window: &UsageWindow, name: &str) -> BlockedLimit {
    let label = window_label(window.limit_window_seconds);
    let reset = format_reset_time(window.reset_at);
    BlockedLimit {
        message: if name.is_empty() {
            format!("{label} exhausted until {reset}")
        } else {
            format!("{name} {label} exhausted until {reset}")
        },
    }
}

pub fn find_main_window<'a>(main: &'a WindowPair, expected_label: &str) -> Option<&'a UsageWindow> {
    [main.primary_window.as_ref(), main.secondary_window.as_ref()]
        .into_iter()
        .flatten()
        .find(|window| window_label(window.limit_window_seconds) == expected_label)
}

pub fn format_blocked_limits(blocked: &[BlockedLimit]) -> String {
    blocked
        .iter()
        .map(|limit| limit.message.clone())
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn format_openai_quota_status(usage: &UsageResponse) -> String {
    if openai_quota_has_ready_limit(usage) {
        return "Ready".to_string();
    }

    let blocked = collect_blocked_limits(usage, false);
    format_blocked_quota_status(&blocked)
}

pub fn format_blocked_quota_status(blocked: &[BlockedLimit]) -> String {
    #[derive(PartialEq, Eq, PartialOrd, Ord)]
    enum Status {
        Unavailable,
        Blocked,
        Weekly,
        FiveHour,
    }

    let kind = blocked
        .iter()
        .map(|limit| {
            if !contains_ascii_case_insensitive(&limit.message, "exhausted") {
                Status::Unavailable
            } else if contains_ascii_case_insensitive(&limit.message, "5h") {
                Status::FiveHour
            } else if contains_ascii_case_insensitive(&limit.message, "weekly") {
                Status::Weekly
            } else {
                Status::Blocked
            }
        })
        .max()
        .unwrap_or(Status::Unavailable);
    match kind {
        Status::Unavailable => "Unavailable",
        Status::Blocked => "Blocked",
        Status::Weekly => "Blocked weekly",
        Status::FiveHour => "Blocked 5h",
    }
    .to_owned()
}

fn contains_ascii_case_insensitive(value: &str, needle: &str) -> bool {
    find_ascii_case_insensitive(value, needle).is_some()
}

fn find_ascii_case_insensitive(value: &str, needle: &str) -> Option<usize> {
    value
        .as_bytes()
        .windows(needle.len())
        .position(|part| part.eq_ignore_ascii_case(needle.as_bytes()))
}

pub fn quota_error_auth_failure(error: &str, include_token_invalidated: bool) -> bool {
    error.contains("401")
        || contains_ascii_case_insensitive(error, "unauthorized")
        || (include_token_invalidated
            && contains_ascii_case_insensitive(error, "token invalidated"))
}

pub fn format_quota_error_status(error: &str) -> String {
    if quota_error_auth_failure(error, false) {
        "Blocked unauthorized".to_string()
    } else {
        format!("Error {}", quota_error_summary(error))
    }
}

pub fn format_quota_error_detail(error: &str) -> String {
    let summary = if quota_error_auth_failure(error, false) {
        "unauthorized".to_string()
    } else {
        quota_error_summary(error)
    };
    format!("error: {summary}")
}

fn quota_error_summary(error: &str) -> String {
    let first_line = first_line_of_error(error);
    if first_line.is_empty() || first_line == "-" {
        return "unknown".to_string();
    }

    let categories: &[(&str, &[&str])] = &[
        ("unavailable", &["unavailable"]),
        ("config", &["missing", "not configured", "config"]),
        ("server", &["500", "502", "503", "504", "server"]),
        ("timeout", &["timeout", "timed out"]),
        ("network", &["dns", "tls", "certificate", "network"]),
        ("proxy", &["proxy"]),
        ("connection", &["refused", "connect"]),
        (
            "invalid auth",
            &[
                "invalid auth",
                "invalid token",
                "bad credentials",
                "credential",
            ],
        ),
        ("rate limit", &["429", "rate limit"]),
        ("parse", &["parse", "deserialize", "decode", "invalid json"]),
        ("empty", &["empty"]),
        ("cancelled", &["cancel"]),
        ("forbidden", &["403", "forbidden"]),
        ("not found", &["404", "not found"]),
    ];
    categories
        .iter()
        .find(|(_, markers)| {
            markers
                .iter()
                .any(|marker| contains_ascii_case_insensitive(&first_line, marker))
        })
        .map_or(first_line, |(label, _)| (*label).to_owned())
}
