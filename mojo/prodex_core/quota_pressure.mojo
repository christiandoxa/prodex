from std.memory import Pointer
from index_order import index_order_sort

from runtime_math import (
    INT64_MAX,
    INT64_MIN,
    RUNTIME_QUOTA_PRESSURE_UNKNOWN,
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
