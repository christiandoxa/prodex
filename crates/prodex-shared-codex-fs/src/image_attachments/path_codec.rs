//! Preserve Windows backslash escaping in session path text.

use super::CODEX_SESSION_ATTACHMENT_REWRITE_MAX_BYTES;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum CodecError {
    InvalidInput,
    Capacity,
}

#[derive(Clone, Copy)]
enum Direction {
    Decode,
    Render,
}

impl Direction {
    fn run_width(self, run: usize, width: usize) -> Option<usize> {
        match self {
            Self::Decode => Some(run.div_ceil(width)),
            Self::Render => run.checked_mul(width),
        }
    }
}

pub(super) fn decode_session_path(raw: &str) -> Result<String, CodecError> {
    transcode(raw, raw, Direction::Decode)
}

pub(super) fn render_session_path(rendered: &str, raw: &str) -> Result<String, CodecError> {
    transcode(rendered, raw, Direction::Render)
}

fn chunks(path: &str) -> impl Iterator<Item = &[u8]> {
    path.as_bytes()
        .chunk_by(|left, right| (*left == b'\\') == (*right == b'\\'))
}

fn transcode(value: &str, template: &str, direction: Direction) -> Result<String, CodecError> {
    if value.len() as u64 > CODEX_SESSION_ATTACHMENT_REWRITE_MAX_BYTES
        || template.len() as u64 > CODEX_SESSION_ATTACHMENT_REWRITE_MAX_BYTES
    {
        return Err(CodecError::InvalidInput);
    }
    let width = chunks(template)
        .filter(|chunk| chunk[0] == b'\\')
        .map(<[u8]>::len)
        .min()
        .unwrap_or(1);
    let mut output = String::new();
    if width == 1 {
        output
            .try_reserve_exact(value.len())
            .map_err(|_| CodecError::Capacity)?;
        output.push_str(value);
        return Ok(output);
    }

    let required = chunks(value)
        .try_fold(0_usize, |len, chunk| {
            let count = if chunk[0] == b'\\' {
                direction.run_width(chunk.len(), width)?
            } else {
                chunk.len()
            };
            len.checked_add(count)
        })
        .ok_or(CodecError::Capacity)?;
    output
        .try_reserve_exact(required)
        .map_err(|_| CodecError::Capacity)?;
    let mut cursor = 0;
    for chunk in chunks(value) {
        let end = cursor + chunk.len();
        if chunk[0] == b'\\' {
            let count = direction
                .run_width(chunk.len(), width)
                .ok_or(CodecError::Capacity)?;
            output.extend(std::iter::repeat_n('\\', count));
        } else {
            // An ASCII backslash can only split the input at a UTF-8 boundary.
            output.push_str(&value[cursor..end]);
        }
        cursor = end;
    }
    Ok(output)
}
