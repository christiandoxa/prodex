from std.memory import Pointer
from index_order import index_order_sort

from runtime_math import (
    INT64_MAX,
    INT64_MIN,
    RUNTIME_QUOTA_PRESSURE_UNKNOWN,
    runtime_i64_saturating_sub,
    runtime_quota_main_route,
    runtime_quota_pressure_band_for_route,
    runtime_quota_scale_pressure,
    runtime_quota_total_pressure,
    runtime_quota_weekly_weight,
)


comptime RUNTIME_QUOTA_SUMMARY_SORT_KEY_ABI_VERSION: Int64 = 1


def runtime_quota_summary_sort_tag_is_valid(value: Int64) -> Bool:
    return value >= 0 and value <= 4


# Builds the persisted-summary ordering tuple used before a fresh quota probe.
# Rust owns summary acquisition; Mojo owns rank and tie-break semantics.
@export("prodex_runtime_quota_summary_sort_key_v1")
def prodex_runtime_quota_summary_sort_key_v1(
    abi_version: Int64,
    route_band: Int64,
    weekly_status: Int64,
    five_hour_status: Int64,
    weekly_remaining: Int64,
    five_hour_remaining: Int64,
    weekly_reset_at: Int64,
    five_hour_reset_at: Int64,
    output_address: UInt,
) abi("C") -> Int64:
    if abi_version != RUNTIME_QUOTA_SUMMARY_SORT_KEY_ABI_VERSION:
        return -4
    if output_address == 0:
        return -1
    if (
        not runtime_quota_summary_sort_tag_is_valid(route_band)
        or not runtime_quota_summary_sort_tag_is_valid(weekly_status)
        or not runtime_quota_summary_sort_tag_is_valid(five_hour_status)
        or weekly_remaining < 0
        or weekly_remaining > 100
        or five_hour_remaining < 0
        or five_hour_remaining > 100
    ):
        return -1

    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    var reserve_floor = weekly_remaining
    if five_hour_remaining < reserve_floor:
        reserve_floor = five_hour_remaining
    output[unsafe_offset=0] = route_band
    output[unsafe_offset=1] = route_band
    output[unsafe_offset=2] = weekly_status
    output[unsafe_offset=3] = five_hour_status
    output[unsafe_offset=4] = reserve_floor
    output[unsafe_offset=5] = weekly_remaining
    output[unsafe_offset=6] = five_hour_remaining
    output[unsafe_offset=7] = weekly_reset_at
    output[unsafe_offset=8] = five_hour_reset_at
    return 0


def runtime_quota_snapshot_window(
    status: Int64,
    remaining: Int64,
    reset_at: Int64,
    now: Int64,
    output: Pointer[mut=True, Int64, _],
    offset: Int64,
):
    if reset_at != INT64_MAX and reset_at <= now:
        output[unsafe_offset=offset] = 0
        output[unsafe_offset=offset + 1] = 100
    else:
        output[unsafe_offset=offset] = status
        output[unsafe_offset=offset + 1] = remaining
    output[unsafe_offset=offset + 2] = reset_at


@export("prodex_runtime_quota_snapshot_plan_v1")
def prodex_runtime_quota_snapshot_plan_v1(
    five_hour_status: Int64,
    five_hour_remaining: Int64,
    five_hour_reset_at: Int64,
    weekly_status: Int64,
    weekly_remaining: Int64,
    weekly_reset_at: Int64,
    route_kind: Int64,
    checked_at: Int64,
    now: Int64,
    stale_grace_seconds: Int64,
    output: Pointer[mut=True, Int64, _],
) abi("C") -> Int64:
    if (
        five_hour_status < 0
        or five_hour_status > 4
        or weekly_status < 0
        or weekly_status > 4
        or route_kind < 0
        or route_kind > 3
        or stale_grace_seconds < 0
    ):
        return 1

    # Remaining values are raw signed observations. The typed status and reset
    # determine usability; rejecting a 300-percent fixture here used to panic
    # before the caller could report inflight saturation. Do not clamp or
    # reclassify the observation: the feature-off snapshot path preserves it.
    runtime_quota_snapshot_window(
        five_hour_status,
        five_hour_remaining,
        five_hour_reset_at,
        now,
        output,
        0,
    )
    runtime_quota_snapshot_window(
        weekly_status,
        weekly_remaining,
        weekly_reset_at,
        now,
        output,
        3,
    )
    if output[unsafe_offset=0] == 4 and output[unsafe_offset=3] != 4:
        output[unsafe_offset=0] = 0
        output[unsafe_offset=1] = 100
        output[unsafe_offset=2] = INT64_MAX
    elif output[unsafe_offset=3] == 4 and output[unsafe_offset=0] != 4:
        output[unsafe_offset=3] = 0
        output[unsafe_offset=4] = 100
        output[unsafe_offset=5] = INT64_MAX
    output[unsafe_offset=6] = max(
        output[unsafe_offset=0], output[unsafe_offset=3]
    )

    var five_hour_hold_active = (
        five_hour_status == 3
        and five_hour_reset_at != INT64_MAX
        and five_hour_reset_at > now
    )
    var weekly_hold_active = (
        weekly_status == 3
        and weekly_reset_at != INT64_MAX
        and weekly_reset_at > now
    )
    var hold_active = five_hour_hold_active or weekly_hold_active
    var five_hour_hold_expired = (
        five_hour_status == 3
        and five_hour_reset_at != INT64_MAX
        and five_hour_reset_at <= now
    )
    var weekly_hold_expired = (
        weekly_status == 3
        and weekly_reset_at != INT64_MAX
        and weekly_reset_at <= now
    )
    var hold_expired = five_hour_hold_expired or weekly_hold_expired
    output[unsafe_offset=7] = Int64(hold_active)
    output[unsafe_offset=8] = Int64(hold_expired)
    output[unsafe_offset=9] = Int64(
        hold_active
        or (
            not hold_expired
            and runtime_i64_saturating_sub(now, checked_at)
            <= stale_grace_seconds
        )
    )
    return 0


@export("prodex_runtime_quota_gate_plan_v1")
def prodex_runtime_quota_gate_plan_v1(
    five_hour_status: Int64,
    five_hour_reset_at: Int64,
    weekly_status: Int64,
    weekly_reset_at: Int64,
    route_kind: Int64,
    source: Int64,
    has_continuation_context: Int64,
    has_alternative_quota_profile: Int64,
    output: Pointer[mut=True, Int64, _],
) abi("C") -> Int64:
    if (
        five_hour_status < 0
        or five_hour_status > 4
        or weekly_status < 0
        or weekly_status > 4
        or route_kind < 0
        or route_kind > 3
        or source < -1
        or source > 1
        or has_continuation_context < 0
        or has_continuation_context > 1
        or has_alternative_quota_profile < 0
        or has_alternative_quota_profile > 1
    ):
        return 1

    var main_route = runtime_quota_main_route(route_kind)
    var requires_probe = (
        main_route
        and source != 0
        and (
            five_hour_status == 2
            or weekly_status == 2
            or five_hour_status == 4
            or weekly_status == 4
        )
    )
    var requires_live_after_probe = (
        main_route
        and source != 0
        and (five_hour_status == 4 or weekly_status == 4)
    )
    var block_reason = Int64(five_hour_status == 3)
    var blocking_reset_at = INT64_MIN
    if five_hour_status == 3 and five_hour_reset_at != INT64_MAX:
        blocking_reset_at = five_hour_reset_at
    if weekly_status == 3 and weekly_reset_at != INT64_MAX:
        blocking_reset_at = max(blocking_reset_at, weekly_reset_at)

    var initial_decision: Int64 = 0
    var initial_reason: Int64 = 0
    if has_continuation_context == 1 and source == 1 and block_reason != 0:
        initial_decision = 2
        initial_reason = block_reason
    elif requires_probe:
        initial_decision = 1

    var final_reason: Int64 = 0
    if (
        main_route
        and has_alternative_quota_profile == 1
        and weekly_status == 3
    ):
        final_reason = 1
    elif requires_live_after_probe and has_alternative_quota_profile == 1:
        final_reason = 3
    elif block_reason != 0:
        final_reason = block_reason

    output[unsafe_offset=0] = Int64(requires_probe)
    output[unsafe_offset=1] = Int64(requires_live_after_probe)
    output[unsafe_offset=2] = block_reason
    output[unsafe_offset=3] = blocking_reset_at
    output[unsafe_offset=4] = initial_decision
    output[unsafe_offset=5] = initial_reason
    output[unsafe_offset=6] = Int64(final_reason != 0)
    output[unsafe_offset=7] = final_reason
    return 0


@export("prodex_runtime_quota_pressure_band_for_route")
def prodex_runtime_quota_pressure_band_for_route(
    five_hour_remaining_percent: Int64,
    five_hour_has_value: Int64,
    weekly_remaining_percent: Int64,
    weekly_has_value: Int64,
    route_kind: Int64,
) abi("C") -> Int64:
    return runtime_quota_pressure_band_for_route(
        five_hour_remaining_percent,
        five_hour_has_value,
        weekly_remaining_percent,
        weekly_has_value,
        route_kind,
    )


comptime RUNTIME_QUOTA_SCORE_FIELD_COUNT: Int64 = 8
comptime RUNTIME_QUOTA_SCORE_MAX_COUNT: Int64 = 256


def runtime_quota_score_field(
    fields: Pointer[mut=False, Int64, _], index: Int64, field: Int64
) -> Int64:
    return fields[
        unsafe_offset=(index * RUNTIME_QUOTA_SCORE_FIELD_COUNT) + field
    ]


def runtime_quota_write_score(
    pressure_band: Pointer[mut=True, Int64, _],
    total_pressure: Pointer[mut=True, Int64, _],
    weekly_pressure: Pointer[mut=True, Int64, _],
    five_hour_pressure: Pointer[mut=True, Int64, _],
    reserve_floor: Pointer[mut=True, Int64, _],
    weekly_remaining: Pointer[mut=True, Int64, _],
    five_hour_remaining: Pointer[mut=True, Int64, _],
    weekly_reset_at: Pointer[mut=True, Int64, _],
    five_hour_reset_at: Pointer[mut=True, Int64, _],
    index: Int64,
    band: Int64,
    weekly_pressure_value: Int64,
    five_hour_pressure_value: Int64,
    weekly_remaining_value: Int64,
    five_hour_remaining_value: Int64,
    weekly_reset_at_value: Int64,
    five_hour_reset_at_value: Int64,
    route_kind: Int64,
) -> None:
    pressure_band[unsafe_offset=index] = band
    total_pressure[unsafe_offset=index] = runtime_quota_total_pressure(
        band, weekly_pressure_value, five_hour_pressure_value,
        runtime_quota_weekly_weight(route_kind),
    )
    weekly_pressure[unsafe_offset=index] = weekly_pressure_value
    five_hour_pressure[unsafe_offset=index] = five_hour_pressure_value
    reserve_floor[unsafe_offset=index] = min(weekly_remaining_value, five_hour_remaining_value)
    weekly_remaining[unsafe_offset=index] = weekly_remaining_value
    five_hour_remaining[unsafe_offset=index] = five_hour_remaining_value
    weekly_reset_at[unsafe_offset=index] = weekly_reset_at_value
    five_hour_reset_at[unsafe_offset=index] = five_hour_reset_at_value


@export("prodex_runtime_quota_score_batch")
def prodex_runtime_quota_score_batch(
    fields_address: UInt,
    pressure_band_address: UInt,
    total_pressure_address: UInt,
    weekly_pressure_address: UInt,
    five_hour_pressure_address: UInt,
    reserve_floor_address: UInt,
    weekly_remaining_address: UInt,
    five_hour_remaining_address: UInt,
    weekly_reset_at_address: UInt,
    five_hour_reset_at_address: UInt,
    count: Int64,
    route_kind: Int64,
) abi("C") -> Int64:
    if count < 0 or count > RUNTIME_QUOTA_SCORE_MAX_COUNT:
        return 1
    if route_kind < 0 or route_kind > 3:
        return 1
    if count == 0:
        return 0
    if fields_address == 0 or pressure_band_address == 0 or total_pressure_address == 0 or weekly_pressure_address == 0 or five_hour_pressure_address == 0 or reserve_floor_address == 0 or weekly_remaining_address == 0 or five_hour_remaining_address == 0 or weekly_reset_at_address == 0 or five_hour_reset_at_address == 0:
        return 1

    var fields = Pointer[mut=False, Int64, ImmUntrackedOrigin](unsafe_from_address=Int(fields_address))
    var pressure_band = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(pressure_band_address))
    var total_pressure = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(total_pressure_address))
    var weekly_pressure = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(weekly_pressure_address))
    var five_hour_pressure = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(five_hour_pressure_address))
    var reserve_floor = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(reserve_floor_address))
    var weekly_remaining = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(weekly_remaining_address))
    var five_hour_remaining = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(five_hour_remaining_address))
    var weekly_reset_at = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(weekly_reset_at_address))
    var five_hour_reset_at = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(five_hour_reset_at_address))

    for index in range(count):
        var weekly_pressure_value = runtime_quota_score_field(fields, index, 0)
        var five_hour_pressure_value = runtime_quota_score_field(fields, index, 1)
        var weekly_remaining_value = runtime_quota_score_field(fields, index, 2)
        var five_hour_remaining_value = runtime_quota_score_field(fields, index, 3)
        var weekly_has_value = runtime_quota_score_field(fields, index, 4)
        var five_hour_has_value = runtime_quota_score_field(fields, index, 5)
        if (
            weekly_pressure_value < 0
            or five_hour_pressure_value < 0
            or weekly_remaining_value < 0
            or weekly_remaining_value > 100
            or five_hour_remaining_value < 0
            or five_hour_remaining_value > 100
            or weekly_has_value < 0
            or weekly_has_value > 1
            or five_hour_has_value < 0
            or five_hour_has_value > 1
        ):
            return 2

        var band = runtime_quota_pressure_band_for_route(
            five_hour_remaining_value,
            five_hour_has_value,
            weekly_remaining_value,
            weekly_has_value,
            route_kind,
        )
        runtime_quota_write_score(
            pressure_band,
            total_pressure,
            weekly_pressure,
            five_hour_pressure,
            reserve_floor,
            weekly_remaining,
            five_hour_remaining,
            weekly_reset_at,
            five_hour_reset_at,
            index,
            band,
            weekly_pressure_value,
            five_hour_pressure_value,
            weekly_remaining_value,
            five_hour_remaining_value,
            runtime_quota_score_field(fields, index, 6),
            runtime_quota_score_field(fields, index, 7),
            route_kind,
        )
    return 0


comptime RUNTIME_QUOTA_ROUTE_SCORE_FIELD_COUNT: Int64 = 9


def runtime_quota_route_score_field(
    fields: Pointer[mut=False, Int64, _], index: Int64, field: Int64
) -> Int64:
    return fields[
        unsafe_offset=(index * RUNTIME_QUOTA_ROUTE_SCORE_FIELD_COUNT) + field
    ]


def runtime_quota_route_score_band(
    five_hour_remaining_percent: Int64,
    five_hour_has_value: Int64,
    weekly_remaining_percent: Int64,
    weekly_has_value: Int64,
    route_kind: Int64,
) -> Int64:
    if five_hour_has_value == 0 or weekly_has_value == 0:
        return RUNTIME_QUOTA_PRESSURE_UNKNOWN
    return runtime_quota_pressure_band_for_route(
        five_hour_remaining_percent,
        five_hour_has_value,
        weekly_remaining_percent,
        weekly_has_value,
        route_kind,
    )


@export("prodex_runtime_quota_route_score_resolution_batch")
def prodex_runtime_quota_route_score_resolution_batch(
    fields_address: UInt,
    pressure_band_address: UInt,
    total_pressure_address: UInt,
    weekly_pressure_address: UInt,
    five_hour_pressure_address: UInt,
    reserve_floor_address: UInt,
    weekly_remaining_address: UInt,
    five_hour_remaining_address: UInt,
    weekly_reset_at_address: UInt,
    five_hour_reset_at_address: UInt,
    count: Int64,
    route_kind: Int64,
) abi("C") -> Int64:
    if count < 0 or count > RUNTIME_QUOTA_SCORE_MAX_COUNT:
        return 1
    if route_kind < 0 or route_kind > 3:
        return 1
    if count == 0:
        return 0
    if (
        fields_address == 0
        or pressure_band_address == 0
        or total_pressure_address == 0
        or weekly_pressure_address == 0
        or five_hour_pressure_address == 0
        or reserve_floor_address == 0
        or weekly_remaining_address == 0
        or five_hour_remaining_address == 0
        or weekly_reset_at_address == 0
        or five_hour_reset_at_address == 0
    ):
        return 1

    var fields = Pointer[mut=False, Int64, ImmUntrackedOrigin](
        unsafe_from_address=Int(fields_address)
    )
    var pressure_band = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(pressure_band_address)
    )
    var total_pressure = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(total_pressure_address)
    )
    var weekly_pressure = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(weekly_pressure_address)
    )
    var five_hour_pressure = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(five_hour_pressure_address)
    )
    var reserve_floor = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(reserve_floor_address)
    )
    var weekly_remaining = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(weekly_remaining_address)
    )
    var five_hour_remaining = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(five_hour_remaining_address)
    )
    var weekly_reset_at = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(weekly_reset_at_address)
    )
    var five_hour_reset_at = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(five_hour_reset_at_address)
    )

    for index in range(count):
        var weekly_pressure_value = runtime_quota_route_score_field(
            fields, index, 0
        )
        var five_hour_pressure_value = runtime_quota_route_score_field(
            fields, index, 1
        )
        var scale_bps = runtime_quota_route_score_field(fields, index, 2)
        var weekly_remaining_value = runtime_quota_route_score_field(
            fields, index, 3
        )
        var five_hour_remaining_value = runtime_quota_route_score_field(
            fields, index, 4
        )
        var weekly_has_value = runtime_quota_route_score_field(fields, index, 5)
        var five_hour_has_value = runtime_quota_route_score_field(
            fields, index, 6
        )
        if (
            weekly_pressure_value < 0
            or five_hour_pressure_value < 0
            or scale_bps < 0
            or weekly_remaining_value < 0
            or weekly_remaining_value > 100
            or five_hour_remaining_value < 0
            or five_hour_remaining_value > 100
            or weekly_has_value < 0
            or weekly_has_value > 1
            or five_hour_has_value < 0
            or five_hour_has_value > 1
        ):
            return 2

        var band = runtime_quota_route_score_band(
            five_hour_remaining_value,
            five_hour_has_value,
            weekly_remaining_value,
            weekly_has_value,
            route_kind,
        )
        runtime_quota_write_score(
            pressure_band,
            total_pressure,
            weekly_pressure,
            five_hour_pressure,
            reserve_floor,
            weekly_remaining,
            five_hour_remaining,
            weekly_reset_at,
            five_hour_reset_at,
            index,
            band,
            runtime_quota_scale_pressure(weekly_pressure_value, scale_bps),
            runtime_quota_scale_pressure(five_hour_pressure_value, scale_bps),
            weekly_remaining_value,
            five_hour_remaining_value,
            runtime_quota_route_score_field(fields, index, 7),
            runtime_quota_route_score_field(fields, index, 8),
            route_kind,
        )
    return 0


# Compare the existing nine-column quota tuple, then unsigned original order.
def runtime_quota_probe_compare(data: UInt, width: Int64, left: Int64, right: Int64) -> Int64:
    var fields = Pointer[mut=False, Int64, ImmUntrackedOrigin](unsafe_from_address=Int(data))
    for column in range(Int64(9)):
        var a = fields[unsafe_offset=left * width + column]
        var b = fields[unsafe_offset=right * width + column]
        if a == b:
            continue
        if column >= 4 and column <= 6:
            return Int64(-1 if a > b else 1)
        return Int64(-1 if a < b else 1)
    var unsigned = Pointer[mut=False, UInt64, ImmUntrackedOrigin](unsafe_from_address=Int(data))
    var a = unsigned[unsafe_offset=left * width + 9]
    var b = unsigned[unsafe_offset=right * width + 9]
    if a != b:
        return Int64(-1 if a < b else 1)
    return Int64(-1 if left < right else 1 if left > right else 0)


@export("prodex_runtime_quota_probe_order_v1")
def prodex_runtime_quota_probe_order_v1(
    version: Int64, rows_address: UInt, count: Int64, scratch_address: UInt,
    scratch_words: Int64, output_address: UInt, output_words: Int64,
) abi("C") -> Int64:
    if version != 1:
        return -4
    if count < 0 or count > INT64_MAX // 80 or scratch_words < 0 or output_words < 0:
        return -1
    if count <= 1:
        return 0
    # The host first probes without evaluating its lazy quota facts.
    if rows_address == 0:
        return 5
    if rows_address % 8 != 0 or scratch_address == 0 or scratch_address % 8 != 0 or output_address == 0 or output_address % 8 != 0:
        return -1
    if scratch_words < count * 10 or output_words < count:
        return -3
    var rows = Pointer[mut=False, Int64, ImmUntrackedOrigin](unsafe_from_address=Int(rows_address))
    for index in range(count):
        var offset = index * 9
        var present = rows[unsafe_offset=offset + 1]
        if present < 0 or present > 1:
            return -1
        if present == 1:
            for column in range(Int64(2), Int64(5)):
                if not runtime_quota_summary_sort_tag_is_valid(rows[unsafe_offset=offset + column]):
                    return -1
            for column in range(Int64(5), Int64(7)):
                var remaining = rows[unsafe_offset=offset + column]
                if remaining < 0 or remaining > 100:
                    return -1
    var unsigned_rows = Pointer[mut=False, UInt64, ImmUntrackedOrigin](unsafe_from_address=Int(rows_address))
    var ranks = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(scratch_address))
    var unsigned_ranks = Pointer[mut=True, UInt64, MutUntrackedOrigin](unsafe_from_address=Int(scratch_address))
    var indices = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(output_address))
    for index in range(count):
        var offset = index * 9
        var band: Int64 = 4
        var weekly: Int64 = 4
        var five_hour: Int64 = 4
        var weekly_remaining: Int64 = 0
        var five_hour_remaining: Int64 = 0
        var weekly_reset: Int64 = INT64_MAX
        var five_hour_reset: Int64 = INT64_MAX
        if rows[unsafe_offset=offset + 1] == 1:
            band = rows[unsafe_offset=offset + 2]
            weekly = rows[unsafe_offset=offset + 3]
            five_hour = rows[unsafe_offset=offset + 4]
            weekly_remaining = rows[unsafe_offset=offset + 5]
            five_hour_remaining = rows[unsafe_offset=offset + 6]
            weekly_reset = rows[unsafe_offset=offset + 7]
            five_hour_reset = rows[unsafe_offset=offset + 8]
        var status = prodex_runtime_quota_summary_sort_key_v1(1, band, weekly, five_hour,
            weekly_remaining, five_hour_remaining, weekly_reset, five_hour_reset,
            UInt(Int(ranks.unsafe_offset(index * 10))))
        if status != 0:
            return status
        unsigned_ranks[unsafe_offset=index * 10 + 9] = unsigned_rows[unsafe_offset=offset]
        indices[unsafe_offset=index] = index
    index_order_sort[runtime_quota_probe_compare](scratch_address, 10, indices, count)
    return 0
