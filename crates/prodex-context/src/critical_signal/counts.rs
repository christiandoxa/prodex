pub(super) fn counts_for_line(line: &str) -> [usize; 7] {
    let line = signal_line(line);
    let lower = line.to_ascii_lowercase();
    [
        usize::from(is_error_line(line, &lower)),
        count_file_locations(line),
        usize::from(line.starts_with("@@ ")),
        usize::from(is_test_failure(line)),
        usize::from(
            ["exit status", "exit code", "exit_status"]
                .iter()
                .any(|marker| lower.contains(marker)),
        ),
        usize::from(
            [
                "stack backtrace:",
                "Traceback (most recent call last):",
                "Stack trace:",
                "stack trace:",
                "Backtrace:",
                "Caused by:",
            ]
            .iter()
            .any(|prefix| line.starts_with(prefix)),
        ),
        usize::from(is_rust_diagnostic(line)),
    ]
}

fn signal_line(line: &str) -> &str {
    let line = line.trim();
    line.strip_prefix('L')
        .and_then(|rest| rest.split_once(": "))
        .filter(|(number, _)| ascii_digits(number))
        .map_or(line, |(_, message)| message.trim())
}

fn is_error_line(line: &str, lower: &str) -> bool {
    if let Some(count) = lower
        .strip_prefix("error:")
        .or_else(|| lower.strip_prefix("errors:"))
        && let Some(rest) = count
            .trim_start_matches([' ', '\t', ':', '=', '('])
            .strip_prefix('0')
        && rest
            .trim_start_matches('0')
            .trim_start_matches([' ', '\t', ')'])
            .is_empty()
    {
        return false;
    }

    [
        "error:",
        "error[",
        "error ",
        r"error\t",
        "fatal:",
        "panic:",
        "npm err!",
        "npm error",
        "pnpm error",
        "yarn error",
        "bun error",
        "failed ",
        "fail ",
    ]
    .iter()
    .any(|prefix| lower.starts_with(prefix))
        || line.starts_with("e   ")
        || line.starts_with("E   ")
        || ["panicked at", "status=error", "level=error", "exception"]
            .iter()
            .any(|marker| lower.contains(marker))
        || line.contains("\"error\"")
        || line
            .split_once(':')
            .is_some_and(|(prefix, _)| prefix.ends_with("Error") || prefix.ends_with("Exception"))
}

fn is_test_failure(line: &str) -> bool {
    ["FAIL ", "FAILED ", "test result: FAILED", "failures:"]
        .iter()
        .any(|prefix| line.starts_with(prefix))
        || (line.starts_with("---- ") && line.contains(" ----"))
        || line.contains(" ... FAILED")
}

fn is_rust_diagnostic(line: &str) -> bool {
    [
        "error:", "error[", "warning:", "warning[", "--> ", "::: ", "= note:", "= help:", "help:",
        "note:",
    ]
    .iter()
    .any(|prefix| line.starts_with(prefix))
        || line.contains("clippy::")
}

fn count_file_locations(line: &str) -> usize {
    let mut count = line
        .split_whitespace()
        .map(|token| {
            usize::from(token_contains_location(token)) + usize::from(paren_location(token))
        })
        .sum::<usize>();
    if line.contains("line_number") && (line.contains(".rs") || line.contains(".md")) {
        count += 1;
    }
    count += usize::from(python_location(line));
    if count == 0 && embedded_location(line) {
        return 1;
    }
    count
}

fn token_contains_location(token: &str) -> bool {
    let token = token
        .trim_matches(['"', '\'', '`', ',', ';', '(', ')', '[', ']', '{', '}'])
        .trim_end_matches([':', '.']);
    if token.contains("://") {
        return false;
    }
    let Some((candidate, column)) = token.rsplit_once(':') else {
        return false;
    };
    let Some((path, line)) = candidate.rsplit_once(':') else {
        return false;
    };
    !path.is_empty()
        && !line.is_empty()
        && ascii_digits(column)
        && looks_like_path(if ascii_digits(line) { path } else { line })
}

fn python_location(line: &str) -> bool {
    let Some(path) = line.strip_prefix("File ") else {
        return false;
    };
    let Some(quote @ ('\'' | '"')) = path.chars().next() else {
        return false;
    };
    let Some((path, after)) = path[1..].split_once(quote) else {
        return false;
    };
    looks_like_path(path)
        && after
            .split_once(", line ")
            .is_some_and(|(_, number)| number.as_bytes().first().is_some_and(u8::is_ascii_digit))
}

fn paren_location(token: &str) -> bool {
    let Some((path, rest)) = token.split_once('(') else {
        return false;
    };
    let Some((position, _)) = rest.split_once(')') else {
        return false;
    };
    let Some((line, column)) = position.split_once(',') else {
        return false;
    };
    looks_like_path(path) && ascii_digits(line) && ascii_digits(column)
}

fn embedded_location(line: &str) -> bool {
    let mut path_like = false;
    for (index, byte) in line.bytes().enumerate() {
        if byte <= b' ' || matches!(byte, b'"' | b'\'' | b',' | b';' | b'[' | b']' | b'{' | b'}') {
            path_like = false;
        } else if matches!(byte, b'/' | b'\\' | b'.') {
            path_like = true;
        } else if byte == b':'
            && path_like
            && let Some((row, column)) = line[index + 1..].split_once(':')
            && ascii_digits(row)
            && column.as_bytes().first().is_some_and(u8::is_ascii_digit)
        {
            return true;
        }
    }
    false
}

fn looks_like_path(path: &str) -> bool {
    let path = path.trim_matches(['<', '>', '-', ':', ' ']);
    path.contains(['/', '\\'])
        || path.rsplit_once('.').is_some_and(|(stem, extension)| {
            !stem.is_empty()
                && !extension.is_empty()
                && extension.len() <= 12
                && extension
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
        })
}

fn ascii_digits(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|byte| byte.is_ascii_digit())
}
