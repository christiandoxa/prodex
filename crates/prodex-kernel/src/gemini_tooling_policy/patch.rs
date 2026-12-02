use crate::KernelError;

mod unified_diff;

pub use unified_diff::gemini_unified_diff_to_apply_patch;

const MAX_INPUT_BYTES: usize = 4 * 1024 * 1024;
const MAX_OUTPUT_BYTES: usize = 16 * 1024 * 1024;
const BEGIN_PATCH: &str = "*** Begin Patch";
const END_PATCH: &str = "*** End Patch";

#[derive(Default)]
struct Patch(String);

impl Patch {
    fn line(&mut self, chunks: &[&str]) -> Result<(), KernelError> {
        let newline = !self.0.is_empty();
        let length = chunks.iter().map(|chunk| chunk.len()).sum::<usize>() + usize::from(newline);
        if length > MAX_OUTPUT_BYTES - self.0.len() {
            return Err(KernelError::Capacity);
        }
        let required = self.0.len() + length;
        if required > self.0.capacity() {
            let capacity = (self.0.capacity() * 2).max(required).min(MAX_OUTPUT_BYTES);
            self.0
                .try_reserve_exact(capacity - self.0.len())
                .map_err(|_| KernelError::Capacity)?;
        }
        if newline {
            self.0.push('\n');
        }
        for chunk in chunks {
            self.0.push_str(chunk);
        }
        Ok(())
    }
}

fn next_line(text: &str) -> Option<(&str, &str)> {
    if text.is_empty() {
        return None;
    }
    let Some(end) = text.find(['\r', '\n']) else {
        return Some((text, ""));
    };
    let (line, tail) = text.split_at(end);
    Some((line, tail.strip_prefix("\r\n").unwrap_or(&tail[1..])))
}

fn lines(text: &str) -> impl Iterator<Item = &str> + Clone {
    std::iter::successors(next_line(text), |(_, tail)| next_line(tail)).map(|(line, _)| line)
}

/// Extracts an apply-patch block and supplies missing add-file prefixes.
pub fn gemini_apply_patch_block(input: &str) -> Result<Option<String>, KernelError> {
    if input.len() > MAX_INPUT_BYTES {
        return Err(KernelError::InvalidInput);
    }
    let block = lines(input).skip_while(|line| !line.trim_start().starts_with(BEGIN_PATCH));
    let mut ending = block.clone().skip(1);
    let Some(end) = ending.position(|line| line.trim_start().starts_with(END_PATCH)) else {
        return Ok(None);
    };

    let mut patch = Patch::default();
    let mut adding = false;
    for line in block.take(end + 2) {
        let add_header = line.starts_with("*** Add File: ");
        if line.starts_with("*** ") {
            adding = add_header;
        }
        if adding && !add_header && !line.starts_with('+') {
            patch.line(&["+", line])?;
        } else {
            patch.line(&[line])?;
        }
    }
    Ok(Some(patch.0))
}

/// Assembles an add-file or update-file patch from the edit arguments.
pub fn gemini_edit_patch(
    path: &str,
    old: Option<&str>,
    new: Option<&str>,
) -> Result<Option<String>, KernelError> {
    let path = path.trim();
    let Some(new) = new else {
        return Ok(None);
    };
    if path.is_empty()
        || path.len() > MAX_INPUT_BYTES
        || old.is_some_and(|value| value.len() > MAX_INPUT_BYTES)
        || new.len() > MAX_INPUT_BYTES
    {
        return Ok(None);
    }

    let mut patch = Patch::default();
    patch.line(&[BEGIN_PATCH])?;
    if let Some(old) = old.filter(|old| !old.is_empty()) {
        patch.line(&["*** Update File: ", path])?;
        patch.line(&["@@"])?;
        for line in lines(old) {
            patch.line(&["-", line])?;
        }
    } else {
        patch.line(&["*** Add File: ", path])?;
        if new.is_empty() {
            patch.line(&["+"])?;
        }
    }
    for line in lines(new) {
        patch.line(&["+", line])?;
    }
    patch.line(&[END_PATCH])?;
    Ok(Some(patch.0))
}
