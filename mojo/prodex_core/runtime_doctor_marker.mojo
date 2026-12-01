from std.memory import Pointer

from rich_text import (
    rich_codepoint,
    rich_codepoint_width,
    rich_unicode_space,
    rich_view_matches_literal,
    rich_view_ptr,
    rich_view_valid,
    rich_views_equal,
)
from rich_types import ProdexRichStringView

comptime RUNTIME_DOCTOR_ROUTE_HEALTH_GROUPS_ABI_VERSION: Int64 = 1
comptime RUNTIME_DOCTOR_ROUTE_HEALTH_GROUPS_MAX_ROWS: Int64 = 65_536
comptime RUNTIME_DOCTOR_ROUTE_HEALTH_GROUPS_MAX_TEXT_BYTES: Int64 = 4 * 1024 * 1024


# Route-health marker fields can target a concrete profile or route, or
# explicitly carry '-' as an all-target placeholder. These are diagnostic
# matching rules; the Rust report adapter supplies only borrowed log fields.
comptime RUNTIME_DOCTOR_ROUTE_MARKER_FIELDS_ABI_VERSION: Int64 = 1
comptime RUNTIME_DOCTOR_ROUTE_MARKER_NUMBER_ABI_VERSION: Int64 = 1
comptime RUNTIME_DOCTOR_ROUTE_MARKER_U32: Int64 = 0
comptime RUNTIME_DOCTOR_ROUTE_MARKER_I64: Int64 = 1


def runtime_doctor_route_marker_dimension_matches(
    marker_value: ProdexRichStringView,
    present: Bool,
    requested: ProdexRichStringView,
) -> Bool:
    return (
        not present
        or rich_views_equal(marker_value, requested)
        or rich_view_matches_literal["-"](marker_value, False)
    )


@export("prodex_mojo_runtime_doctor_route_marker_matches_v1")
def prodex_mojo_runtime_doctor_route_marker_matches_v1(
    abi_version: Int64,
    marker_profile_address: UInt,
    marker_profile_present: Int64,
    marker_route_address: UInt,
    marker_route_present: Int64,
    requested_profile_address: UInt,
    requested_route_address: UInt,
    result_address: UInt,
) abi("C") -> Int64:
    if abi_version != RUNTIME_DOCTOR_ROUTE_MARKER_FIELDS_ABI_VERSION:
        return 4
    if (
        marker_profile_address == 0 or marker_route_address == 0
        or requested_profile_address == 0 or requested_route_address == 0
        or result_address == 0
        or (marker_profile_present != 0 and marker_profile_present != 1)
        or (marker_route_present != 0 and marker_route_present != 1)
    ):
        return 1
    var marker_profile = Pointer[mut=False, ProdexRichStringView, ImmUntrackedOrigin](
        unsafe_from_address=Int(marker_profile_address)
    )[].copy()
    var marker_route = Pointer[mut=False, ProdexRichStringView, ImmUntrackedOrigin](
        unsafe_from_address=Int(marker_route_address)
    )[].copy()
    var requested_profile = Pointer[mut=False, ProdexRichStringView, ImmUntrackedOrigin](
        unsafe_from_address=Int(requested_profile_address)
    )[].copy()
    var requested_route = Pointer[mut=False, ProdexRichStringView, ImmUntrackedOrigin](
        unsafe_from_address=Int(requested_route_address)
    )[].copy()
    if (
        not rich_view_valid(marker_profile, 0x7FFFFFFFFFFFFFFF)
        or not rich_view_valid(marker_route, 0x7FFFFFFFFFFFFFFF)
        or not rich_view_valid(requested_profile, 0x7FFFFFFFFFFFFFFF)
        or not rich_view_valid(requested_route, 0x7FFFFFFFFFFFFFFF)
    ):
        return 2
    var result = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(result_address)
    )
    result[] = 1 if (
        runtime_doctor_route_marker_dimension_matches(
            marker_profile, marker_profile_present == 1, requested_profile
        )
        and runtime_doctor_route_marker_dimension_matches(
            marker_route, marker_route_present == 1, requested_route
        )
    ) else 0
    return 0


def runtime_doctor_route_marker_parse_number(
    value: ProdexRichStringView,
    kind: Int64,
) -> Tuple[Bool, Int64]:
    var length = Int64(value.len)
    if length == 0:
        return (False, Int64(0))
    var source = rich_view_ptr(value)
    var negative = source[unsafe_offset=0] == 45
    if negative and kind == RUNTIME_DOCTOR_ROUTE_MARKER_U32:
        return (False, Int64(0))
    var cursor: Int64 = 0
    if negative or source[unsafe_offset=0] == 43:
        cursor = 1
    if cursor == length:
        return (False, Int64(0))
    var maximum = UInt64(4294967295)
    if kind == RUNTIME_DOCTOR_ROUTE_MARKER_I64:
        maximum = UInt64(9223372036854775807)
        if negative:
            maximum = UInt64(9223372036854775808)
    var parsed = UInt64(0)
    while cursor < length:
        var byte = source[unsafe_offset=cursor]
        if byte < 48 or byte > 57:
            return (False, Int64(0))
        var digit = UInt64(byte - 48)
        if parsed > (maximum - digit) // UInt64(10):
            return (False, Int64(0))
        parsed = parsed * UInt64(10) + digit
        cursor += 1
    if negative:
        if parsed == UInt64(9223372036854775808):
            return (True, Int64(-9223372036854775807) - 1)
        return (True, -Int64(parsed))
    return (True, Int64(parsed))


@export("prodex_mojo_runtime_doctor_route_marker_number_v1")
def prodex_mojo_runtime_doctor_route_marker_number_v1(
    abi_version: Int64,
    value_address: UInt,
    input_present: Int64,
    kind: Int64,
    output_address: UInt,
) abi("C") -> Int64:
    if abi_version != RUNTIME_DOCTOR_ROUTE_MARKER_NUMBER_ABI_VERSION:
        return 4
    if (
        value_address == 0 or output_address == 0
        or (input_present != 0 and input_present != 1)
        or (kind != RUNTIME_DOCTOR_ROUTE_MARKER_U32
            and kind != RUNTIME_DOCTOR_ROUTE_MARKER_I64)
    ):
        return 1
    var source = Pointer[mut=False, ProdexRichStringView, ImmUntrackedOrigin](
        unsafe_from_address=Int(value_address)
    )[].copy()
    if not rich_view_valid(source, 0x7FFFFFFFFFFFFFFF):
        return 2
    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    output[unsafe_offset=0] = 0
    output[unsafe_offset=1] = 0
    if input_present == 0:
        return 0
    var parsed = runtime_doctor_route_marker_parse_number(source, kind)
    if parsed[0]:
        output[unsafe_offset=0] = 1
        output[unsafe_offset=1] = parsed[1]
    return 0


def runtime_doctor_route_health_compare_text(
    left: ProdexRichStringView, right: ProdexRichStringView
) -> Int64:
    var left_ptr = rich_view_ptr(left)
    var right_ptr = rich_view_ptr(right)
    var common = Int64(left.len)
    if right.len < UInt(common):
        common = Int64(right.len)
    for index in range(common):
        var left_byte = left_ptr[unsafe_offset=index]
        var right_byte = right_ptr[unsafe_offset=index]
        if left_byte < right_byte:
            return -1
        if left_byte > right_byte:
            return 1
    if left.len < right.len:
        return -1
    if left.len > right.len:
        return 1
    return 0


def runtime_doctor_route_health_group_is_better(
    candidate_representative: Int64,
    candidate_count: Int64,
    previous: Int64,
    profiles: Pointer[mut=False, ProdexRichStringView, _],
    routes: Pointer[mut=False, ProdexRichStringView, _],
    representative_indices: Pointer[mut=True, Int64, _],
    event_counts: Pointer[mut=True, Int64, _],
) -> Bool:
    # In insertion sort, a shift overwrites the slot at the original position.
    # The candidate must remain the saved immutable row, not a reread slot.
    var previous_count = event_counts[unsafe_offset=previous]
    if candidate_count != previous_count:
        return candidate_count > previous_count
    var previous_representative = representative_indices[unsafe_offset=previous]
    var profile_order = runtime_doctor_route_health_compare_text(
        profiles[unsafe_offset=candidate_representative],
        profiles[unsafe_offset=previous_representative],
    )
    if profile_order != 0:
        return profile_order < 0
    var route_order = runtime_doctor_route_health_compare_text(
        routes[unsafe_offset=candidate_representative],
        routes[unsafe_offset=previous_representative],
    )
    if route_order != 0:
        return route_order < 0
    return candidate_representative < previous_representative


@export("prodex_mojo_runtime_doctor_route_health_groups_v1")
def prodex_mojo_runtime_doctor_route_health_groups_v1(
    abi_version: Int64,
    profiles_address: UInt,
    routes_address: UInt,
    event_flags_address: UInt,
    input_count: Int64,
    representative_indices_address: UInt,
    event_counts_address: UInt,
    latest_event_indices_address: UInt,
    profile_row_indices_address: UInt,
    output_count_address: UInt,
) abi("C") -> Int64:
    if abi_version != RUNTIME_DOCTOR_ROUTE_HEALTH_GROUPS_ABI_VERSION:
        return 4
    if (
        output_count_address == 0
        or input_count < 0
        or input_count > RUNTIME_DOCTOR_ROUTE_HEALTH_GROUPS_MAX_ROWS
    ):
        return 1
    var output_count = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_count_address)
    )
    output_count[] = 0
    if input_count == 0:
        return 0
    if (
        profiles_address == 0
        or routes_address == 0
        or event_flags_address == 0
        or representative_indices_address == 0
        or event_counts_address == 0
        or latest_event_indices_address == 0
        or profile_row_indices_address == 0
    ):
        return 1
    var profiles = Pointer[mut=False, ProdexRichStringView, ImmUntrackedOrigin](
        unsafe_from_address=Int(profiles_address)
    )
    var routes = Pointer[mut=False, ProdexRichStringView, ImmUntrackedOrigin](
        unsafe_from_address=Int(routes_address)
    )
    var event_flags = Pointer[mut=False, Int64, ImmUntrackedOrigin](
        unsafe_from_address=Int(event_flags_address)
    )
    var representative_indices = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(representative_indices_address)
    )
    var event_counts = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(event_counts_address)
    )
    var latest_event_indices = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(latest_event_indices_address)
    )
    var profile_row_indices = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(profile_row_indices_address)
    )

    for index in range(input_count):
        var profile = profiles[unsafe_offset=index].copy()
        var route = routes[unsafe_offset=index].copy()
        if (
            not rich_view_valid(profile, RUNTIME_DOCTOR_ROUTE_HEALTH_GROUPS_MAX_TEXT_BYTES)
            or not rich_view_valid(route, RUNTIME_DOCTOR_ROUTE_HEALTH_GROUPS_MAX_TEXT_BYTES)
        ):
            return 2
        var flag = event_flags[unsafe_offset=index]
        if flag != 0 and flag != 1:
            return 1
        var group: Int64 = -1
        for candidate in range(output_count[]):
            var representative = representative_indices[unsafe_offset=candidate]
            if (
                rich_views_equal(profile, profiles[unsafe_offset=representative])
                and rich_views_equal(route, routes[unsafe_offset=representative])
            ):
                group = candidate
                break
        if group < 0:
            group = output_count[]
            representative_indices[unsafe_offset=group] = index
            event_counts[unsafe_offset=group] = 0
            latest_event_indices[unsafe_offset=group] = -1
            profile_row_indices[unsafe_offset=group] = -1
            output_count[] = group + 1
        if flag == 1:
            event_counts[unsafe_offset=group] += 1
            latest_event_indices[unsafe_offset=group] = index
        else:
            profile_row_indices[unsafe_offset=group] = index

    var position: Int64 = 1
    while position < output_count[]:
        var selected = position
        var selected_representative = representative_indices[unsafe_offset=selected]
        var selected_count = event_counts[unsafe_offset=selected]
        var selected_latest = latest_event_indices[unsafe_offset=selected]
        var selected_profile_row = profile_row_indices[unsafe_offset=selected]
        var candidate = position
        while candidate > 0:
            var previous = candidate - 1
            if not runtime_doctor_route_health_group_is_better(
                selected_representative,
                selected_count,
                previous,
                profiles,
                routes,
                representative_indices,
                event_counts,
            ):
                break
            representative_indices[unsafe_offset=candidate] = representative_indices[
                unsafe_offset=previous
            ]
            event_counts[unsafe_offset=candidate] = event_counts[
                unsafe_offset=previous
            ]
            latest_event_indices[unsafe_offset=candidate] = latest_event_indices[
                unsafe_offset=previous
            ]
            profile_row_indices[unsafe_offset=candidate] = profile_row_indices[
                unsafe_offset=previous
            ]
            candidate -= 1
        representative_indices[unsafe_offset=candidate] = selected_representative
        event_counts[unsafe_offset=candidate] = selected_count
        latest_event_indices[unsafe_offset=candidate] = selected_latest
        profile_row_indices[unsafe_offset=candidate] = selected_profile_row
        position += 1
    return 0


# Reproduce the first whitespace-delimited "reason=" or "outcome=" value.
# The returned byte range remains borrowed from the caller's validated UTF-8.
def runtime_doctor_reason_token_prefix[literal: StaticString](
    ptr: Pointer[mut=False, UInt8, _],
    token_start: Int64,
    token_end: Int64,
) -> Bool:
    var prefix_len = Int64(literal.byte_length())
    if token_end - token_start < prefix_len:
        return False
    var expected = literal.unsafe_ptr()
    for index in range(prefix_len):
        if ptr[unsafe_offset=token_start + index] != expected[unsafe_offset=index]:
            return False
    return True


def runtime_doctor_reason_token_offsets(
    detail: ProdexRichStringView,
) -> Tuple[Int64, Int64]:
    var source = rich_view_ptr(detail)
    var length = Int64(detail.len)
    var cursor: Int64 = 0
    while cursor < length:
        while cursor < length:
            var width = rich_codepoint_width(source[unsafe_offset=cursor])
            if not rich_unicode_space(rich_codepoint(source, cursor, width)):
                break
            cursor += width
        if cursor == length:
            break
        var token_start = cursor
        while cursor < length:
            var width = rich_codepoint_width(source[unsafe_offset=cursor])
            if rich_unicode_space(rich_codepoint(source, cursor, width)):
                break
            cursor += width
        var prefix: Int64 = 0
        if runtime_doctor_reason_token_prefix["reason="](
            source, token_start, cursor
        ):
            prefix = 7
        elif runtime_doctor_reason_token_prefix["outcome="](
            source, token_start, cursor
        ):
            prefix = 8
        if prefix > 0:
            return (token_start + prefix, cursor)
    return (-1, -1)


# Search in reverse through the latest event for the matching profile/route
# whose details contain a reason token. Output [event index, start, end].
@export("prodex_mojo_runtime_doctor_route_latest_reason_v1")
def prodex_mojo_runtime_doctor_route_latest_reason_v1(
    abi_version: Int64,
    profile_views_address: UInt,
    route_views_address: UInt,
    detail_views_address: UInt,
    event_count: Int64,
    latest_index: Int64,
    target_profile_address: UInt,
    target_route_address: UInt,
    output_address: UInt,
) abi("C") -> Int64:
    if abi_version != 1:
        return 4
    if (
        event_count < 0
        or event_count > RUNTIME_DOCTOR_ROUTE_HEALTH_GROUPS_MAX_ROWS
        or latest_index < 0
        or latest_index >= event_count
        or profile_views_address == 0
        or route_views_address == 0
        or detail_views_address == 0
        or target_profile_address == 0
        or target_route_address == 0
        or output_address == 0
    ):
        return 1
    var profiles = Pointer[mut=False, ProdexRichStringView, ImmUntrackedOrigin](
        unsafe_from_address=Int(profile_views_address)
    )
    var routes = Pointer[mut=False, ProdexRichStringView, ImmUntrackedOrigin](
        unsafe_from_address=Int(route_views_address)
    )
    var details = Pointer[mut=False, ProdexRichStringView, ImmUntrackedOrigin](
        unsafe_from_address=Int(detail_views_address)
    )
    var target_profile = Pointer[mut=False, ProdexRichStringView, ImmUntrackedOrigin](
        unsafe_from_address=Int(target_profile_address)
    )[].copy()
    var target_route = Pointer[mut=False, ProdexRichStringView, ImmUntrackedOrigin](
        unsafe_from_address=Int(target_route_address)
    )[].copy()
    if (
        not rich_view_valid(target_profile, Int64(4 * 1024 * 1024))
        or not rich_view_valid(target_route, Int64(4 * 1024 * 1024))
    ):
        return 2
    for index in range(event_count):
        if (
            not rich_view_valid(profiles[unsafe_offset=index].copy(), Int64(4 * 1024 * 1024))
            or not rich_view_valid(routes[unsafe_offset=index].copy(), Int64(4 * 1024 * 1024))
            or not rich_view_valid(details[unsafe_offset=index].copy(), Int64(4 * 1024 * 1024))
        ):
            return 2

    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    output[unsafe_offset=0] = -1
    output[unsafe_offset=1] = -1
    output[unsafe_offset=2] = -1
    var cursor = latest_index
    while cursor >= 0:
        if (
            rich_views_equal(profiles[unsafe_offset=cursor].copy(), target_profile)
            and rich_views_equal(routes[unsafe_offset=cursor].copy(), target_route)
        ):
            var offsets = runtime_doctor_reason_token_offsets(
                details[unsafe_offset=cursor].copy()
            )
            if offsets[0] >= 0:
                output[unsafe_offset=0] = cursor
                output[unsafe_offset=1] = offsets[0]
                output[unsafe_offset=2] = offsets[1]
                break
        cursor -= 1
    return 0
