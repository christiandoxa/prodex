use std::env;
#[cfg(unix)]
use std::fs;
#[cfg(unix)]
use std::process::Command;

use crate::CLI_WIDTH;

pub fn current_cli_width() -> usize {
    terminal_width_chars().unwrap_or(CLI_WIDTH).max(1)
}

pub fn terminal_size_override_usize(env_key: &str) -> Option<usize> {
    env::var(env_key)
        .ok()
        .and_then(|value| parse_positive_size_override(&value))
}

fn parse_positive_size_override(value: &str) -> Option<usize> {
    value.trim().parse().ok().filter(|size| *size > 0)
}

#[cfg(any(unix, test))]
fn parse_tty_dimensions(text: &str) -> Option<(usize, usize)> {
    let mut fields = text.split_whitespace();
    let rows = fields.next()?.parse().ok()?;
    let columns = fields.next()?.parse().ok()?;
    (rows > 0 && columns > 0).then_some((rows, columns))
}

#[cfg(unix)]
pub fn terminal_dimensions_from_tty() -> Option<(usize, usize)> {
    let tty = fs::File::open("/dev/tty").ok()?;
    let output = Command::new("stty").arg("size").stdin(tty).output().ok()?;
    if !output.status.success() {
        return None;
    }

    let text = String::from_utf8(output.stdout).ok()?;
    parse_tty_dimensions(&text)
}

#[cfg(not(unix))]
pub fn terminal_dimensions_from_tty() -> Option<(usize, usize)> {
    crossterm::terminal::size()
        .ok()
        .and_then(terminal_dimensions_from_crossterm_size)
}

#[cfg(any(test, not(unix)))]
fn terminal_dimensions_from_crossterm_size((columns, rows): (u16, u16)) -> Option<(usize, usize)> {
    (columns > 0 && rows > 0).then_some((usize::from(rows), usize::from(columns)))
}

pub fn terminal_width_chars() -> Option<usize> {
    terminal_size_override_usize("PRODEX_TERM_COLUMNS")
        .or_else(|| terminal_dimensions_from_tty().map(|(_, cols)| cols))
}

pub fn terminal_height_lines() -> Option<usize> {
    terminal_size_override_usize("PRODEX_TERM_LINES")
        .or_else(|| terminal_size_override_usize("LINES"))
        .or_else(|| terminal_dimensions_from_tty().map(|(rows, _)| rows))
}

#[cfg(test)]
mod tests {
    use super::{
        parse_positive_size_override, parse_tty_dimensions, terminal_dimensions_from_crossterm_size,
    };

    #[test]
    fn terminal_dimension_fields_preserve_tty_and_override_contracts() {
        assert_eq!(
            parse_positive_size_override(" \u{2003}+24\u{3000}"),
            Some(24),
        );
        assert_eq!(parse_positive_size_override("0"), None);
        assert_eq!(parse_positive_size_override("-24"), None);
        assert_eq!(parse_tty_dimensions(" 48 132 trailing"), Some((48, 132)));
        assert_eq!(parse_tty_dimensions("48 malformed"), None);
        assert_eq!(parse_tty_dimensions("0 0"), None);
        assert_eq!(parse_tty_dimensions("0 80"), None);
        assert_eq!(parse_tty_dimensions("24 0"), None);
    }

    #[test]
    fn crossterm_dimensions_preserve_rows_and_columns() {
        assert_eq!(
            terminal_dimensions_from_crossterm_size((120, 40)),
            Some((40, 120))
        );
        assert_eq!(terminal_dimensions_from_crossterm_size((0, 40)), None);
    }
}
