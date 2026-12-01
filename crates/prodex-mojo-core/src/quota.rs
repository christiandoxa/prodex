pub fn remaining_percent(used_percent: Option<i64>) -> i64 {
    used_percent.map_or(0, |used| 100 - used.clamp(0, 100))
}

pub fn window_status(remaining_percent: i64, has_window: bool) -> i64 {
    if !has_window {
        return 4;
    }
    match remaining_percent {
        0 => 3,
        ..=5 => 2,
        6..=15 => 1,
        _ => 0,
    }
}

pub fn pressure_band(five_hour_status: i64, weekly_status: i64) -> i64 {
    let band = |status| if (0..=3).contains(&status) { status } else { 4 };
    band(five_hour_status).max(band(weekly_status))
}
