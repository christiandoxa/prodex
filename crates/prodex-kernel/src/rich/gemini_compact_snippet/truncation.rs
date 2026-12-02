use crate::KernelError;

const TAIL_MARKER: &str = "\n[truncated]";
const MIDDLE_MARKER: &str = "\n[... middle truncated ...]\n";

pub(super) struct CompactText {
    text: String,
    max_bytes: usize,
    truncated: bool,
}

impl CompactText {
    pub(super) fn new(max_bytes: usize) -> Result<Self, KernelError> {
        i64::try_from(max_bytes).map_err(|_| KernelError::InvalidInput)?;
        Ok(Self {
            text: String::new(),
            max_bytes,
            truncated: false,
        })
    }

    pub(super) fn append(&mut self, parts: &[&str]) -> Result<(), KernelError> {
        for part in parts {
            if self.truncated {
                break;
            }
            let end = part.floor_char_boundary(self.max_bytes - self.text.len());
            self.text
                .try_reserve(end)
                .map_err(|_| KernelError::Capacity)?;
            self.text.push_str(&part[..end]);
            self.truncated = end < part.len();
        }
        Ok(())
    }

    pub(super) fn is_truncated(&self) -> bool {
        self.truncated
    }

    pub(super) fn finish(mut self) -> Result<String, KernelError> {
        if self.truncated {
            let marker = &TAIL_MARKER[..TAIL_MARKER.len().min(self.max_bytes)];
            let end = self.text.floor_char_boundary(self.max_bytes - marker.len());
            self.text.truncate(end);
            self.text
                .try_reserve(marker.len())
                .map_err(|_| KernelError::Capacity)?;
            self.text.push_str(marker);
        }
        Ok(self.text)
    }
}

pub fn truncate_gemini_compact_utf8(text: &str, max_bytes: usize) -> Result<String, KernelError> {
    let mut output = CompactText::new(max_bytes)?;
    output.append(&[text])?;
    output.finish()
}

pub fn truncate_gemini_compact_utf8_edges(
    text: &str,
    max_bytes: usize,
) -> Result<String, KernelError> {
    let mut output = CompactText::new(max_bytes)?;
    if text.len() <= max_bytes {
        output.append(&[text])?;
    } else {
        let marker = &MIDDLE_MARKER[..MIDDLE_MARKER.len().min(max_bytes)];
        let retained = max_bytes - marker.len();
        let head_bytes = retained / 3;
        let tail_bytes = retained - head_bytes;
        let head = text.floor_char_boundary(head_bytes);
        let tail = text.ceil_char_boundary(text.len() - tail_bytes);
        output.append(&[&text[..head], marker, &text[tail..]])?;
    }
    output.finish()
}
