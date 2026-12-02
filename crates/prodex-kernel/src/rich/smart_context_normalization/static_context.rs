use super::{KernelError, SmartContextNormalizationMode, normalize_smart_context_volatile};

const SMART_CONTEXT_MAX_BYTES: usize = 4 * 1024 * 1024;
const SMART_CONTEXT_STATIC_TEXT_LIMIT: usize = 256 * 1024;
const SMART_CONTEXT_PAYLOAD_MAX_BYTES: usize = 64 * 1024 * 1024;

/// Fully canonicalize static context, including volatile-line removal.
pub fn canonicalize_smart_context_static_text(text: &str) -> Result<String, KernelError> {
    if text.len() > SMART_CONTEXT_MAX_BYTES {
        return Err(KernelError::InvalidInput);
    }

    let mut output = String::with_capacity(text.len());
    let mut cursor = 0;
    let mut emitted = false;
    let mut last_nonblank = 0;
    while cursor < text.len() {
        let begin = cursor;
        while cursor < text.len() && !matches!(text.as_bytes()[cursor], b'\n' | b'\r') {
            cursor += 1;
        }
        let end = cursor;
        if cursor < text.len() {
            let delimiter = text.as_bytes()[cursor];
            cursor += 1;
            if delimiter == b'\r' && text.as_bytes().get(cursor) == Some(&b'\n') {
                cursor += 1;
            }
        }

        let line = text[begin..end].trim_end_matches(smart_context_whitespace);
        if smart_context_static_context_noise_line(line)? {
            continue;
        }

        let previous_len = output.len();
        if emitted {
            output.push('\n');
        }
        let segment_start = output.len();
        output.push_str(&normalize_smart_context_volatile(
            line,
            SmartContextNormalizationMode::StaticContext,
        )?);
        if !output[segment_start..]
            .trim_matches(smart_context_whitespace)
            .is_empty()
        {
            emitted = true;
            last_nonblank = output.len();
        } else if !emitted {
            output.truncate(previous_len);
        }
    }
    output.truncate(last_nonblank);
    Ok(output)
}

/// Classify one static-context line as volatile metadata.
pub fn smart_context_static_context_noise_line(line: &str) -> Result<bool, KernelError> {
    if line.len() > SMART_CONTEXT_MAX_BYTES {
        return Err(KernelError::InvalidInput);
    }
    Ok(is_static_noise(line))
}

fn is_static_noise(line: &str) -> bool {
    let mut line = line.trim_matches(smart_context_whitespace);
    if line.len() >= 7 && line.starts_with("<!--") && line.ends_with("-->") {
        line = line[4..line.len() - 3].trim_matches(smart_context_whitespace);
    }
    if let Some(rest) = line.strip_prefix("//") {
        line = rest.trim_start_matches(smart_context_whitespace);
    } else if let Some(rest) = line.strip_prefix('#').or_else(|| line.strip_prefix(';')) {
        line = rest.trim_start_matches(smart_context_whitespace);
    }

    let separator = line.find(':').or_else(|| line.find('='));
    let Some(separator) = separator else {
        return false;
    };
    let key = &line[..separator];
    if [
        "generated",
        "generated at",
        "generated on",
        "last generated",
        "last generated at",
        "timestamp",
        "current date",
        "current time",
        "current datetime",
        "as of",
        "last updated",
        "updated at",
        "run id",
        "request id",
        "trace id",
        "session id",
    ]
    .into_iter()
    .any(|expected| key_matches(key, expected))
    {
        if ["run id", "request id", "trace id", "session id"]
            .into_iter()
            .any(|expected| key_matches(key, expected))
        {
            return true;
        }
        return static_noise_value(&line[separator + 1..]);
    }
    false
}

fn static_noise_value(value: &str) -> bool {
    let value = value.trim_matches(smart_context_whitespace);
    value.is_empty()
        || value.bytes().any(|byte| byte.is_ascii_digit())
        || ["now", "today", "yesterday", "tomorrow"]
            .into_iter()
            .any(|word| value.eq_ignore_ascii_case(word))
}

fn key_matches(value: &str, expected: &str) -> bool {
    if normalized_key_matches(value, expected) {
        return true;
    }
    let prefixed = format!("prodex {expected}");
    normalized_key_matches(value, &prefixed)
}

fn normalized_key_matches(value: &str, expected: &str) -> bool {
    let mut expected = expected.chars();
    let mut pending_space = false;
    let mut output_nonempty = false;
    for ch in value.trim_matches(smart_context_whitespace).chars() {
        if smart_context_whitespace(ch) || matches!(ch, '-' | '_') {
            pending_space |= output_nonempty;
            continue;
        }
        if pending_space {
            if expected.next() != Some(' ') {
                return false;
            }
            pending_space = false;
        }
        if expected.next() != Some(ch.to_ascii_lowercase()) {
            return false;
        }
        output_nonempty = true;
    }
    expected.next().is_none()
}

fn smart_context_whitespace(ch: char) -> bool {
    matches!(
        ch,
        '\t'..='\r'
            | ' '
            | '\u{0085}'
            | '\u{00a0}'
            | '\u{1680}'
            | '\u{2000}'..='\u{200a}'
            | '\u{2028}'..='\u{2029}'
            | '\u{202f}'
            | '\u{205f}'
            | '\u{3000}'
    )
}

/// Borrowed static payload pieces. The caller owns IDs, text, and hashes.
#[derive(Debug, Clone, Copy)]
pub struct SmartContextStaticPayloadItem<'a> {
    pub id: &'a str,
    pub canonical_text: &'a str,
    pub byte_len: usize,
}

/// Serialize the stable prompt-cache payload for ordered static items.
pub fn smart_context_static_prompt_payload(
    items: &[SmartContextStaticPayloadItem<'_>],
) -> Result<String, KernelError> {
    if items.len() > 128 {
        return Err(KernelError::Capacity);
    }
    if items.iter().any(|item| {
        item.id.len() > SMART_CONTEXT_MAX_BYTES
            || item.canonical_text.len() > SMART_CONTEXT_MAX_BYTES
    }) {
        return Err(KernelError::InvalidInput);
    }
    let capacity = items
        .iter()
        .try_fold(48usize, |size, item| {
            size.checked_add(item.id.len())?
                .checked_add(item.canonical_text.len())?
                .checked_add(64)
        })
        .ok_or(KernelError::InvalidInput)?;
    if capacity > SMART_CONTEXT_PAYLOAD_MAX_BYTES {
        return Err(KernelError::Capacity);
    }

    let mut output = String::with_capacity(capacity);
    output.push_str("prodex-smart-context-static-prompt-cache-v1\n");
    for item in items {
        output.push_str("id-bytes:");
        output.push_str(&item.id.len().to_string());
        output.push('\n');
        output.push_str(item.id);
        output.push_str("\ntext-bytes:");
        output.push_str(&item.byte_len.to_string());
        output.push('\n');
        output.push_str(item.canonical_text);
        output.push('\n');
    }
    Ok(output)
}

/// Trim, slash-normalize, and bound a static-context item ID.
pub fn smart_context_static_bounded_id(
    id: &str,
    compute_hash: impl FnOnce() -> String,
) -> Result<String, KernelError> {
    let trimmed = id.trim_matches(smart_context_whitespace);
    let truncated = trimmed.len() > 256;
    let prefix_end = if truncated {
        utf8_prefix_end(trimmed, 256)
    } else {
        trimmed.len()
    };
    let prefix = trimmed[..prefix_end].replace('\\', "/");
    let mut output = prefix;
    if truncated {
        let digest = compute_hash();
        if digest.len() > 256 {
            return Err(KernelError::InvalidInput);
        }
        output.push_str("<id-hash=");
        output.push_str(&digest);
        output.push('>');
    }
    if output.len() > 512 {
        return Err(KernelError::Capacity);
    }
    Ok(output)
}

/// Bound and canonicalize static text, requesting the original-text hash only when truncated.
pub fn smart_context_static_bounded_text(
    text: &str,
    compute_hash: impl FnOnce() -> String,
) -> Result<String, KernelError> {
    let truncated = text.len() > SMART_CONTEXT_STATIC_TEXT_LIMIT;
    let prefix_end = if truncated {
        utf8_prefix_end(text, SMART_CONTEXT_STATIC_TEXT_LIMIT)
    } else {
        text.len()
    };
    let mut output = canonicalize_smart_context_static_text(&text[..prefix_end])?;
    if truncated {
        let digest = compute_hash();
        if digest.len() > 256 {
            return Err(KernelError::InvalidInput);
        }
        output.push_str(&format!(
            "\npsc static fingerprint item truncated bytes={} hash={digest}",
            text.len()
        ));
    }
    let maximum = prefix_end
        .min(SMART_CONTEXT_STATIC_TEXT_LIMIT)
        .checked_mul(5)
        .and_then(|size| size.checked_add(16 + 256))
        .ok_or(KernelError::InvalidInput)?;
    if output.len() > maximum {
        return Err(KernelError::InvalidOutput);
    }
    Ok(output)
}

fn utf8_prefix_end(text: &str, max_bytes: usize) -> usize {
    let mut end = max_bytes.min(text.len());
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    end
}
