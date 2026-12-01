from std.memory import Pointer

from runtime_math import (
    runtime_i64_saturating_sub,
    runtime_quota_pressure_band_for_route,
    runtime_quota_saturating_mul,
    runtime_quota_scale_pressure,
    runtime_quota_total_pressure,
    runtime_quota_weekly_weight,
)

comptime INT64_MAX: Int64 = 9223372036854775807

@export("prodex_quota_remaining_percent")
def prodex_quota_remaining_percent(
    used_percent: Int64,
    has_value: Int64,
) abi("C") -> Int64:
    if has_value == 0:
        return 0
    if used_percent < 0:
        return 100
    if used_percent > 100:
        return 0
    return 100 - used_percent


@export("prodex_quota_window_status")
def prodex_quota_window_status(
    remaining_percent: Int64,
    has_window: Int64,
) abi("C") -> Int64:
    if has_window == 0:
        return 4
    if remaining_percent == 0:
        return 3
    if remaining_percent <= 5:
        return 2
    if remaining_percent <= 15:
        return 1
    return 0


def prodex_quota_pressure_band_for_status(status: Int64) -> Int64:
    if status == 0:
        return 0
    if status == 1:
        return 1
    if status == 2:
        return 2
    if status == 3:
        return 3
    return 4


@export("prodex_quota_pressure_band")
def prodex_quota_pressure_band(
    five_hour_status: Int64,
    weekly_status: Int64,
) abi("C") -> Int64:
    var five_hour_band = prodex_quota_pressure_band_for_status(five_hour_status)
    var weekly_band = prodex_quota_pressure_band_for_status(weekly_status)
    if five_hour_band > weekly_band:
        return five_hour_band
    return weekly_band


comptime QUOTA_CAPACITY_FIELD_COUNT: Int64 = 22
comptime QUOTA_CAPACITY_BATCH_MAX_COUNT: Int64 = 256

def quota_capacity_field(
    fields: Pointer[mut=False, Int64, _], index: Int64, field: Int64
) -> Int64:
    return fields[unsafe_offset=(index * QUOTA_CAPACITY_FIELD_COUNT) + field]


def quota_capacity_pressure(
    seconds_until_reset: Int64,
    remaining_percent: Int64,
    has_value: Int64,
) -> Int64:
    if has_value == 0:
        return INT64_MAX
    return runtime_quota_saturating_mul(seconds_until_reset, 1_000) / max(remaining_percent, 1)


def quota_capacity_reset_seconds(reset_at: Int64, now: Int64) -> Int64:
    if reset_at == INT64_MAX:
        return INT64_MAX
    if reset_at > now:
        return runtime_i64_saturating_sub(reset_at, now)
    return 0


def quota_capacity_admission_allowed(
    pair_allowed: Int64,
    outer_allowed: Int64,
    pair_limit_reached: Int64,
    outer_limit_reached: Int64,
    rate_limit_reached_type: Int64,
    camel_rate_limit_reached_type: Int64,
    spend_control_reached: Int64,
    camel_spend_control_reached: Int64,
    ordinary_usage_allowed: Int64,
) -> Int64:
    if pair_allowed == 2 or outer_allowed == 2 or pair_limit_reached == 2 or outer_limit_reached == 2:
        return 0
    if (rate_limit_reached_type != 0 and rate_limit_reached_type != 1) or (
        camel_rate_limit_reached_type != 0 and camel_rate_limit_reached_type != 1
    ):
        return 0
    if spend_control_reached == 2 or camel_spend_control_reached == 2:
        return 0
    if ordinary_usage_allowed != 0 and ordinary_usage_allowed != 2:
        return 0
    return 1


@export("prodex_quota_window_pressure")
def prodex_quota_window_pressure(
    remaining_percent: Int64,
    reset_at: Int64,
    now: Int64,
) abi("C") -> Int64:
    if remaining_percent < 0 or remaining_percent > 100:
        return 1

    return quota_capacity_pressure(
        quota_capacity_reset_seconds(reset_at, now),
        remaining_percent,
        1,
    )


@export("prodex_quota_capacity_batch_v2")
def prodex_quota_capacity_batch_v2(
    fields_address: UInt,
    lane_address: UInt,
    five_hour_remaining_address: UInt,
    weekly_remaining_address: UInt,
    five_hour_status_address: UInt,
    weekly_status_address: UInt,
    pressure_band_address: UInt,
    admission_allowed_address: UInt,
    pair_ready_address: UInt,
    any_window_exhausted_address: UInt,
    usable_address: UInt,
    routing_eligible_address: UInt,
    reserve_floor_address: UInt,
    five_hour_pressure_address: UInt,
    weekly_pressure_address: UInt,
    total_pressure_address: UInt,
    route_kind: Int64,
    count: Int64,
) abi("C") -> Int64:
    if count < 0 or count > QUOTA_CAPACITY_BATCH_MAX_COUNT:
        return 1
    if route_kind < 0 or route_kind > 3:
        return 1
    if count == 0:
        return 0
    if fields_address == 0 or lane_address == 0 or five_hour_remaining_address == 0 or weekly_remaining_address == 0 or five_hour_status_address == 0 or weekly_status_address == 0 or pressure_band_address == 0 or admission_allowed_address == 0 or pair_ready_address == 0 or any_window_exhausted_address == 0 or usable_address == 0 or routing_eligible_address == 0 or reserve_floor_address == 0 or five_hour_pressure_address == 0 or weekly_pressure_address == 0 or total_pressure_address == 0:
        return 1

    var fields = Pointer[mut=False, Int64, ImmUntrackedOrigin](unsafe_from_address=Int(fields_address))
    var lane = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(lane_address))
    var five_hour_remaining = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(five_hour_remaining_address))
    var weekly_remaining = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(weekly_remaining_address))
    var five_hour_status = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(five_hour_status_address))
    var weekly_status = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(weekly_status_address))
    var pressure_band = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(pressure_band_address))
    var admission_allowed = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(admission_allowed_address))
    var pair_ready = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(pair_ready_address))
    var any_window_exhausted = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(any_window_exhausted_address))
    var usable = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(usable_address))
    var routing_eligible = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(routing_eligible_address))
    var reserve_floor = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(reserve_floor_address))
    var five_hour_pressure = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(five_hour_pressure_address))
    var weekly_pressure = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(weekly_pressure_address))
    var total_pressure = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(total_pressure_address))

    for index in range(count):
        var row_lane = quota_capacity_field(fields, index, 0)
        var pair_allowed = quota_capacity_field(fields, index, 1)
        var outer_allowed = quota_capacity_field(fields, index, 2)
        var pair_limit_reached = quota_capacity_field(fields, index, 3)
        var outer_limit_reached = quota_capacity_field(fields, index, 4)
        var rate_limit_reached_type = quota_capacity_field(fields, index, 5)
        var camel_rate_limit_reached_type = quota_capacity_field(fields, index, 6)
        var spend_control_reached = quota_capacity_field(fields, index, 7)
        var camel_spend_control_reached = quota_capacity_field(fields, index, 8)
        var ordinary_usage_allowed = quota_capacity_field(fields, index, 9)
        var five_hour_used = quota_capacity_field(fields, index, 10)
        var five_hour_has_value = quota_capacity_field(fields, index, 11)
        var five_hour_reset_at = quota_capacity_field(fields, index, 12)
        var weekly_used = quota_capacity_field(fields, index, 13)
        var weekly_has_value = quota_capacity_field(fields, index, 14)
        var weekly_reset_at = quota_capacity_field(fields, index, 15)
        var primary_used = quota_capacity_field(fields, index, 16)
        var primary_has_value = quota_capacity_field(fields, index, 17)
        var secondary_used = quota_capacity_field(fields, index, 18)
        var secondary_has_value = quota_capacity_field(fields, index, 19)
        var scale_bps = quota_capacity_field(fields, index, 20)
        var now = quota_capacity_field(fields, index, 21)
        if row_lane < 0 or row_lane > 2 or pair_allowed < 0 or pair_allowed > 2 or outer_allowed < 0 or outer_allowed > 2:
            return 2
        if pair_limit_reached < 0 or pair_limit_reached > 2 or outer_limit_reached < 0 or outer_limit_reached > 2:
            return 2
        if rate_limit_reached_type < 0 or rate_limit_reached_type > 4 or camel_rate_limit_reached_type < 0 or camel_rate_limit_reached_type > 4:
            return 2
        if spend_control_reached < 0 or spend_control_reached > 4 or camel_spend_control_reached < 0 or camel_spend_control_reached > 4 or ordinary_usage_allowed < 0 or ordinary_usage_allowed > 4:
            return 2
        if five_hour_has_value < 0 or five_hour_has_value > 1 or weekly_has_value < 0 or weekly_has_value > 1 or primary_has_value < 0 or primary_has_value > 1 or secondary_has_value < 0 or secondary_has_value > 1:
            return 2
        if scale_bps < 0:
            return 2

        var five_hour_remaining_value = prodex_quota_remaining_percent(
            five_hour_used, five_hour_has_value
        )
        var weekly_remaining_value = prodex_quota_remaining_percent(
            weekly_used, weekly_has_value
        )
        var five_hour_status_value = prodex_quota_window_status(
            five_hour_remaining_value, five_hour_has_value
        )
        var weekly_status_value = prodex_quota_window_status(
            weekly_remaining_value, weekly_has_value
        )
        var five_hour_pressure_value = quota_capacity_pressure(
            quota_capacity_reset_seconds(five_hour_reset_at, now),
            five_hour_remaining_value,
            five_hour_has_value,
        )
        var weekly_pressure_value = quota_capacity_pressure(
            quota_capacity_reset_seconds(weekly_reset_at, now),
            weekly_remaining_value,
            weekly_has_value,
        )
        var band = runtime_quota_pressure_band_for_route(
            five_hour_remaining_value,
            five_hour_has_value,
            weekly_remaining_value,
            weekly_has_value,
            route_kind,
        )
        var admission_value = quota_capacity_admission_allowed(
            pair_allowed,
            outer_allowed,
            pair_limit_reached,
            outer_limit_reached,
            rate_limit_reached_type,
            camel_rate_limit_reached_type,
            spend_control_reached,
            camel_spend_control_reached,
            ordinary_usage_allowed,
        )
        var pair_ready_value: Int64 = 0
        if five_hour_has_value == 1 or weekly_has_value == 1:
            pair_ready_value = 1
            if (five_hour_has_value == 1 and five_hour_remaining_value == 0) or (
                weekly_has_value == 1 and weekly_remaining_value == 0
            ):
                pair_ready_value = 0
        var any_window_exhausted_value: Int64 = 0
        if (primary_has_value == 1 and primary_used >= 100) or (
            secondary_has_value == 1 and secondary_used >= 100
        ):
            any_window_exhausted_value = 1
        var usable_value = admission_value * pair_ready_value
        var routing_value: Int64 = 0
        if usable_value == 1 and (row_lane == 0 or row_lane == 1):
            routing_value = 1

        var raw_total = runtime_quota_total_pressure(
            band, weekly_pressure_value, five_hour_pressure_value,
            runtime_quota_weekly_weight(route_kind),
        )

        lane[unsafe_offset=index] = row_lane
        five_hour_remaining[unsafe_offset=index] = five_hour_remaining_value
        weekly_remaining[unsafe_offset=index] = weekly_remaining_value
        five_hour_status[unsafe_offset=index] = five_hour_status_value
        weekly_status[unsafe_offset=index] = weekly_status_value
        pressure_band[unsafe_offset=index] = band
        admission_allowed[unsafe_offset=index] = admission_value
        pair_ready[unsafe_offset=index] = pair_ready_value
        any_window_exhausted[unsafe_offset=index] = any_window_exhausted_value
        usable[unsafe_offset=index] = usable_value
        routing_eligible[unsafe_offset=index] = routing_value
        reserve_floor[unsafe_offset=index] = min(weekly_remaining_value, five_hour_remaining_value)
        five_hour_pressure[unsafe_offset=index] = runtime_quota_scale_pressure(
            five_hour_pressure_value, scale_bps
        )
        weekly_pressure[unsafe_offset=index] = runtime_quota_scale_pressure(
            weekly_pressure_value, scale_bps
        )
        total_pressure[unsafe_offset=index] = runtime_quota_scale_pressure(
            raw_total, scale_bps
        )
    return 0
# OpenAI model-capacity policy. Rust owns JSON acquisition and pointer reconstruction;
# Mojo owns normalized model identity and the deterministic capacity decision.

comptime QUOTA_MODEL_KIND_NONE: Int64 = 0
comptime QUOTA_MODEL_KIND_LUNA: Int64 = 1
comptime QUOTA_MODEL_KIND_RETIRED_SPARK: Int64 = 2
comptime QUOTA_MODEL_KIND_OTHER: Int64 = 3

comptime QUOTA_MODEL_PAIR_NONE: Int64 = 0
comptime QUOTA_MODEL_PAIR_REGULAR: Int64 = 1
comptime QUOTA_MODEL_PAIR_RESERVE: Int64 = 2
comptime QUOTA_MODEL_PAIR_DEFAULT: Int64 = 3

comptime QUOTA_MODEL_CAPACITY_FIELD_COUNT: Int64 = 10
comptime QUOTA_MODEL_CAPACITY_OBSERVATION_FIELD_COUNT: Int64 = 17
comptime QUOTA_MODEL_CAPACITY_OBSERVATION_ABI_VERSION: Int64 = 1
comptime QUOTA_MODEL_CAPACITY_OBSERVATION_ABI: Int64 = 4


def quota_ascii_lower(value: UInt8) -> UInt8:
    if value >= 65 and value <= 90:
        return value + 32
    return value


def quota_ascii_alphanumeric(value: UInt8) -> Bool:
    var lowered = quota_ascii_lower(value)
    return (lowered >= 97 and lowered <= 122) or (lowered >= 48 and lowered <= 57)


def quota_text_ptr(address: UInt) -> Pointer[mut=False, UInt8, ImmUntrackedOrigin]:
    return Pointer[mut=False, UInt8, ImmUntrackedOrigin](
        unsafe_from_address=Int(address)
    )


def quota_normalized_equals(
    address: UInt,
    length: Int64,
    expected: StringSlice,
) -> Bool:
    if length <= 0 or address == 0:
        return False
    var source = quota_text_ptr(address)
    var target = expected.unsafe_ptr()
    var target_length = Int64(expected.byte_length())
    var target_index: Int64 = 0
    for index in range(length):
        var value = source[unsafe_offset=index]
        if not quota_ascii_alphanumeric(value):
            continue
        if target_index >= target_length:
            return False
        if quota_ascii_lower(value) != quota_ascii_lower(target[unsafe_offset=target_index]):
            return False
        target_index += 1
    return target_index == target_length


def quota_normalized_contains(
    address: UInt,
    length: Int64,
    expected: StringSlice,
) -> Bool:
    if length <= 0 or address == 0:
        return False
    var source = quota_text_ptr(address)
    var target = expected.unsafe_ptr()
    var target_length = Int64(expected.byte_length())
    if target_length <= 0:
        return True

    # The identifiers here are tiny. A bounded restart scan keeps the ABI allocation-free
    # while matching Rust's "normalize then contains" semantics exactly for ASCII tokens.
    for raw_start in range(length):
        var first = source[unsafe_offset=raw_start]
        if not quota_ascii_alphanumeric(first):
            continue
        var target_index: Int64 = 0
        var raw_index = raw_start
        while raw_index < length and target_index < target_length:
            var value = source[unsafe_offset=raw_index]
            raw_index += 1
            if not quota_ascii_alphanumeric(value):
                continue
            if quota_ascii_lower(value) != quota_ascii_lower(target[unsafe_offset=target_index]):
                break
            target_index += 1
        if target_index == target_length:
            return True
    return False


@export("prodex_quota_openai_model_kind")
def prodex_quota_openai_model_kind(
    address: UInt,
    length: Int64,
    present: Int64,
) abi("C") -> Int64:
    if present == 0:
        return QUOTA_MODEL_KIND_NONE
    if present != 1 or length < 0 or (length > 0 and address == 0):
        return -1
    if quota_normalized_equals(address, length, StringSlice("luna")) or quota_normalized_equals(
        address, length, StringSlice("gpt56luna")
    ):
        return QUOTA_MODEL_KIND_LUNA
    if (
        quota_normalized_equals(address, length, StringSlice("spark"))
        or quota_normalized_equals(address, length, StringSlice("gpt53codexspark"))
        or quota_normalized_equals(address, length, StringSlice("gpt53spark"))
    ):
        return QUOTA_MODEL_KIND_RETIRED_SPARK
    return QUOTA_MODEL_KIND_OTHER


def quota_luna_reserve_identifier_matches(address: UInt, length: Int64) -> Bool:
    return quota_normalized_equals(address, length, StringSlice("gptreserve")) or (
        quota_normalized_contains(address, length, StringSlice("luna"))
        and quota_normalized_contains(address, length, StringSlice("reserve"))
    )

@export("prodex_quota_luna_reserve_identifier")
def prodex_quota_luna_reserve_identifier(
    model_slug_address: UInt,
    model_slug_length: Int64,
    limit_id_address: UInt,
    limit_id_length: Int64,
    limit_name_address: UInt,
    limit_name_length: Int64,
    metered_feature_address: UInt,
    metered_feature_length: Int64,
) abi("C") -> Int64:
    if (
        model_slug_length < 0
        or limit_id_length < 0
        or limit_name_length < 0
        or metered_feature_length < 0
    ):
        return -1
    if not quota_normalized_equals(
        model_slug_address, model_slug_length, StringSlice("gpt56luna")
    ):
        return 0

    if (
        quota_luna_reserve_identifier_matches(limit_id_address, limit_id_length)
        or quota_luna_reserve_identifier_matches(limit_name_address, limit_name_length)
        or quota_luna_reserve_identifier_matches(
            metered_feature_address, metered_feature_length
        )
    ):
        return 1
    return 0


def quota_model_capacity_field(
    fields: Pointer[mut=False, Int64, _], field: Int64
) -> Int64:
    return fields[unsafe_offset=field]


def quota_openai_model_capacity_decision(
    model_kind: Int64,
    regular_present: Int64,
    regular_ready: Int64,
    generic_ready: Int64,
    reserve_ready: Int64,
    regular_blocked: Int64,
    any_unknown_window: Int64,
    any_exhausted_window: Int64,
    include_code_review: Int64,
    code_review_ready: Int64,
) -> Tuple[Int64, Int64, Int64, Int64]:
    var unknown_luna: Int64 = 0
    if (
        regular_present == 1
        and regular_blocked == 0
        and regular_ready == 0
        and any_unknown_window == 1
        and any_exhausted_window == 0
    ):
        unknown_luna = 1

    var selected_pair = QUOTA_MODEL_PAIR_NONE
    var ready: Int64
    if model_kind == QUOTA_MODEL_KIND_NONE:
        selected_pair = QUOTA_MODEL_PAIR_DEFAULT
        ready = generic_ready
    elif model_kind == QUOTA_MODEL_KIND_RETIRED_SPARK:
        selected_pair = QUOTA_MODEL_PAIR_NONE
        ready = 0
    elif model_kind == QUOTA_MODEL_KIND_LUNA:
        ready = 1 if regular_ready == 1 or reserve_ready == 1 else 0
        if regular_ready == 1:
            selected_pair = QUOTA_MODEL_PAIR_REGULAR
        elif reserve_ready == 1:
            selected_pair = QUOTA_MODEL_PAIR_RESERVE
        elif regular_present == 1:
            selected_pair = QUOTA_MODEL_PAIR_REGULAR
    else:
        ready = regular_ready
        if regular_present == 1:
            selected_pair = QUOTA_MODEL_PAIR_REGULAR

    var supports = ready
    if model_kind == QUOTA_MODEL_KIND_LUNA and unknown_luna == 1:
        supports = 1
    if include_code_review == 1 and code_review_ready == 0:
        supports = 0
    return selected_pair, ready, supports, unknown_luna


@export("prodex_quota_openai_model_capacity_plan")
def prodex_quota_openai_model_capacity_plan(
    fields_address: UInt,
    output_address: UInt,
) abi("C") -> Int64:
    if fields_address == 0 or output_address == 0:
        return 1
    var fields = Pointer[mut=False, Int64, ImmUntrackedOrigin](
        unsafe_from_address=Int(fields_address)
    )
    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )

    var model_kind = quota_model_capacity_field(fields, 0)
    if model_kind < QUOTA_MODEL_KIND_NONE or model_kind > QUOTA_MODEL_KIND_OTHER:
        return 2
    var field: Int64 = 1
    while field < QUOTA_MODEL_CAPACITY_FIELD_COUNT:
        var value = quota_model_capacity_field(fields, field)
        if value != 0 and value != 1:
            return 2
        field += 1

    var regular_present = quota_model_capacity_field(fields, 1)
    var regular_ready = quota_model_capacity_field(fields, 2)
    var generic_ready = quota_model_capacity_field(fields, 3)
    var reserve_ready = quota_model_capacity_field(fields, 4)
    var regular_blocked = quota_model_capacity_field(fields, 5)
    var any_unknown_window = quota_model_capacity_field(fields, 6)
    var any_exhausted_window = quota_model_capacity_field(fields, 7)
    var include_code_review = quota_model_capacity_field(fields, 8)
    var code_review_ready = quota_model_capacity_field(fields, 9)

    var plan = quota_openai_model_capacity_decision(
        model_kind,
        regular_present,
        regular_ready,
        generic_ready,
        reserve_ready,
        regular_blocked,
        any_unknown_window,
        any_exhausted_window,
        include_code_review,
        code_review_ready,
    )
    output[unsafe_offset=0] = plan[0]
    output[unsafe_offset=1] = plan[1]
    output[unsafe_offset=2] = plan[2]
    output[unsafe_offset=3] = plan[3]
    return 0


@export("prodex_quota_openai_model_capacity_plan_v2")
def prodex_quota_openai_model_capacity_plan_v2(
    abi_version: Int64,
    fields_address: UInt,
    output_address: UInt,
) abi("C") -> Int64:
    if abi_version != QUOTA_MODEL_CAPACITY_OBSERVATION_ABI_VERSION:
        return QUOTA_MODEL_CAPACITY_OBSERVATION_ABI
    if fields_address == 0 or output_address == 0:
        return 1
    var fields = Pointer[mut=False, Int64, ImmUntrackedOrigin](
        unsafe_from_address=Int(fields_address)
    )
    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )

    var model_kind = fields[unsafe_offset=0]
    if model_kind < QUOTA_MODEL_KIND_NONE or model_kind > QUOTA_MODEL_KIND_OTHER:
        return 2
    var field: Int64 = 1
    while field < QUOTA_MODEL_CAPACITY_OBSERVATION_FIELD_COUNT:
        if field != 8 and field != 11 and field != 13 and field != 15:
            var value = fields[unsafe_offset=field]
            if value != 0 and value != 1:
                return 2
        field += 1

    var regular_present = fields[unsafe_offset=1]
    var regular_ready = fields[unsafe_offset=2]
    var generic_ready = fields[unsafe_offset=3]
    var reserve_ready = fields[unsafe_offset=4]
    var regular_blocked = fields[unsafe_offset=5]
    var regular_primary_window_present = fields[unsafe_offset=6]
    var regular_primary_used_present = fields[unsafe_offset=7]
    var regular_primary_used = fields[unsafe_offset=8]
    var regular_secondary_window_present = fields[unsafe_offset=9]
    var regular_secondary_used_present = fields[unsafe_offset=10]
    var regular_secondary_used = fields[unsafe_offset=11]
    var code_review_primary_used_present = fields[unsafe_offset=12]
    var code_review_primary_used = fields[unsafe_offset=13]
    var code_review_secondary_used_present = fields[unsafe_offset=14]
    var code_review_secondary_used = fields[unsafe_offset=15]
    var include_code_review = fields[unsafe_offset=16]

    var any_unknown_window: Int64 = 0
    var any_exhausted_window: Int64 = 0
    if regular_present == 1:
        if (
            (regular_primary_window_present == 1 and regular_primary_used_present == 0)
            or (
                regular_secondary_window_present == 1
                and regular_secondary_used_present == 0
            )
        ):
            any_unknown_window = 1
        if (
            (regular_primary_used_present == 1 and regular_primary_used >= 100)
            or (
                regular_secondary_used_present == 1
                and regular_secondary_used >= 100
            )
        ):
            any_exhausted_window = 1

    var code_review_ready: Int64 = 1
    if (
        (code_review_primary_used_present == 1 and code_review_primary_used >= 100)
        or (
            code_review_secondary_used_present == 1
            and code_review_secondary_used >= 100
        )
    ):
        code_review_ready = 0

    var plan = quota_openai_model_capacity_decision(
        model_kind,
        regular_present,
        regular_ready,
        generic_ready,
        reserve_ready,
        regular_blocked,
        any_unknown_window,
        any_exhausted_window,
        include_code_review,
        code_review_ready,
    )
    output[unsafe_offset=0] = plan[0]
    output[unsafe_offset=1] = plan[1]
    output[unsafe_offset=2] = plan[2]
    output[unsafe_offset=3] = plan[3]
    return 0
