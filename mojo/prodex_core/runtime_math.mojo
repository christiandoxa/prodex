comptime INT64_MAX: Int64 = 9223372036854775807
comptime INT64_MIN: Int64 = -9223372036854775808
comptime UINT64_MAX: UInt64 = 18446744073709551615
comptime RUNTIME_QUOTA_RESPONSES_ROUTE: Int64 = 0
comptime RUNTIME_QUOTA_PRESSURE_UNKNOWN: Int64 = 4


def runtime_i64_saturating_sub(left: Int64, right: Int64) -> Int64:
    if right > 0 and left < INT64_MIN + right:
        return INT64_MIN
    if right < 0 and left > INT64_MAX + right:
        return INT64_MAX
    return left - right


def runtime_quota_saturating_add(left: Int64, right: Int64) -> Int64:
    if right > 0 and left > INT64_MAX - right:
        return INT64_MAX
    return left + right


def runtime_quota_saturating_mul(left: Int64, right: Int64) -> Int64:
    if left <= 0 or right <= 0:
        return 0
    if left > INT64_MAX / right:
        return INT64_MAX
    return left * right


def runtime_quota_scale_pressure(pressure: Int64, scale_bps: Int64) -> Int64:
    if pressure == INT64_MAX:
        return INT64_MAX
    var scale = scale_bps
    if scale < 0:
        scale = 0
    if pressure < 0:
        return pressure
    if scale == 0 or pressure == 0:
        return 0
    return runtime_quota_saturating_mul(pressure, scale) / 10_000


def runtime_quota_main_route(route_kind: Int64) -> Bool:
    return route_kind == RUNTIME_QUOTA_RESPONSES_ROUTE or route_kind == 2


def runtime_quota_weekly_weight(route_kind: Int64) -> Int64:
    return 10 if runtime_quota_main_route(route_kind) else 8


def runtime_quota_window_pressure_band(
    remaining: Int64,
    present: Int64,
    thin_threshold: Int64,
    critical_threshold: Int64,
) -> Int64:
    if present == 0:
        return 0
    if remaining == 0:
        return 3
    if remaining <= critical_threshold:
        return 2
    return Int64(remaining <= thin_threshold)


def runtime_quota_pressure_band_for_route(
    five_hour_remaining: Int64,
    five_hour_present: Int64,
    weekly_remaining: Int64,
    weekly_present: Int64,
    route_kind: Int64,
) -> Int64:
    if five_hour_present == 0 and weekly_present == 0:
        return RUNTIME_QUOTA_PRESSURE_UNKNOWN
    var main_route = runtime_quota_main_route(route_kind)
    var thin_weekly: Int64 = 20 if main_route else 10
    var critical_weekly: Int64 = 10 if main_route else 5
    var thin_five_hour: Int64 = 10 if main_route else 5
    var critical_five_hour: Int64 = 5 if main_route else 3
    return max(
        runtime_quota_window_pressure_band(
            weekly_remaining, weekly_present, thin_weekly, critical_weekly,
        ),
        runtime_quota_window_pressure_band(
            five_hour_remaining, five_hour_present, thin_five_hour, critical_five_hour,
        ),
    )


def runtime_quota_total_pressure(
    band: Int64,
    weekly_pressure: Int64,
    five_hour_pressure: Int64,
    weekly_weight: Int64,
) -> Int64:
    var reserve_bias: Int64 = 0
    if band == 1:
        reserve_bias = 250_000
    elif band == 2:
        reserve_bias = 1_000_000
    elif band == 3 or band == RUNTIME_QUOTA_PRESSURE_UNKNOWN:
        reserve_bias = INT64_MAX / 4
    return runtime_quota_saturating_add(
        runtime_quota_saturating_add(
            reserve_bias,
            runtime_quota_saturating_mul(weekly_pressure, weekly_weight),
        ),
        five_hour_pressure,
    )
