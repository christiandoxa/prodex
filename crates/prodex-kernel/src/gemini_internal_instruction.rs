use crate::KernelError;

mod catalog;

use catalog::{LEAK_MARKERS, LEAK_PREFIXES, SAFE_STATUS_MARKERS};

const ECHO_WORDS: usize = 8;
const MAX_ECHO_WINDOWS: usize = 128;

fn contains_marker(text: &[u8], marker: &[u8]) -> bool {
    text.windows(marker.len())
        .any(|window| window.eq_ignore_ascii_case(marker))
}

fn is_leak(text: &str) -> bool {
    let text = text.trim().as_bytes();
    LEAK_PREFIXES.iter().any(|prefix| {
        text.get(..prefix.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(prefix))
    }) || LEAK_MARKERS
        .iter()
        .any(|marker| contains_marker(text, marker))
        || (contains_marker(text, b"all commands run with user privileges")
            && contains_marker(text, b"execute requested tool tasks"))
}

pub fn leak_text(text: &str) -> Result<bool, KernelError> {
    Ok(is_leak(text))
}

fn append_text(output: &mut [u8], written: &mut usize, text: &str) {
    let end = *written + text.len();
    output[*written..end].copy_from_slice(text.as_bytes());
    *written = end;
}

pub(crate) fn sanitize_into(text: &str, output: &mut [u8]) -> Result<Option<usize>, KernelError> {
    if output.len() < text.len() {
        return Err(KernelError::Capacity);
    }
    if !is_leak(text) {
        output[..text.len()].copy_from_slice(text.as_bytes());
        return Ok(Some(text.len()));
    }

    // Retained segments and their original-size separators fit in the input length.
    let mut written = 0;
    for paragraph in text
        .split("\n\n")
        .map(str::trim)
        .filter(|paragraph| !paragraph.is_empty())
    {
        let mut separator = if written > 0 { "\n\n" } else { "" };
        if !is_leak(paragraph) {
            append_text(output, &mut written, separator);
            append_text(output, &mut written, paragraph);
            continue;
        }
        for line in paragraph.lines().map(str::trim).filter(|line| {
            SAFE_STATUS_MARKERS
                .iter()
                .any(|marker| contains_marker(line.as_bytes(), marker))
        }) {
            append_text(output, &mut written, separator);
            append_text(output, &mut written, line);
            separator = "\n";
        }
    }
    Ok((written > 0).then_some(written))
}

pub fn sanitize_text(text: &str) -> Result<Option<String>, KernelError> {
    let mut output = vec![0_u8; text.len()];
    let Some(length) = sanitize_into(text, &mut output)? else {
        return Ok(None);
    };
    output.truncate(length);
    String::from_utf8(output)
        .map(Some)
        .map_err(|_| KernelError::InvalidOutput)
}

fn instruction_words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|ch: char| !(ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-')))
        .filter(|word| word.len() >= 2)
}

pub fn normalize_corpus(text: &str) -> Result<String, KernelError> {
    let mut output = String::with_capacity(text.len());
    for word in instruction_words(text) {
        if !output.is_empty() {
            output.push(' ');
        }
        output.extend(
            word.bytes()
                .map(|byte| char::from(byte.to_ascii_lowercase())),
        );
    }
    Ok(output)
}

fn contains_echo_window(corpus: &[u8], words: &[&str; ECHO_WORDS]) -> bool {
    let length = words.iter().map(|word| word.len()).sum::<usize>() + ECHO_WORDS - 1;
    corpus.windows(length).any(|mut candidate| {
        words.iter().enumerate().all(|(index, word)| {
            if index > 0 {
                let Some(remaining) = candidate.strip_prefix(b" ") else {
                    return false;
                };
                candidate = remaining;
            }
            let (actual, remaining) = candidate.split_at(word.len());
            candidate = remaining;
            word.bytes()
                .map(|byte| byte.to_ascii_lowercase())
                .eq(actual.iter().copied())
        })
    })
}

pub fn text_echoes(text: &str, corpus: &str) -> Result<bool, KernelError> {
    if corpus.is_empty() {
        return Ok(false);
    }
    let mut window = [""; ECHO_WORDS];
    for (index, word) in instruction_words(text)
        .take(ECHO_WORDS + MAX_ECHO_WINDOWS - 1)
        .enumerate()
    {
        window.rotate_left(1);
        window[ECHO_WORDS - 1] = word;
        if index >= ECHO_WORDS - 1 && contains_echo_window(corpus.as_bytes(), &window) {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_into_checks_capacity_before_discarding_text() {
        const TEXT: &str = "optimizer";
        let mut scratch = [b'?'; TEXT.len()];
        assert_eq!(
            sanitize_into(TEXT, &mut scratch[..TEXT.len() - 1]),
            Err(KernelError::Capacity)
        );
        assert_eq!(scratch, [b'?'; TEXT.len()]);

        assert_eq!(sanitize_into(TEXT, &mut scratch), Ok(None));
        assert_eq!(scratch, [b'?'; TEXT.len()]);
    }
}
