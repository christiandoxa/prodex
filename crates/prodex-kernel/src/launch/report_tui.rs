use crate::KernelError;

/// Terminal foreground selected for a dry-run report value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeLaunchTuiColor {
    Reset,
    Red,
    Green,
    Cyan,
}

/// Whole-line theme or checked field slices, including the original colon.
#[derive(Debug, PartialEq, Eq)]
pub enum RuntimeLaunchTuiLine<'a> {
    Primary,
    Title,
    Field {
        label: &'a str,
        value: &'a str,
        color: RuntimeLaunchTuiColor,
    },
}

/// Select title/value precedence and borrow the original field text.
pub fn runtime_launch_tui_line_plan(text: &str) -> Result<RuntimeLaunchTuiLine<'_>, KernelError> {
    if text.ends_with(':') {
        return Ok(RuntimeLaunchTuiLine::Title);
    }
    let Some(colon) = text.find(':') else {
        return Ok(RuntimeLaunchTuiLine::Primary);
    };
    let (label, value) = text.split_at(colon + 1);
    let color = report_value_color(&label[..colon], value);
    Ok(RuntimeLaunchTuiLine::Field {
        label,
        value: value.trim_start(),
        color,
    })
}

fn report_value_color(label: &str, value: &str) -> RuntimeLaunchTuiColor {
    let contains = |text: &str, word: &[u8]| {
        text.as_bytes()
            .windows(word.len())
            .any(|window| window.eq_ignore_ascii_case(word))
    };
    if contains(value, b"disabled") || contains(value, b"removed") {
        RuntimeLaunchTuiColor::Red
    } else if contains(value, b"enabled")
        || contains(value, b"ready")
        || contains(value, b"ok")
        || contains(label, b"proxy")
    {
        RuntimeLaunchTuiColor::Green
    } else if contains(label, b"command")
        || contains(label, b"binary")
        || contains(label, b"codex_home")
    {
        RuntimeLaunchTuiColor::Cyan
    } else {
        RuntimeLaunchTuiColor::Reset
    }
}

/// Return the bounded inline viewport using the report's logical lines.
pub fn runtime_launch_tui_height(text: &str) -> Result<u16, KernelError> {
    let rows = text.lines().take(27).count();
    Ok((rows + 5).clamp(8, 32) as u16)
}

#[cfg(test)]
#[path = "report_tui_tests.rs"]
mod tests;
