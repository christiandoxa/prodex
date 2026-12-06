use serde::Serialize;
use std::borrow::Cow;
use std::collections::{HashMap, hash_map::Entry};

mod counts;

/// Maximum input accepted by the critical-signal counter and line-range search.
pub const MAX_CRITICAL_SIGNAL_INPUT_BYTES: usize = 1_048_576;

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
        self.lost.is_empty()
    }

    pub fn has_loss(self) -> bool {
        !self.passed()
    }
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
    assert!(
        input.len() <= MAX_CRITICAL_SIGNAL_INPUT_BYTES,
        "critical signal input exceeds safe size limit ({MAX_CRITICAL_SIGNAL_INPUT_BYTES} bytes)"
    );
    let totals =
        aggregate_signal_counts(input).expect("invalid UTF-8 after removing terminal controls");
    CriticalSignalCounts::from_values(totals)
}

fn aggregate_signal_counts(input: &str) -> Result<[usize; 7], std::string::FromUtf8Error> {
    let mut totals = [0; 7];
    for line in input.split(['\r', '\n']) {
        let line = strip_terminal_controls(line)?;
        for (total, count) in totals.iter_mut().zip(counts::counts_for_line(&line)) {
            *total += count;
        }
    }
    Ok(totals)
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
    try_critical_signal_lost_line_ranges_with_options(before, after, options).unwrap_or_default()
}

/// Returns `None` when the input or options exceed the scanner's limits.
pub fn try_critical_signal_lost_line_ranges_with_options(
    before: &str,
    after: &str,
    options: CriticalSignalLineRangeOptions,
) -> Option<Vec<CriticalSignalLineRange>> {
    if before.len().max(after.len()) > MAX_CRITICAL_SIGNAL_INPUT_BYTES {
        return None;
    }
    let check = critical_signal_self_check(before, after);
    if check.passed() || options.max_ranges == 0 {
        return Some(Vec::new());
    }

    let mut rows = critical_signal_rows(before, after).ok()?;
    select_lost_line_ranges(
        &rows.before,
        &mut rows.after_available,
        check.lost.values(),
        options,
    )
    .ok()
}

const MAX_SIGNAL_LINES: usize = 65_536;
const MAX_SIGNAL_KEYS: usize = 65_536;
const MAX_SIGNAL_RANGES: usize = 1_024;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SignalError {
    InvalidInput,
    InvalidOutput,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct SignalRow {
    key: Option<usize>,
    counts: [usize; 7],
}

#[derive(Debug, PartialEq, Eq)]
struct SignalRows {
    before: Vec<SignalRow>,
    after_available: Vec<usize>,
}

fn select_lost_line_ranges(
    before_rows: &[SignalRow],
    after_available: &mut [usize],
    mut remaining: [usize; 7],
    options: CriticalSignalLineRangeOptions,
) -> Result<Vec<CriticalSignalLineRange>, SignalError> {
    if options.max_ranges > MAX_SIGNAL_RANGES
        || options.context_lines > MAX_SIGNAL_LINES
        || options.max_range_lines > MAX_SIGNAL_LINES
    {
        return Err(SignalError::InvalidInput);
    }
    if options.max_ranges == 0 {
        return Ok(Vec::new());
    }
    if remaining.iter().any(|count| i64::try_from(*count).is_err()) {
        return Err(SignalError::InvalidInput);
    }

    let line_count = before_rows.len();
    let mut ranges: Vec<CriticalSignalLineRange> = Vec::new();
    for (index, row) in before_rows.iter().enumerate() {
        if remaining.iter().all(|count| *count == 0) {
            break;
        }
        let Some(key) = row.key else {
            continue;
        };
        let available = after_available
            .get_mut(key)
            .ok_or(SignalError::InvalidOutput)?;
        if *available > 0 {
            *available -= 1;
            continue;
        }
        if !remaining
            .iter()
            .zip(&row.counts)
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

        for (lost, count) in remaining.iter_mut().zip(row.counts) {
            *lost = lost.saturating_sub(count);
        }
    }
    Ok(ranges)
}

/// Normalize terminal output for critical signal comparisons.
pub fn normalize_command_output(input: &str) -> Result<String, std::string::FromUtf8Error> {
    let cleaned = strip_terminal_controls(input)?;

    let mut output = String::with_capacity(cleaned.len());
    for line in cleaned.split_terminator('\n') {
        output.push_str(line.trim_end());
        // A final line without a terminator keeps the original output byte budget.
        if output.len() < input.len() {
            output.push('\n');
        }
    }
    while output.ends_with("\n\n") {
        output.pop();
    }
    Ok(output)
}

fn strip_terminal_controls(input: &str) -> Result<Cow<'_, str>, std::string::FromUtf8Error> {
    if let Some(first_control) = input
        .bytes()
        .position(|byte| matches!(byte, b'\x1b' | b'\r'))
    {
        let mut cleaned = Vec::with_capacity(input.len());
        cleaned.extend_from_slice(&input.as_bytes()[..first_control]);
        let mut bytes = input.as_bytes()[first_control..].iter().copied().peekable();
        while let Some(byte) = bytes.next() {
            match byte {
                b'\x1b' => match bytes.next_if(u8::is_ascii) {
                    Some(b'[') => {
                        let _ = bytes.find(|byte| (0x40..=0x7e).contains(byte));
                    }
                    Some(b']') => {
                        let mut previous_was_escape = false;
                        for byte in bytes.by_ref() {
                            if byte == b'\x07' || (previous_was_escape && byte == b'\\') {
                                break;
                            }
                            previous_was_escape = byte == b'\x1b';
                        }
                    }
                    _ => {}
                },
                b'\r' if bytes.peek() == Some(&b'\n') => {}
                b'\r' => cleaned.push(b'\n'),
                _ => cleaned.push(byte),
            }
        }
        String::from_utf8(cleaned).map(Cow::Owned)
    } else {
        Ok(Cow::Borrowed(input))
    }
}

fn critical_signal_rows(before: &str, after: &str) -> Result<SignalRows, SignalError> {
    let before = normalize_command_output(before).map_err(|_| SignalError::InvalidOutput)?;
    let after = normalize_command_output(after).map_err(|_| SignalError::InvalidOutput)?;
    let with_counts = |text| (text, counts::counts_for_line(text));
    prepare_signal_rows(
        signal_lines(&before).map(with_counts),
        signal_lines(&after).map(with_counts),
    )
}

fn signal_lines(input: &str) -> impl Iterator<Item = &str> {
    input
        .trim_end_matches('\n')
        .split('\n')
        .filter(move |line| !(line.is_empty() && input.is_empty()))
        .map(str::trim)
}

fn prepare_signal_rows<'a>(
    before: impl Iterator<Item = (&'a str, [usize; 7])>,
    after: impl Iterator<Item = (&'a str, [usize; 7])>,
) -> Result<SignalRows, SignalError> {
    let mut indices = HashMap::new();
    let mut after_available = Vec::new();
    // After rows reserve their keys before the before-only rows.
    for (index, (text, counts)) in after.enumerate() {
        if index == MAX_SIGNAL_LINES {
            return Err(SignalError::InvalidInput);
        }
        if let Some(key) = signal_key(text, counts, &mut indices, &mut after_available)? {
            after_available[key] += 1;
        }
    }

    let mut before_rows = Vec::new();
    for (text, counts) in before {
        if before_rows.len() == MAX_SIGNAL_LINES {
            return Err(SignalError::InvalidInput);
        }
        let key = signal_key(text, counts, &mut indices, &mut after_available)?;
        before_rows.push(SignalRow { key, counts });
    }
    Ok(SignalRows {
        before: before_rows,
        after_available,
    })
}

fn signal_key<'a>(
    text: &'a str,
    counts: [usize; 7],
    indices: &mut HashMap<&'a str, usize>,
    after_available: &mut Vec<usize>,
) -> Result<Option<usize>, SignalError> {
    if counts.iter().any(|count| i64::try_from(*count).is_err()) {
        return Err(SignalError::InvalidInput);
    }
    if counts.iter().all(|count| *count == 0) {
        return Ok(None);
    }
    match indices.entry(text) {
        Entry::Occupied(entry) => Ok(Some(*entry.get())),
        Entry::Vacant(entry) if after_available.len() < MAX_SIGNAL_KEYS => {
            let key = after_available.len();
            entry.insert(key);
            after_available.push(0);
            Ok(Some(key))
        }
        Entry::Vacant(_) => Err(SignalError::InvalidInput),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signal_counts_preserve_terminal_markers_and_location_formats() {
        let output = concat!(
            "L1: ERROR: (00)\r\n",
            "L2: \x1b[31merror: missing\x1b[0m\r",
            "File '/home/test-user/case.py', line 10\n",
            "A.rs(1,2) B.rs(3,4)\n",
            "@@ marker\n",
            "test topic ... FAILED\n",
            "Process exit_status unknown\n",
            "Stack trace:\n",
        );
        assert_eq!(
            count_critical_signals(output),
            CriticalSignalCounts {
                errors: 1,
                file_locations: 3,
                diff_hunks: 1,
                test_failures: 1,
                exit_codes: 1,
                stack_markers: 1,
                rust_diagnostics: 1,
            }
        );
    }

    #[test]
    #[should_panic(expected = "critical signal input exceeds safe size limit")]
    fn signal_counts_reject_text_above_the_byte_limit() {
        count_critical_signals(&"a".repeat(1_048_577));
    }

    #[test]
    fn command_output_normalization_preserves_unicode_and_embedded_nul() {
        let input = "\x1b[31m账户🙂e\u{301}\0東京 \r\n";
        assert_eq!(
            normalize_command_output(input).unwrap(),
            "账户🙂e\u{301}\0東京\n"
        );
        let input = "\x1b]title\x07a\r\x1b]title\x1b\\b\r\n\n";
        assert_eq!(normalize_command_output(input).unwrap(), "a\nb\n");
    }

    #[test]
    fn stray_escape_preserves_the_following_unicode_diagnostic() {
        let input = "error: \x1b東京🙂\n";
        assert_eq!(normalize_command_output(input).unwrap(), "error: 東京🙂\n");
        assert_eq!(count_critical_signals(input).errors, 1);
    }

    #[test]
    fn command_output_normalization_keeps_the_original_byte_budget() {
        assert_eq!(normalize_command_output("plain").unwrap(), "plain");
        assert_eq!(
            normalize_command_output("plain\u{2003}").unwrap(),
            "plain\n"
        );
        assert_eq!(normalize_command_output("\x1b[31m").unwrap(), "");
    }

    #[test]
    fn counts_and_diff_match_expected_fixture() {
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
    fn lost_ranges_match_duplicate_line_fixture() {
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
        assert_eq!(
            critical_signal_lost_line_ranges("error: context probe\n", ""),
            [CriticalSignalLineRange { start: 1, end: 1 }]
        );
    }

    #[test]
    fn lost_line_ranges_are_empty_when_the_line_budget_is_exceeded() {
        let mut before = "noise\n".repeat(MAX_SIGNAL_LINES);
        before.push_str("error: last line\n");
        assert!(critical_signal_lost_line_ranges(&before, "").is_empty());
    }

    #[test]
    fn signal_rows_reserve_after_keys_and_compare_bytes_after_nul() {
        let counts = [1, 0, 0, 0, 0, 0, 0];
        let before = [
            ("error: 🙂\0a", counts),
            ("error: 🙂\0b", counts),
            ("error: 🙂\0a", counts),
            ("no signal", [0; 7]),
        ];
        let after = [
            ("after only", counts),
            ("error: 🙂\0a", counts),
            ("error: 🙂\0a", counts),
        ];
        let rows = prepare_signal_rows(before.into_iter(), after.into_iter()).unwrap();
        assert_eq!(rows.after_available, [1, 2, 0]);
        assert_eq!(
            rows.before.iter().map(|row| row.key).collect::<Vec<_>>(),
            [Some(1), Some(2), Some(1), None]
        );
    }

    #[test]
    fn prepare_signal_rows_is_reentrant() {
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    let signal = ("error: 并行🙂\0", [1, 0, 0, 0, 0, 0, 0]);
                    for _ in 0..100 {
                        let rows =
                            prepare_signal_rows([signal, signal].into_iter(), [signal].into_iter())
                                .unwrap();
                        assert_eq!(rows.after_available, [1]);
                        assert!(rows.before.iter().all(|row| row.key == Some(0)));
                    }
                });
            }
        });
    }

    #[test]
    fn prepare_signal_rows_rejects_oversized_line_and_key_sets() {
        let noise = ("noise", [0; 7]);
        assert_eq!(
            prepare_signal_rows(
                std::iter::repeat_n(noise, MAX_SIGNAL_LINES + 1),
                std::iter::empty()
            ),
            Err(SignalError::InvalidInput)
        );

        let counts = [1, 0, 0, 0, 0, 0, 0];
        let keys = (0..MAX_SIGNAL_KEYS)
            .map(|key| key.to_string())
            .collect::<Vec<_>>();
        let signal_keys = || keys.iter().map(|key| (key.as_str(), counts));
        assert!(prepare_signal_rows([("0", counts)].into_iter(), signal_keys()).is_ok());
        assert_eq!(
            prepare_signal_rows([("new", counts)].into_iter(), signal_keys()),
            Err(SignalError::InvalidInput)
        );
    }

    #[test]
    fn range_selection_preserves_ties_and_merges_only_strict_overlaps() {
        let options = CriticalSignalLineRangeOptions {
            context_lines: 2,
            max_ranges: 2,
            max_range_lines: 4,
        };
        let signal = SignalRow {
            key: Some(0),
            counts: [1, 0, 0, 0, 0, 0, 0],
        };
        let noise = SignalRow {
            key: None,
            counts: [0; 7],
        };
        let mut rows = [noise; 8];
        rows[3] = signal;
        rows[6] = signal;
        let select = |rows: &[SignalRow]| {
            select_lost_line_ranges(rows, &mut [0], [2, 0, 0, 0, 0, 0, 0], options).unwrap()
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
