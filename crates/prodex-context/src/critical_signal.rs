use serde::Serialize;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize)]
pub struct CriticalSignalCounts {
    pub errors: usize,
    pub file_locations: usize,
    pub diff_hunks: usize,
    pub test_failures: usize,
    pub exit_codes: usize,
    pub stack_markers: usize,
    pub rust_diagnostics: usize,
}

impl CriticalSignalCounts {
    pub fn total(self) -> usize {
        self.values()
            .into_iter()
            .try_fold(0_usize, usize::checked_add)
            .filter(|total| i64::try_from(*total).is_ok())
            .expect("critical signal total exceeds supported range")
    }

    pub fn is_empty(self) -> bool {
        self.total() == 0
    }

    fn values(self) -> [usize; 7] {
        [
            self.errors,
            self.file_locations,
            self.diff_hunks,
            self.test_failures,
            self.exit_codes,
            self.stack_markers,
            self.rust_diagnostics,
        ]
    }

    fn from_values(values: [usize; 7]) -> Self {
        Self {
            errors: values[0],
            file_locations: values[1],
            diff_hunks: values[2],
            test_failures: values[3],
            exit_codes: values[4],
            stack_markers: values[5],
            rust_diagnostics: values[6],
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CriticalSignalSelfCheck {
    pub before: CriticalSignalCounts,
    pub after: CriticalSignalCounts,
    pub lost: CriticalSignalCounts,
    pub gained: CriticalSignalCounts,
}

impl CriticalSignalSelfCheck {
    pub fn passed(self) -> bool {
        critical_signal_available() && self.lost.is_empty()
    }

    pub fn has_loss(self) -> bool {
        !self.passed()
    }
}

/// Reports whether Mojo critical-signal operations are available.
pub const fn critical_signal_available() -> bool {
    true
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CriticalSignalLineRange {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct CriticalSignalLineRangeOptions {
    pub context_lines: usize,
    pub max_ranges: usize,
    pub max_range_lines: usize,
}

impl Default for CriticalSignalLineRangeOptions {
    fn default() -> Self {
        Self {
            context_lines: 1,
            max_ranges: 32,
            max_range_lines: 6,
        }
    }
}

pub fn count_critical_signals(input: &str) -> CriticalSignalCounts {
    let analysis = prodex_mojo_core::rich::analyze_context(input)
        .expect("Mojo context analysis returned invalid structured output");
    CriticalSignalCounts {
        errors: analysis.counts[0],
        file_locations: analysis.counts[1],
        diff_hunks: analysis.counts[2],
        test_failures: analysis.counts[3],
        exit_codes: analysis.counts[4],
        stack_markers: analysis.counts[5],
        rust_diagnostics: analysis.counts[6],
    }
}

pub fn critical_signal_self_check(before: &str, after: &str) -> CriticalSignalSelfCheck {
    let before = count_critical_signals(before);
    let after = count_critical_signals(after);
    let before_values = before.values();
    let after_values = after.values();
    let lost =
        std::array::from_fn(|index| before_values[index].saturating_sub(after_values[index]));
    let gained =
        std::array::from_fn(|index| after_values[index].saturating_sub(before_values[index]));
    CriticalSignalSelfCheck {
        before,
        after,
        lost: CriticalSignalCounts::from_values(lost),
        gained: CriticalSignalCounts::from_values(gained),
    }
}

pub fn critical_signal_lost_line_ranges(before: &str, after: &str) -> Vec<CriticalSignalLineRange> {
    critical_signal_lost_line_ranges_with_options(
        before,
        after,
        CriticalSignalLineRangeOptions::default(),
    )
}

pub fn critical_signal_lost_line_ranges_with_options(
    before: &str,
    after: &str,
    options: CriticalSignalLineRangeOptions,
) -> Vec<CriticalSignalLineRange> {
    let check = critical_signal_self_check(before, after);
    if check.passed() || options.max_ranges == 0 {
        return Vec::new();
    }

    let (before_rows, mut after_available, line_count) =
        critical_signal_rows(before, after).expect("critical-signal rows fit the Mojo ABI");
    select_lost_line_ranges(
        &before_rows,
        &mut after_available,
        check.lost.values(),
        line_count,
        options,
    )
    .unwrap_or_else(|error| {
        panic!(
            "critical signal range selection failed: {error:?}; before_rows={} after_available={} line_count={} lost={:?} options={options:?}",
            before_rows.len(),
            after_available.len(),
            line_count,
            check.lost.values(),
        )
    })
}

fn select_lost_line_ranges(
    before_rows: &[i64],
    after_available: &mut [i64],
    mut remaining: [usize; 7],
    line_count: usize,
    options: CriticalSignalLineRangeOptions,
) -> Result<Vec<CriticalSignalLineRange>, prodex_mojo_core::MojoError> {
    use prodex_mojo_core::MojoError;

    const MAX_LINES: usize = 65_536;
    const MAX_KEYS: usize = 65_536;
    const MAX_RANGES: usize = 1_024;

    let (rows, unaligned) = before_rows.as_chunks::<8>();
    if line_count > MAX_LINES
        || after_available.len() > MAX_KEYS
        || options.max_ranges > MAX_RANGES
        || options.context_lines > MAX_LINES
        || options.max_range_lines > MAX_LINES
        || rows.len() != line_count
        || !unaligned.is_empty()
        || rows
            .iter()
            .any(|[key, counts @ ..]| *key < -1 || counts.iter().any(|count| *count < 0))
        || after_available.iter().any(|count| *count < 0)
    {
        return Err(MojoError::InvalidInput);
    }
    if options.max_ranges == 0 {
        return Ok(Vec::new());
    }
    if remaining.iter().any(|count| i64::try_from(*count).is_err()) {
        return Err(MojoError::InvalidInput);
    }

    let mut ranges: Vec<CriticalSignalLineRange> = Vec::new();
    for (index, [key, counts @ ..]) in rows.iter().enumerate() {
        if remaining.iter().all(|count| *count == 0) {
            break;
        }
        if *key == -1 {
            continue;
        }
        let available = usize::try_from(*key)
            .ok()
            .and_then(|key| after_available.get_mut(key))
            .ok_or(MojoError::InvalidOutput)?;
        if *available > 0 {
            *available -= 1;
            continue;
        }
        if !remaining
            .iter()
            .zip(counts)
            .any(|(lost, count)| *lost > 0 && *count > 0)
        {
            continue;
        }

        let line = index + 1;
        let context_budget = options.max_range_lines.max(1) - 1;
        let right = options.context_lines.min(line_count - line);
        // Equal context on both sides loses the later line first.
        let left = options
            .context_lines
            .min(line - 1)
            .min(context_budget - right.min(context_budget / 2));
        let right = right.min(context_budget - left);
        let range = CriticalSignalLineRange {
            start: line - left,
            end: line + right,
        };
        if let Some(previous) = ranges
            .last_mut()
            .filter(|previous| range.start < previous.end)
        {
            previous.end = previous.end.max(range.end);
        } else if ranges.len() < options.max_ranges {
            ranges.push(range);
        } else {
            break;
        }

        for (lost, count) in remaining.iter_mut().zip(counts) {
            *lost = lost.saturating_sub(usize::try_from(*count).unwrap_or(usize::MAX));
        }
    }
    Ok(ranges)
}

fn critical_signal_rows(
    before: &str,
    after: &str,
) -> Result<(Vec<i64>, Vec<i64>, usize), prodex_mojo_core::MojoError> {
    let before = prodex_mojo_core::context::normalize_command_output(before)?;
    let after = prodex_mojo_core::context::normalize_command_output(after)?;
    let before_lines = lines(&before);
    let after_lines = lines(&after);
    let before_text = before_lines
        .iter()
        .map(|line| line.trim())
        .collect::<Vec<_>>();
    let after_text = after_lines
        .iter()
        .map(|line| line.trim())
        .collect::<Vec<_>>();
    let before_counts = prodex_mojo_core::rich::signal_counts_batch(&before_text)?;
    let after_counts = prodex_mojo_core::rich::signal_counts_batch(&after_text)?;
    let before_input = before_lines
        .iter()
        .zip(before_counts)
        .map(
            |(line, counts)| prodex_mojo_core::context::ContextSignalLine {
                text: line.trim(),
                counts,
            },
        )
        .collect::<Vec<_>>();
    let after_input = after_lines
        .iter()
        .zip(after_counts)
        .map(
            |(line, counts)| prodex_mojo_core::context::ContextSignalLine {
                text: line.trim(),
                counts,
            },
        )
        .collect::<Vec<_>>();
    let rows = prodex_mojo_core::context::prepare_signal_rows(&before_input, &after_input)?;
    Ok((rows.before_rows, rows.after_available, before_lines.len()))
}

fn lines(input: &str) -> Vec<&str> {
    input
        .trim_end_matches('\n')
        .split('\n')
        .filter(|line| !(line.is_empty() && input.is_empty()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mojo_counts_and_diff_match_expected_fixture() {
        let before = concat!(
            "error[E0308]: mismatch\n",
            "noise\n",
            "src/lib.rs:12:5\n",
            "noise\n",
            "@@ -1,2 +1,3 @@\n",
            "noise\n",
            "test parses ... FAILED\n",
            "noise\n",
            "exit code 1\n",
            "noise\n",
            "stack backtrace:\n",
            "noise\n",
            "warning: unused variable\n",
        );
        let after = "error[E0308]: mismatch\nnoise\n";
        let expected_before = CriticalSignalCounts {
            errors: 1,
            file_locations: 1,
            diff_hunks: 1,
            test_failures: 1,
            exit_codes: 1,
            stack_markers: 1,
            rust_diagnostics: 2,
        };
        let expected_after = CriticalSignalCounts {
            errors: 1,
            rust_diagnostics: 1,
            ..CriticalSignalCounts::default()
        };
        let expected = CriticalSignalSelfCheck {
            before: expected_before,
            after: expected_after,
            lost: CriticalSignalCounts {
                file_locations: 1,
                diff_hunks: 1,
                test_failures: 1,
                exit_codes: 1,
                stack_markers: 1,
                rust_diagnostics: 1,
                ..CriticalSignalCounts::default()
            },
            gained: CriticalSignalCounts::default(),
        };

        assert!(critical_signal_available());
        assert_eq!(count_critical_signals(before), expected_before);
        assert_eq!(count_critical_signals(after), expected_after);
        let check = critical_signal_self_check(before, after);
        assert_eq!(check, expected);
        assert!(check.has_loss());
        assert_eq!(
            critical_signal_self_check(after, before),
            CriticalSignalSelfCheck {
                before: expected_after,
                after: expected_before,
                lost: CriticalSignalCounts::default(),
                gained: expected.lost,
            }
        );
    }

    #[test]
    fn mojo_lost_ranges_match_duplicate_line_fixture() {
        let before = "head\nerror: duplicate\na\nb\nc\nerror: duplicate\ntail\n";
        let after = "error: duplicate\n";
        let ranges = critical_signal_lost_line_ranges_with_options(
            before,
            after,
            CriticalSignalLineRangeOptions {
                context_lines: 1,
                max_ranges: 32,
                max_range_lines: 6,
            },
        );
        assert_eq!(ranges, [CriticalSignalLineRange { start: 5, end: 7 }]);
    }

    #[test]
    fn range_selection_preserves_ties_and_merges_only_strict_overlaps() {
        let options = CriticalSignalLineRangeOptions {
            context_lines: 2,
            max_ranges: 2,
            max_range_lines: 4,
        };
        let signal = [0, 1, 0, 0, 0, 0, 0, 0];
        let noise = [-1, 0, 0, 0, 0, 0, 0, 0];
        let mut rows = [noise; 8];
        rows[3] = signal;
        rows[6] = signal;
        let select = |rows: &[[i64; 8]; 8]| {
            select_lost_line_ranges(
                rows.as_flattened(),
                &mut [0],
                [2, 0, 0, 0, 0, 0, 0],
                rows.len(),
                options,
            )
            .unwrap()
        };
        assert_eq!(
            select(&rows),
            [
                CriticalSignalLineRange { start: 2, end: 5 },
                CriticalSignalLineRange { start: 5, end: 8 },
            ]
        );

        rows[6] = noise;
        rows[5] = signal;
        assert_eq!(
            select(&rows),
            [CriticalSignalLineRange { start: 2, end: 7 }]
        );
    }

    #[test]
    fn unchanged_text_passes() {
        let text = "error: stable\nsrc/lib.rs:2:1\n";
        assert!(critical_signal_self_check(text, text).passed());
    }

    #[test]
    fn total_covers_every_signal_category_and_empty_input() {
        let counts = CriticalSignalCounts {
            errors: 2,
            file_locations: 3,
            diff_hunks: 5,
            test_failures: 7,
            exit_codes: 11,
            stack_markers: 13,
            rust_diagnostics: 17,
        };
        assert_eq!(counts.total(), 58);
        assert!(!counts.is_empty());
        assert!(CriticalSignalCounts::default().is_empty());
        assert_eq!(
            CriticalSignalCounts {
                errors: i64::MAX as usize,
                ..CriticalSignalCounts::default()
            }
            .total(),
            i64::MAX as usize
        );
    }

    #[test]
    #[should_panic(expected = "critical signal total exceeds supported range")]
    fn total_rejects_counters_over_the_signed_range() {
        CriticalSignalCounts {
            errors: i64::MAX as usize,
            file_locations: 1,
            ..CriticalSignalCounts::default()
        }
        .total();
    }
}
