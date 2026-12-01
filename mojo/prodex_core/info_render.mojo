from std.memory import Pointer

from rich_text import rich_view_ptr, rich_view_valid
from rich_types import ProdexRichStringView
from runtime_math import INT64_MAX, UINT64_MAX

comptime INFO_RENDER_ABI_VERSION: Int64 = 1
comptime INFO_RENDER_OK: Int64 = 0
comptime INFO_RENDER_INVALID: Int64 = 1
comptime INFO_RENDER_CAPACITY: Int64 = 3
comptime INFO_RENDER_ABI: Int64 = 4

# Retired operation IDs 15–19 and 23–27 stay reserved in ABI v1.
comptime INFO_RENDER_STATUS_PROFILE_FILTER: Int64 = 20
comptime INFO_RENDER_STATUS_TOKEN_PLAN: Int64 = 21
comptime INFO_RENDER_STATUS_RUNTIME_PROFILE: Int64 = 22
comptime INFO_STATUS_HISTORY_LIMIT: Int64 = 64

@fieldwise_init
struct InfoRenderWriter(Copyable):
    var output: Pointer[mut=True, UInt8, MutUntrackedOrigin]
    var capacity: Int64
    var written: Int64


def info_put_byte(
    writer: Pointer[mut=True, InfoRenderWriter, _], byte: UInt8
) -> Bool:
    if writer[].written < 0 or writer[].written >= writer[].capacity:
        return False
    writer[].output[unsafe_offset=writer[].written] = byte
    writer[].written += 1
    return True


def info_put_literal(
    writer: Pointer[mut=True, InfoRenderWriter, _], value: StringSlice
) -> Bool:
    var source = value.unsafe_ptr()
    for index in range(Int64(value.byte_length())):
        if not info_put_byte(writer, source[unsafe_offset=index]):
            return False
    return True


def info_put_u64(
    writer: Pointer[mut=True, InfoRenderWriter, _], value: UInt64
) -> Bool:
    if value == 0:
        return info_put_byte(writer, UInt8(48))
    var divisor: UInt64 = 1
    while value / divisor >= UInt64(10):
        divisor *= UInt64(10)
    var remaining = value
    while divisor > 0:
        if not info_put_byte(writer, UInt8(remaining / divisor) + UInt8(48)):
            return False
        remaining %= divisor
        divisor //= UInt64(10)
    return True


def info_unsigned(
    address: UInt, count: Int64, index: Int64
) -> UInt64:
    var values = Pointer[mut=False, UInt64, ImmUntrackedOrigin](
        unsafe_from_address=Int(address)
    )
    return values[unsafe_offset=index]


def info_signed(
    address: UInt, count: Int64, index: Int64
) -> Int64:
    var values = Pointer[mut=False, Int64, ImmUntrackedOrigin](
        unsafe_from_address=Int(address)
    )
    return values[unsafe_offset=index]


def info_text(
    address: UInt, count: Int64, index: Int64
) -> ProdexRichStringView:
    var values = Pointer[
        mut=False, ProdexRichStringView, ImmUntrackedOrigin
    ](unsafe_from_address=Int(address))
    return values[unsafe_offset=index].copy()


def info_validate_texts(address: UInt, count: Int64) -> Bool:
    if count < 0 or (count > 0 and address == 0):
        return False
    if count == 0:
        return True
    var values = Pointer[
        mut=False, ProdexRichStringView, ImmUntrackedOrigin
    ](unsafe_from_address=Int(address))
    for index in range(count):
        var value = values[unsafe_offset=index].copy()
        if not rich_view_valid(value, Int64(value.len)):
            return False
    return True


def info_status_compare_views(
    left: ProdexRichStringView, right: ProdexRichStringView
) -> Int64:
    var left_ptr = rich_view_ptr(left)
    var right_ptr = rich_view_ptr(right)
    var common = min(Int64(left.len), Int64(right.len))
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


def info_status_event_compare(
    left: Int64,
    right: Int64,
    unsigned_address: UInt,
    text_address: UInt,
) -> Int64:
    var left_timestamp = info_text(text_address, 0, left * 2)
    var right_timestamp = info_text(text_address, 0, right * 2)
    var compared = info_status_compare_views(left_timestamp, right_timestamp)
    if compared != 0:
        return compared

    var left_request_present = info_unsigned(unsigned_address, 0, left * 4)
    var right_request_present = info_unsigned(unsigned_address, 0, right * 4)
    if left_request_present < right_request_present:
        return -1
    if left_request_present > right_request_present:
        return 1
    if left_request_present == 1:
        var left_request = info_unsigned(unsigned_address, 0, left * 4 + 1)
        var right_request = info_unsigned(unsigned_address, 0, right * 4 + 1)
        if left_request < right_request:
            return -1
        if left_request > right_request:
            return 1

    var left_profile = info_text(text_address, 0, left * 2 + 1)
    var right_profile = info_text(text_address, 0, right * 2 + 1)
    compared = info_status_compare_views(left_profile, right_profile)
    if compared != 0:
        return compared
    if left < right:
        return -1
    if left > right:
        return 1
    return 0


def info_render_status_profile_filter(
    writer: Pointer[mut=True, InfoRenderWriter, _],
    unsigned_address: UInt,
    unsigned_count: Int64,
) -> Bool:
    var first = True
    for index in range(unsigned_count):
        var eligible = info_unsigned(unsigned_address, unsigned_count, index)
        if eligible != 0 and eligible != 1:
            return False
        if eligible == 1:
            if not first and not info_put_byte(writer, UInt8(44)):
                return False
            if not info_put_u64(writer, UInt64(index)):
                return False
            first = False
    return True


def info_render_status_token_plan(
    writer: Pointer[mut=True, InfoRenderWriter, _],
    unsigned_address: UInt,
    text_address: UInt,
    output_address: UInt,
    output_capacity: Int64,
    event_count: Int64,
) -> Bool:
    # ponytail: O(events * 64) bounded history selection; use merge sort if cap grows.
    var scratch_bytes = INFO_STATUS_HISTORY_LIMIT * 8
    if output_capacity < scratch_bytes:
        return False
    var scratch = Pointer[mut=True, UInt64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address + UInt(output_capacity - scratch_bytes))
    )
    var first_index: Int64 = 0
    var latest_index: Int64 = 0
    var kept: Int64 = 0
    for candidate in range(event_count):
        if candidate == 0:
            first_index = candidate
            latest_index = candidate
        else:
            if info_status_event_compare(
                candidate, first_index, unsigned_address, text_address
            ) < 0:
                first_index = candidate
            if info_status_event_compare(
                candidate, latest_index, unsigned_address, text_address
            ) >= 0:
                latest_index = candidate

        var position = kept
        while position > 0 and info_status_event_compare(
            candidate,
            Int64(scratch[unsafe_offset=position - 1]),
            unsigned_address,
            text_address,
        ) < 0:
            position -= 1

        if kept < INFO_STATUS_HISTORY_LIMIT:
            var shift = kept
            while shift > position:
                scratch[unsafe_offset=shift] = scratch[unsafe_offset=shift - 1]
                shift -= 1
            scratch[unsafe_offset=position] = UInt64(candidate)
            kept += 1
        elif position == INFO_STATUS_HISTORY_LIMIT:
            for shift in range(INFO_STATUS_HISTORY_LIMIT - 1):
                scratch[unsafe_offset=shift] = scratch[unsafe_offset=shift + 1]
            scratch[unsafe_offset=INFO_STATUS_HISTORY_LIMIT - 1] = UInt64(candidate)
        elif position > 0:
            # ponytail: bounded insertion keeps the latest 64 events; sort cost is capped.
            for shift in range(INFO_STATUS_HISTORY_LIMIT - 1):
                scratch[unsafe_offset=shift] = scratch[unsafe_offset=shift + 1]
            var insert = position - 1
            var shift = INFO_STATUS_HISTORY_LIMIT - 1
            while shift > insert:
                scratch[unsafe_offset=shift] = scratch[unsafe_offset=shift - 1]
                shift -= 1
            scratch[unsafe_offset=insert] = UInt64(candidate)

    if event_count == 0:
        if not info_put_literal(writer, StringSlice("-;-")):
            return False
    elif not (
        info_put_u64(writer, UInt64(first_index))
        and info_put_byte(writer, UInt8(59))
        and info_put_u64(writer, UInt64(latest_index))
    ):
        return False
    if not (
        info_put_byte(writer, UInt8(59))
        and info_put_u64(writer, UInt64(kept))
        and info_put_byte(writer, UInt8(59))
    ):
        return False

    for index in range(kept):
        if index > 0 and not info_put_byte(writer, UInt8(44)):
            return False
        var event_index = Int64(scratch[unsafe_offset=index])
        var input_tokens = info_unsigned(unsigned_address, 0, event_index * 4 + 2)
        var output_tokens = info_unsigned(unsigned_address, 0, event_index * 4 + 3)
        var total = UINT64_MAX
        if input_tokens <= UINT64_MAX - output_tokens:
            total = input_tokens + output_tokens
        if not info_put_u64(writer, total):
            return False
    return True


def info_render_status_runtime_profile(
    writer: Pointer[mut=True, InfoRenderWriter, _],
    signed_address: UInt,
    signed_count: Int64,
    unsigned_address: UInt,
    text_address: UInt,
    text_count: Int64,
    presence: UInt64,
) -> Bool:
    if info_unsigned(unsigned_address, 1, 0) == 0:
        return info_put_byte(writer, UInt8(48))
    var latest: Int64 = -1
    for index in range(signed_count):
        if latest < 0 or info_signed(signed_address, signed_count, index) >= info_signed(
            signed_address, signed_count, latest
        ):
            latest = index
    if latest >= 0:
        return info_put_u64(writer, UInt64(latest + 2))
    if (presence & UInt64(1)) != 0:
        return info_put_byte(writer, UInt8(49))
    return info_put_byte(writer, UInt8(48))


@export("prodex_terminal_info_render_v1")
def prodex_terminal_info_render_v1(
    abi_version: Int64,
    operation: Int64,
    signed_address: UInt,
    signed_count: Int64,
    unsigned_address: UInt,
    unsigned_count: Int64,
    text_address: UInt,
    text_count: Int64,
    presence: UInt64,
    output_address: UInt,
    output_capacity: Int64,
    written_address: UInt,
) abi("C") -> Int64:
    if (
        abi_version != INFO_RENDER_ABI_VERSION
        or operation < INFO_RENDER_STATUS_PROFILE_FILTER
        or operation > INFO_RENDER_STATUS_RUNTIME_PROFILE
        or signed_count < 0
        or unsigned_count < 0
        or text_count < 0
        or (signed_count > 0 and signed_address == 0)
        or (unsigned_count > 0 and unsigned_address == 0)
        or not info_validate_texts(text_address, text_count)
        or output_capacity < 0
        or (output_capacity > 0 and output_address == 0)
        or written_address == 0
    ):
        return INFO_RENDER_INVALID

    if operation == INFO_RENDER_STATUS_PROFILE_FILTER:
        if signed_count != 0 or text_count != 0:
            return INFO_RENDER_INVALID
        for index in range(unsigned_count):
            if info_unsigned(unsigned_address, unsigned_count, index) > 1:
                return INFO_RENDER_INVALID
    elif operation == INFO_RENDER_STATUS_TOKEN_PLAN:
        if signed_count != 0 or text_count % 2 != 0 or text_count > INT64_MAX / 2:
            return INFO_RENDER_INVALID
        if unsigned_count != text_count * 2:
            return INFO_RENDER_INVALID
        for row in range(text_count // 2):
            var request_present = info_unsigned(unsigned_address, unsigned_count, row * 4)
            var request_value = info_unsigned(unsigned_address, unsigned_count, row * 4 + 1)
            if request_present > 1 or (request_present == 0 and request_value != 0):
                return INFO_RENDER_INVALID
    elif operation == INFO_RENDER_STATUS_RUNTIME_PROFILE:
        if (
            unsigned_count != 1
            or text_count < 2
            or signed_count != text_count - 2
            or presence > 1
            or info_unsigned(unsigned_address, unsigned_count, 0) > 1
        ):
            return INFO_RENDER_INVALID
    var writer_capacity = output_capacity
    if operation == INFO_RENDER_STATUS_TOKEN_PLAN:
        if output_capacity < INFO_STATUS_HISTORY_LIMIT * 8:
            return INFO_RENDER_INVALID
        writer_capacity -= INFO_STATUS_HISTORY_LIMIT * 8
        if (output_address % UInt(8)) != 0 or (output_capacity % 8) != 0:
            return INFO_RENDER_INVALID
    var writer = InfoRenderWriter(
        Pointer[mut=True, UInt8, MutUntrackedOrigin](
            unsafe_from_address=Int(output_address)
        ),
        writer_capacity,
        0,
    )
    var ok = False
    if operation == INFO_RENDER_STATUS_PROFILE_FILTER:
        ok = info_render_status_profile_filter(
            Pointer(to=writer), unsigned_address, unsigned_count
        )
    elif operation == INFO_RENDER_STATUS_TOKEN_PLAN:
        ok = info_render_status_token_plan(
            Pointer(to=writer),
            unsigned_address,
            text_address,
            output_address,
            output_capacity,
            text_count // 2,
        )
    elif operation == INFO_RENDER_STATUS_RUNTIME_PROFILE:
        ok = info_render_status_runtime_profile(
            Pointer(to=writer),
            signed_address,
            signed_count,
            unsigned_address,
            text_address,
            text_count,
            presence,
        )
    var written = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(written_address)
    )
    written[] = writer.written
    return INFO_RENDER_OK if ok else INFO_RENDER_CAPACITY
