use crate::reports::{InfoTokenUsageEvent, token_output_rate};
use std::collections::{BTreeMap, VecDeque};
use std::path::{Path, PathBuf};
use std::time::Instant;

const MIN_THROUGHPUT_SAMPLE_MS: u64 = 250;

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct OutputThroughputKey {
    log_path: PathBuf,
    profile: String,
    request: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
struct OutputThroughputObservation {
    timestamp: String,
    request: Option<u64>,
    profile: String,
    transport: String,
    source: String,
    output_tokens: u64,
    completion: bool,
}

#[derive(Debug, Default, Clone)]
struct OutputThroughputStream {
    samples: VecDeque<(Instant, u64, u64)>,
    active: bool,
    last_known_rate: Option<f64>,
    last_event_at: Option<Instant>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum OutputThroughputDisplay {
    Active(f64),
    Last(f64),
}

impl OutputThroughputDisplay {
    #[cfg(test)]
    pub(crate) fn rate(self) -> f64 {
        match self {
            Self::Active(rate) | Self::Last(rate) => rate,
        }
    }
}

/// Tracks authoritative output-token usage and generation timing for log streams.
///
/// Local receipt times never produce a rate. A numeric rate requires output tokens and the
/// producer's positive monotonic generation duration.
#[derive(Debug, Default, Clone)]
pub(crate) struct OutputThroughput {
    streams: BTreeMap<OutputThroughputKey, OutputThroughputStream>,
    last_known_rates: BTreeMap<OutputThroughputKey, f64>,
    last_event_key: Option<OutputThroughputKey>,
    last_event_keys: BTreeMap<String, OutputThroughputKey>,
    historical_rate_timestamp: Option<String>,
    historical_rate_timestamps: BTreeMap<String, String>,
    seen_observations: BTreeMap<OutputThroughputObservation, PathBuf>,
}

impl OutputThroughput {
    pub(super) fn observe_token_usage(
        &mut self,
        log_path: &Path,
        event: &InfoTokenUsageEvent,
        observed_at: Instant,
    ) {
        let key = OutputThroughputKey {
            log_path: log_path.to_path_buf(),
            profile: event.profile.clone(),
            request: event.request,
        };
        let observation = output_throughput_observation(event);
        let duplicate_path = self.duplicate_observation_path(&observation, log_path);
        let sample_plan = prodex_mojo_core::log_throughput_policy::observation_plan(
            event.generation_ms,
            self.streams
                .get(&key)
                .and_then(|stream| stream.samples.back())
                .map(|(_, previous_tokens, previous_generation_ms)| {
                    (*previous_tokens, *previous_generation_ms)
                }),
            duplicate_path.is_some(),
            event.output_tokens,
        )
        .expect("Mojo log-throughput observation policy returned invalid output");
        if !sample_plan.accepted || sample_plan.ignore_duplicate {
            return;
        }
        let counter_reset = sample_plan.counter_reset;
        if counter_reset {
            self.last_known_rates.remove(&key);
        }
        self.remember_observation(observation, log_path);
        let rate = {
            let stream = self.stream(&key);
            stream.last_event_at = Some(observed_at);
            if counter_reset {
                stream.samples.clear();
                stream.active = false;
                stream.last_known_rate = None;
            }
            if sample_plan.append_sample {
                stream.samples.push_back((
                    observed_at,
                    event.output_tokens,
                    event.generation_ms.unwrap_or_default(),
                ));
            }
            prune_output_throughput_samples(stream, observed_at);
            output_throughput_stream_rate(stream)
        };
        if let Some(rate) = rate
            && let Some(stream) = self.streams.get_mut(&key)
        {
            stream.active = true;
            stream.last_known_rate = Some(rate);
        }
        if let Some(rate) = rate {
            self.record_rate(&key, rate);
        }
    }

    pub(super) fn finish(&mut self, log_path: &Path, event: &InfoTokenUsageEvent) {
        let observation = output_throughput_observation(event);
        let key = OutputThroughputKey {
            log_path: log_path.to_path_buf(),
            profile: event.profile.clone(),
            request: event.request,
        };
        let duplicate_rate = self
            .duplicate_observation_path(&observation, log_path)
            .and_then(|path| {
                self.last_known_rates
                    .get(&OutputThroughputKey {
                        log_path: path.to_path_buf(),
                        profile: event.profile.clone(),
                        request: event.request,
                    })
                    .copied()
            });
        let keyed_rate = self.last_known_rates.get(&key).copied();
        let rate = {
            let stream = self.stream(&key);
            stream.active = false;
            let rate = prodex_mojo_core::log_throughput_policy::finish_rate_candidate([
                duplicate_rate,
                stream.last_known_rate,
                keyed_rate,
                valid_output_rate(event),
            ])
            .expect("Mojo throughput finish-rate policy returned invalid output");
            if let Some(rate) = rate {
                stream.last_known_rate = Some(rate);
                Some(rate)
            } else {
                None
            }
        };
        if let Some(rate) = rate {
            self.record_rate(&key, rate);
        }
    }

    pub(super) fn active_profile(&self) -> Option<String> {
        let now = Instant::now();
        let entries = self.streams.iter().collect::<Vec<_>>();
        let candidates = entries
            .iter()
            .map(|(_, stream)| {
                (
                    stream.active,
                    stream.last_event_at.map(|at| monotonic_age_ns(now, at)),
                )
            })
            .collect::<Vec<_>>();
        let selected =
            prodex_mojo_core::log_throughput_policy::select_active_profile_candidate(&candidates)
                .expect("Mojo log-throughput active-profile policy returned invalid output")?;
        entries.get(selected).map(|(key, _)| key.profile.clone())
    }

    pub(super) fn active_rate_for_profile(
        &mut self,
        now: Instant,
        preferred_profile: Option<&str>,
    ) -> Option<f64> {
        let entries = self.streams.iter().collect::<Vec<_>>();
        let candidates = entries
            .iter()
            .map(|(key, stream)| {
                (
                    stream.active,
                    preferred_profile.is_none_or(|profile| profile == key.profile),
                    stream.last_known_rate.is_some(),
                    stream.last_event_at.map(|at| monotonic_age_ns(now, at)),
                )
            })
            .collect::<Vec<_>>();
        let selected =
            prodex_mojo_core::log_throughput_policy::select_active_rate_candidate(&candidates)
                .expect("Mojo log-throughput active-rate policy returned invalid output")?;
        let (selected_key, stream) = entries.get(selected)?;
        let selected_key = (*selected_key).clone();
        let rate = stream.last_known_rate?;
        if rate.is_finite() && rate > 0.0 {
            self.record_rate(&selected_key, rate);
            Some(rate)
        } else {
            None
        }
    }

    #[cfg(test)]
    pub(super) fn display_rate_for_profile(
        &mut self,
        now: Instant,
        preferred_profile: Option<&str>,
    ) -> Option<f64> {
        self.display_for_profile(now, preferred_profile)
            .map(OutputThroughputDisplay::rate)
    }

    pub(super) fn display_for_profile(
        &mut self,
        now: Instant,
        preferred_profile: Option<&str>,
    ) -> Option<OutputThroughputDisplay> {
        if let Some(rate) = self.active_rate_for_profile(now, preferred_profile) {
            return Some(OutputThroughputDisplay::Active(rate));
        }
        let key = match preferred_profile {
            Some(profile) => self.last_event_keys.get(profile),
            None => self.last_event_key.as_ref(),
        };
        key.and_then(|key| self.last_known_rates.get(key).copied())
            .map(OutputThroughputDisplay::Last)
    }

    pub(super) fn observe_historical(&mut self, log_path: &Path, event: &InfoTokenUsageEvent) {
        let Some(rate) = valid_output_rate(event) else {
            return;
        };
        let stale_for_profile =
            self.historical_rate_timestamps
                .get(&event.profile)
                .is_some_and(|timestamp| {
                    prodex_mojo_core::log_throughput_policy::select_historical_identity_candidate(
                        &[Some(timestamp), Some(&event.timestamp)],
                    )
                    .expect("Mojo historical-throughput timestamp policy returned invalid output")
                        == Some(0)
                });
        if stale_for_profile {
            return;
        }
        let key = OutputThroughputKey {
            log_path: log_path.to_path_buf(),
            profile: event.profile.clone(),
            request: event.request,
        };
        {
            let stream = self.stream(&key);
            stream.active = false;
            stream.last_known_rate = Some(rate);
        }
        let global_latest =
            self.historical_rate_timestamp
                .as_deref()
                .is_none_or(|timestamp| {
                    prodex_mojo_core::log_throughput_policy::select_historical_identity_candidate(
                        &[Some(timestamp), Some(&event.timestamp)],
                    )
                    .expect("Mojo historical-throughput timestamp policy returned invalid output")
                        == Some(1)
                });
        self.remember_observation(output_throughput_observation(event), log_path);
        self.last_known_rates.insert(key.clone(), rate);
        self.last_event_keys
            .insert(event.profile.clone(), key.clone());
        if global_latest {
            self.last_event_key = Some(key);
            self.historical_rate_timestamp = Some(event.timestamp.clone());
        }
        self.historical_rate_timestamps
            .insert(event.profile.clone(), event.timestamp.clone());
    }

    fn record_rate(&mut self, key: &OutputThroughputKey, rate: f64) {
        self.last_known_rates.insert(key.clone(), rate);
        self.last_event_key = Some(key.clone());
        self.last_event_keys
            .insert(key.profile.clone(), key.clone());
        self.historical_rate_timestamp = None;
        self.historical_rate_timestamps.remove(&key.profile);
    }

    fn stream(&mut self, key: &OutputThroughputKey) -> &mut OutputThroughputStream {
        let already_present = self.streams.contains_key(key);
        if prodex_mojo_core::log_throughput_policy::bounded_insert_needs_eviction(
            prodex_mojo_core::log_throughput_policy::ThroughputBoundedState::Streams,
            self.streams.len(),
            already_present,
        )
        .expect("Mojo throughput stream-bound policy returned invalid output")
            && let Some(oldest) = self.streams.keys().next().cloned()
        {
            self.evict_stream(&oldest);
        }
        self.streams.entry(key.clone()).or_default()
    }

    fn evict_stream(&mut self, key: &OutputThroughputKey) {
        self.streams.remove(key);
        self.last_known_rates.remove(key);
        if self
            .last_event_keys
            .get(&key.profile)
            .is_some_and(|current| current == key)
        {
            self.last_event_keys.remove(&key.profile);
            self.historical_rate_timestamps.remove(&key.profile);
        }
        if self.last_event_key.as_ref() == Some(key) {
            self.repair_global_identity();
        }
    }

    fn repair_global_identity(&mut self) {
        if self.historical_rate_timestamp.is_some() {
            let entries = self.historical_rate_timestamps.iter().collect::<Vec<_>>();
            let candidates = entries
                .iter()
                .map(|(profile, timestamp)| {
                    self.last_event_keys
                        .get(*profile)
                        .is_some_and(|key| self.last_known_rates.contains_key(key))
                        .then_some(timestamp.as_str())
                })
                .collect::<Vec<_>>();
            let selected =
                prodex_mojo_core::log_throughput_policy::select_historical_identity_candidate(
                    &candidates,
                )
                .expect("Mojo historical-throughput identity policy returned invalid output");
            if let Some((profile, timestamp)) = selected.and_then(|index| entries.get(index)) {
                if let Some(key) = self.last_event_keys.get(*profile) {
                    self.last_event_key = Some(key.clone());
                    self.historical_rate_timestamp = Some((*timestamp).clone());
                } else {
                    self.last_event_key = None;
                    self.historical_rate_timestamp = None;
                }
            } else {
                self.last_event_key = None;
                self.historical_rate_timestamp = None;
            }
            return;
        }

        let entries = self.last_event_keys.values().collect::<Vec<_>>();
        let now = Instant::now();
        let candidates = entries
            .iter()
            .map(|key| {
                let stream = self.streams.get(*key);
                (
                    self.last_known_rates.contains_key(*key) && stream.is_some(),
                    stream
                        .and_then(|stream| stream.last_event_at)
                        .map(|at| monotonic_age_ns(now, at)),
                )
            })
            .collect::<Vec<_>>();
        let selected =
            prodex_mojo_core::log_throughput_policy::select_live_identity_candidate(&candidates)
                .expect("Mojo live-throughput identity policy returned invalid output");
        self.last_event_key =
            selected.and_then(|index| entries.get(index).map(|key| (*key).clone()));
    }

    fn remember_observation(&mut self, observation: OutputThroughputObservation, log_path: &Path) {
        let already_present = self.seen_observations.contains_key(&observation);
        if already_present {
            return;
        }
        if prodex_mojo_core::log_throughput_policy::bounded_insert_needs_eviction(
            prodex_mojo_core::log_throughput_policy::ThroughputBoundedState::Observations,
            self.seen_observations.len(),
            already_present,
        )
        .expect("Mojo throughput observation-bound policy returned invalid output")
            && let Some(oldest) = self.seen_observations.keys().next().cloned()
        {
            self.seen_observations.remove(&oldest);
        }
        self.seen_observations
            .insert(observation, log_path.to_path_buf());
    }

    fn duplicate_observation_path(
        &self,
        observation: &OutputThroughputObservation,
        log_path: &Path,
    ) -> Option<&Path> {
        let previous_path = self.seen_observations.get(observation)?;
        let is_duplicate = prodex_mojo_core::log_throughput_policy::duplicate_live_disk_replay(
            previous_path.to_str(),
            log_path.to_str(),
            previous_path == log_path,
        )
        .expect("Mojo throughput replay policy returned invalid output");
        is_duplicate.then_some(previous_path.as_path())
    }
}

fn output_throughput_observation(event: &InfoTokenUsageEvent) -> OutputThroughputObservation {
    OutputThroughputObservation {
        timestamp: event.timestamp.clone(),
        request: event.request,
        profile: event.profile.clone(),
        transport: event.transport.clone(),
        source: event.source.clone(),
        output_tokens: event.output_tokens,
        completion: event.generation_ms.is_some(),
    }
}

fn valid_output_rate(event: &InfoTokenUsageEvent) -> Option<f64> {
    token_output_rate(event.output_tokens, event.generation_ms?)
}

fn prune_output_throughput_samples(stream: &mut OutputThroughputStream, now: Instant) {
    while let Some((sampled_at, _, _)) = stream.samples.front()
        && prodex_mojo_core::log_throughput_policy::sample_expired(monotonic_age_ns(
            now,
            *sampled_at,
        ))
        .expect("Mojo throughput sample-window policy returned invalid output")
    {
        stream.samples.pop_front();
    }
}

fn monotonic_age_ns(now: Instant, then: Instant) -> u64 {
    u64::try_from(now.saturating_duration_since(then).as_nanos()).unwrap_or(u64::MAX)
}

fn output_throughput_stream_rate(stream: &OutputThroughputStream) -> Option<f64> {
    let (_, first_tokens, first_generation_ms) = stream.samples.front()?;
    let (_, last_tokens, last_generation_ms) = stream.samples.back()?;
    let elapsed_ms = last_generation_ms.checked_sub(*first_generation_ms)?;
    if elapsed_ms < MIN_THROUGHPUT_SAMPLE_MS {
        return None;
    }
    token_output_rate(last_tokens.checked_sub(*first_tokens)?, elapsed_ms)
}

#[cfg(test)]
mod tests {
    use super::{
        InfoTokenUsageEvent, OutputThroughput, OutputThroughputStream,
        output_throughput_stream_rate,
    };
    use std::path::Path;
    use std::time::{Duration, Instant};

    #[test]
    fn stream_rate_requires_increasing_counters_and_minimum_duration() {
        let seen = Instant::now();
        for (tokens, elapsed_ms, expected) in [
            (110, 1_249, None),
            (110, 1_250, Some(40.0)),
            (200, 3_000, Some(50.0)),
            (100, 3_000, None),
            (90, 3_000, None),
            (110, 999, None),
        ] {
            let stream = OutputThroughputStream {
                samples: [(seen, 100, 1_000), (seen, tokens, elapsed_ms)].into(),
                ..OutputThroughputStream::default()
            };
            assert_eq!(output_throughput_stream_rate(&stream), expected);
        }
    }

    fn active_rate(throughput: &mut OutputThroughput, now: Instant) -> Option<f64> {
        throughput.active_rate_for_profile(now, None)
    }

    fn display_rate(throughput: &mut OutputThroughput, now: Instant) -> Option<f64> {
        throughput.display_rate_for_profile(now, None)
    }

    fn observe_sample(
        throughput: &mut OutputThroughput,
        path: &Path,
        profile: &str,
        request: Option<u64>,
        output_tokens: u64,
        generation_ms: u64,
        observed_at: Instant,
    ) {
        throughput.observe_token_usage(
            path,
            &InfoTokenUsageEvent {
                profile: profile.to_string(),
                request,
                output_tokens,
                generation_ms: Some(generation_ms),
                ..InfoTokenUsageEvent::default()
            },
            observed_at,
        );
    }

    #[test]
    fn unrelated_runtime_logs_do_not_contribute_to_one_header_rate() {
        let first = Path::new("/tmp/runtime-process-a.log");
        let second = Path::new("/tmp/runtime-process-b.log");
        let start = Instant::now();
        let mut throughput = OutputThroughput::default();
        observe_sample(&mut throughput, first, "main", Some(1), 100, 1_000, start);
        observe_sample(
            &mut throughput,
            first,
            "main",
            Some(1),
            200,
            3_000,
            start + Duration::from_secs(1),
        );
        observe_sample(&mut throughput, second, "main", Some(2), 50, 1_000, start);
        observe_sample(
            &mut throughput,
            second,
            "main",
            Some(2),
            100,
            2_000,
            start + Duration::from_secs(1),
        );

        assert_eq!(
            active_rate(&mut throughput, start + Duration::from_secs(1)),
            Some(50.0)
        );
    }

    #[test]
    fn completed_rate_remains_visible_until_a_new_valid_rate_replaces_it() {
        let path = Path::new("/tmp/runtime-sticky.log");
        let start = Instant::now();
        let mut throughput = OutputThroughput::default();
        observe_sample(&mut throughput, path, "main", Some(11), 100, 1_000, start);
        observe_sample(
            &mut throughput,
            path,
            "main",
            Some(11),
            200,
            2_000,
            start + Duration::from_secs(1),
        );
        assert_eq!(
            active_rate(&mut throughput, start + Duration::from_secs(1)),
            Some(100.0)
        );

        let completed = InfoTokenUsageEvent {
            profile: "main".to_string(),
            request: Some(11),
            output_tokens: 100,
            generation_ms: Some(2_000),
            output_tokens_per_second: Some(50.0),
            ..InfoTokenUsageEvent::default()
        };
        throughput.observe_token_usage(path, &completed, start + Duration::from_secs(1));
        throughput.finish(path, &completed);
        assert_eq!(
            display_rate(&mut throughput, start + Duration::from_secs(60)),
            Some(50.0)
        );

        let warming = InfoTokenUsageEvent {
            profile: "main".to_string(),
            request: Some(12),
            output_tokens: 1,
            ..InfoTokenUsageEvent::default()
        };
        throughput.observe_token_usage(path, &warming, start + Duration::from_secs(61));
        assert_eq!(
            display_rate(&mut throughput, start + Duration::from_secs(61)),
            Some(50.0)
        );
    }

    #[test]
    fn counter_reset_is_ignored_without_saturating_the_stream() {
        let path = Path::new("/tmp/runtime-overflow.log");
        let start = Instant::now();
        let mut throughput = OutputThroughput::default();
        observe_sample(
            &mut throughput,
            path,
            "main",
            Some(6),
            u64::MAX,
            1_000,
            start,
        );
        observe_sample(
            &mut throughput,
            path,
            "main",
            Some(6),
            1,
            2_000,
            start + Duration::from_secs(1),
        );

        let stream = throughput
            .streams
            .values()
            .next()
            .expect("stream should remain bounded");
        assert_eq!(stream.samples.len(), 1);
        assert!(active_rate(&mut throughput, start + Duration::from_secs(1)).is_none());
    }

    #[test]
    fn stream_churn_bounds_identity_maps_and_keeps_latest_samples() {
        let path = Path::new("/home/test-user/runtime-throughput-churn.log");
        let mut throughput = OutputThroughput::default();
        for index in 1_u64..64 {
            throughput.observe_historical(
                path,
                &InfoTokenUsageEvent {
                    timestamp: format!("2026-08-28T00:00:{index:03}Z"),
                    profile: format!("profile-{index:03}"),
                    request: Some(index),
                    output_tokens: index,
                    generation_ms: Some(1_000),
                    output_tokens_per_second: Some(index as f64),
                    ..InfoTokenUsageEvent::default()
                },
            );
        }
        throughput.observe_historical(
            path,
            &InfoTokenUsageEvent {
                timestamp: "2026-08-28T00:00:100Z".to_string(),
                profile: "profile-000".to_string(),
                request: Some(100),
                output_tokens: 100,
                generation_ms: Some(1_000),
                output_tokens_per_second: Some(100.0),
                ..InfoTokenUsageEvent::default()
            },
        );
        throughput.observe_historical(
            path,
            &InfoTokenUsageEvent {
                timestamp: "2026-08-28T00:00:090Z".to_string(),
                profile: "profile-064".to_string(),
                request: Some(64),
                output_tokens: 64,
                generation_ms: Some(1_000),
                output_tokens_per_second: Some(64.0),
                ..InfoTokenUsageEvent::default()
            },
        );

        assert_eq!(throughput.streams.len(), 64);
        assert_eq!(throughput.last_known_rates.len(), 64);
        assert_eq!(throughput.last_event_keys.len(), 64);
        assert_eq!(throughput.historical_rate_timestamps.len(), 64);
        assert_eq!(throughput.seen_observations.len(), 65);
        assert!(!throughput.last_event_keys.contains_key("profile-000"));
        assert!(
            !throughput
                .historical_rate_timestamps
                .contains_key("profile-000")
        );
        assert!(
            throughput
                .last_known_rates
                .keys()
                .all(|key| throughput.streams.contains_key(key))
        );
        assert!(
            throughput
                .last_event_keys
                .values()
                .all(|key| throughput.streams.contains_key(key))
        );
        assert!(
            throughput
                .historical_rate_timestamps
                .keys()
                .all(|profile| throughput.last_event_keys.contains_key(profile))
        );
        assert_eq!(
            throughput.display_rate_for_profile(Instant::now(), Some("profile-000")),
            None
        );
        assert_eq!(
            throughput.display_rate_for_profile(Instant::now(), Some("profile-064")),
            Some(64.0)
        );
        assert_eq!(
            throughput.display_rate_for_profile(Instant::now(), None),
            Some(64.0)
        );
    }

    #[test]
    fn recent_authoritative_delta_wins_over_whole_generation_average() {
        let path = Path::new("/tmp/runtime-recent-authoritative.log");
        let start = Instant::now();
        let mut throughput = OutputThroughput::default();

        observe_sample(&mut throughput, path, "main", Some(17), 540, 9_800, start);
        observe_sample(
            &mut throughput,
            path,
            "main",
            Some(17),
            660,
            10_800,
            start + Duration::from_secs(1),
        );

        assert_eq!(
            throughput.active_rate_for_profile(start + Duration::from_secs(1), Some("main")),
            Some(120.0)
        );

        let completed = InfoTokenUsageEvent {
            profile: "main".to_string(),
            request: Some(17),
            output_tokens: 660,
            generation_ms: Some(12_000),
            output_tokens_per_second: Some(55.0),
            ..InfoTokenUsageEvent::default()
        };
        throughput.observe_token_usage(path, &completed, start + Duration::from_secs(2));
        throughput.finish(path, &completed);
        assert_eq!(
            throughput.display_for_profile(start + Duration::from_secs(2), Some("main")),
            Some(super::OutputThroughputDisplay::Last(120.0))
        );
        assert_eq!(super::valid_output_rate(&completed), Some(55.0));
    }
}
