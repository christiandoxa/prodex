use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

pub fn format_text_sparkline(values: &[u64]) -> String {
    const BARS: [char; 8] = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let max = values.iter().copied().max().unwrap_or(0);
    if max == 0 {
        return "-".to_owned();
    }

    values
        .iter()
        .map(|&value| BARS[(u128::from(value) * 7 / u128::from(max)) as usize])
        .collect()
}

pub fn text_width(value: &str) -> usize {
    UnicodeWidthStr::width(value)
}

pub fn fit_cell(value: &str, width: usize) -> String {
    ellipsized_cell(value, width, |value, budget| {
        let (prefix, _) = cell_prefix(value, budget);
        format!("{prefix}...")
    })
}

pub fn middle_ellipsize(value: &str, width: usize) -> String {
    ellipsized_cell(value, width, |value, budget| {
        let (left, used) = cell_prefix(value, budget / 2);
        let mut remaining = budget - used;
        let mut suffix_start = value.len();
        for (index, ch) in value.char_indices().rev() {
            let cells = ch.width().unwrap_or(0);
            if cells > remaining {
                break;
            }
            remaining -= cells;
            suffix_start = index;
        }
        format!("{left}...{}", &value[suffix_start..])
    })
}

fn ellipsized_cell(
    value: &str,
    width: usize,
    truncate: impl FnOnce(&str, usize) -> String,
) -> String {
    match width {
        0 => String::new(),
        _ if text_width(value) <= width => value.to_owned(),
        1..=3 => ".".repeat(width),
        _ => truncate(value, width - 3),
    }
}

fn cell_prefix(value: &str, budget: usize) -> (&str, usize) {
    let mut used = 0;
    for (index, ch) in value.char_indices() {
        let cells = ch.width().unwrap_or(0);
        if cells > budget - used {
            return (&value[..index], used);
        }
        used += cells;
    }
    (value, used)
}

pub fn pad_cell(value: &str, width: usize) -> String {
    let value = fit_cell(value, width);
    let padding = width.saturating_sub(text_width(&value));
    format!("{value}{}", " ".repeat(padding))
}

pub fn chunk_token(token: &str, width: usize) -> Vec<String> {
    if token.is_empty() || width == 0 {
        return vec![String::new()];
    }
    let mut chunks = Vec::new();
    for_each_token_chunk(token, width, |text, _| chunks.push(text.to_owned()));
    chunks
}

/// Split by scalar cell widths. A glyph wider than the budget occupies its own chunk.
fn for_each_token_chunk(token: &str, width: usize, mut emit: impl FnMut(&str, usize)) {
    let mut start = 0;
    let mut used = 0;
    for (index, ch) in token.char_indices() {
        let cells = ch.width().unwrap_or(0);
        if used > 0 && cells > width - used {
            emit(&token[start..index], used);
            start = index;
            used = 0;
        }
        used += cells;
        if used >= width {
            let end = index + ch.len_utf8();
            emit(&token[start..end], used);
            start = end;
            used = 0;
        }
    }
    if start < token.len() {
        emit(&token[start..], used);
    }
}

pub fn wrap_text(input: &str, width: usize) -> Vec<String> {
    if input.is_empty() || width == 0 {
        return vec![String::new()];
    }
    let mut lines = Vec::new();
    for paragraph in input.lines() {
        let mut line = String::new();
        let mut used = 0;
        for token in paragraph.split_whitespace() {
            for_each_token_chunk(token, width, |chunk, cells| {
                if line.is_empty() {
                    used = cells;
                } else if used < width && cells < width - used {
                    line.push(' ');
                    used += 1 + cells;
                } else {
                    lines.push(std::mem::take(&mut line));
                    used = cells;
                }
                line.push_str(chunk);
            });
        }
        lines.push(line);
    }
    lines
}
