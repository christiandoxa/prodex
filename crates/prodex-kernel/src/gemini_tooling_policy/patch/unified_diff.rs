use super::{BEGIN_PATCH, END_PATCH, MAX_INPUT_BYTES, Patch, lines, next_line};
use crate::KernelError;

const SECTION_HEADER: &str = "diff --git ";

enum SectionBoundary {
    GitHeader,
    HeaderPair,
}

fn header_pair<'a>(line: &'a str, tail: &'a str) -> Option<(&'a str, &'a str, &'a str)> {
    let old = line.strip_prefix("--- ")?;
    let (line, remaining) = next_line(tail)?;
    let new = line.strip_prefix("+++ ")?;
    Some((old, new, remaining))
}

fn section_end(mut tail: &str, boundary: SectionBoundary) -> &str {
    while let Some((line, remaining)) = next_line(tail) {
        if line.starts_with(SECTION_HEADER)
            || matches!(boundary, SectionBoundary::HeaderPair)
                && header_pair(line, remaining).is_some()
        {
            return tail;
        }
        tail = remaining;
    }
    tail
}

fn space(character: char) -> bool {
    matches!(character, ' ' | '\t' | '\n' | '\x0b' | '\x0c' | '\r')
}

fn path(header: &str) -> Option<&str> {
    let path = if header.starts_with('"') && header.ends_with('"') {
        header.get(1..header.len() - 1)?
    } else {
        header
    };
    if path == "/dev/null" {
        return None;
    }
    let path = path
        .strip_prefix("a/")
        .or_else(|| path.strip_prefix("b/"))
        .unwrap_or(path)
        .trim_matches(space);
    (!path.is_empty()).then_some(path)
}

fn append_update(patch: &mut Patch, old: &str, new: &str, body: &str) -> Result<bool, KernelError> {
    patch.line(&["*** Update File: ", old])?;
    if old != new {
        patch.line(&["*** Move to: ", new])?;
    }

    let mut in_hunk = false;
    let mut changed = false;
    for line in lines(body) {
        if let Some(header) = line.strip_prefix("@@") {
            let context = header
                .split_once("@@")
                .map_or("", |(_, context)| context.trim_matches(space));
            if context.is_empty() {
                patch.line(&["@@"])?;
            } else {
                patch.line(&["@@ ", context])?;
            }
            in_hunk = true;
        } else if in_hunk {
            match line.as_bytes().first() {
                Some(b'+' | b'-') => {
                    patch.line(&[line])?;
                    changed = true;
                }
                Some(b' ') => patch.line(&[line])?,
                _ if line == "\\ No newline at end of file" => patch.line(&["*** End of File"])?,
                _ => {}
            }
        }
    }
    Ok(changed)
}

fn append_section(mut section: &str, patch: &mut Patch) -> Result<bool, KernelError> {
    let (old, new, body) = loop {
        let Some((line, tail)) = next_line(section) else {
            return Ok(false);
        };
        if let Some(headers) = header_pair(line, tail) {
            break headers;
        }
        section = tail;
    };
    let checkpoint = patch.0.len();
    let changed = match (path(old), path(new)) {
        (None, Some(new)) => {
            patch.line(&["*** Add File: ", new])?;
            let mut added = false;
            for line in lines(body) {
                if line.starts_with('+') && !line.starts_with("+++") {
                    patch.line(&[line])?;
                    added = true;
                }
            }
            added
        }
        (Some(old), None) => {
            patch.line(&["*** Delete File: ", old])?;
            true
        }
        (Some(old), Some(new)) => append_update(patch, old, new, body)?,
        (None, None) => false,
    };
    if !changed {
        patch.0.truncate(checkpoint);
    }
    Ok(changed)
}

pub fn gemini_unified_diff_to_apply_patch(input: &str) -> Result<Option<String>, KernelError> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(KernelError::InvalidInput);
    }
    let mut patch = Patch::default();
    patch.line(&[BEGIN_PATCH])?;
    let mut tail = input;
    let mut converted = false;
    while let Some((line, remaining)) = next_line(tail) {
        let end = if line.starts_with(SECTION_HEADER) {
            section_end(remaining, SectionBoundary::GitHeader)
        } else if let Some((_, _, body)) = header_pair(line, remaining) {
            section_end(body, SectionBoundary::HeaderPair)
        } else {
            tail = remaining;
            continue;
        };
        converted |= append_section(&tail[..tail.len() - end.len()], &mut patch)?;
        tail = end;
    }
    if !converted {
        return Ok(None);
    }
    patch.line(&[END_PATCH])?;
    Ok(Some(patch.0))
}
