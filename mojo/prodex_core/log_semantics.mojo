from std.memory import Pointer

from rich_text import rich_codepoint, rich_codepoint_width, rich_trim_bounds, rich_view_valid, rich_utf8_valid
from rich_types import ProdexRichStringView, rich_view_ptr

comptime PRODEX_LOG_LEVEL_ABI_VERSION: Int64 = 1
comptime PRODEX_LOG_LEVEL_MAX_BYTES: Int64 = 4096


def log_view_part_matches(
    ptr: Pointer[mut=False, UInt8, _], start: Int64, part: StringSlice
) -> Bool:
    var right = part.unsafe_ptr()
    for index in range(Int64(part.byte_length())):
        if ptr[unsafe_offset=start + index] != right[unsafe_offset=index]:
            return False
    return True


def log_view_starts_sequence2(
    view: ProdexRichStringView, first: StringSlice, second: StringSlice
) -> Bool:
    var total = Int64(first.byte_length()) + Int64(second.byte_length())
    if total > Int64(view.len) or view.ptr == 0:
        return False
    var ptr = rich_view_ptr(view)
    return log_view_part_matches(ptr, 0, first) and log_view_part_matches(
        ptr, Int64(first.byte_length()), second
    )


def log_view_starts_sequence3(
    view: ProdexRichStringView,
    first: StringSlice,
    second: StringSlice,
    third: StringSlice,
) -> Bool:
    var first_length = Int64(first.byte_length())
    var second_length = Int64(second.byte_length())
    var total = first_length + second_length + Int64(third.byte_length())
    if total > Int64(view.len) or view.ptr == 0:
        return False
    var ptr = rich_view_ptr(view)
    return log_view_part_matches(ptr, 0, first) and log_view_part_matches(
        ptr, first_length, second
    ) and log_view_part_matches(ptr, first_length + second_length, third)


def log_view_contains_sequence3(
    view: ProdexRichStringView,
    first: StringSlice,
    second: StringSlice,
    third: StringSlice,
) -> Bool:
    var first_length = Int64(first.byte_length())
    var second_length = Int64(second.byte_length())
    var third_length = Int64(third.byte_length())
    var total = first_length + second_length + third_length
    if total <= 0 or total > Int64(view.len) or view.ptr == 0:
        return False
    var ptr = rich_view_ptr(view)
    for start in range(Int64(view.len) - total + 1):
        if log_view_part_matches(ptr, start, first) and log_view_part_matches(
            ptr, start + first_length, second
        ) and log_view_part_matches(
            ptr, start + first_length + second_length, third
        ):
            return True
    return False


def log_view_contains_sequence5(
    view: ProdexRichStringView,
    first: StringSlice,
    second: StringSlice,
    third: StringSlice,
    fourth: StringSlice,
    fifth: StringSlice,
) -> Bool:
    var first_length = Int64(first.byte_length())
    var second_length = Int64(second.byte_length())
    var third_length = Int64(third.byte_length())
    var fourth_length = Int64(fourth.byte_length())
    var total = (
        first_length
        + second_length
        + third_length
        + fourth_length
        + Int64(fifth.byte_length())
    )
    if total <= 0 or total > Int64(view.len) or view.ptr == 0:
        return False
    var ptr = rich_view_ptr(view)
    for start in range(Int64(view.len) - total + 1):
        if not log_view_part_matches(ptr, start, first):
            continue
        var second_start = start + first_length
        if not log_view_part_matches(ptr, second_start, second):
            continue
        var third_start = second_start + second_length
        if not log_view_part_matches(ptr, third_start, third):
            continue
        var fourth_start = third_start + third_length
        if not log_view_part_matches(ptr, fourth_start, fourth):
            continue
        if log_view_part_matches(ptr, fourth_start + fourth_length, fifth):
            return True
    return False


def log_view_contains_json_level(
    view: ProdexRichStringView, field: StringSlice, level: StringSlice
) -> Bool:
    return log_view_contains_sequence5(
        view,
        StringSlice("\""),
        field,
        StringSlice("\":\""),
        level,
        StringSlice("\""),
    ) or log_view_contains_sequence5(
        view,
        StringSlice("\""),
        field,
        StringSlice("\": \""),
        level,
        StringSlice("\""),
    )


def log_view_contains_kv_level(
    view: ProdexRichStringView, field: StringSlice, level: StringSlice
) -> Bool:
    return log_view_contains_sequence3(view, field, StringSlice("="), level) or log_view_contains_sequence3(
        view, field, StringSlice(": "), level
    )


def log_view_level_matches(view: ProdexRichStringView, level_id: Int64) -> Bool:
    if level_id < 1 or level_id > 7:
        return False
    var level = StringSlice("fatal")
    if level_id == 2:
        level = StringSlice("error")
    elif level_id == 3:
        level = StringSlice("warn")
    elif level_id == 4:
        level = StringSlice("warning")
    elif level_id == 5:
        level = StringSlice("info")
    elif level_id == 6:
        level = StringSlice("debug")
    elif level_id == 7:
        level = StringSlice("trace")

    for field in [StringSlice("level"), StringSlice("severity"), StringSlice("status")]:
        if log_view_contains_json_level(view, field, level) or log_view_contains_kv_level(
            view, field, level
        ):
            return True
    return log_view_starts_sequence2(view, level, StringSlice(" ")) or log_view_starts_sequence2(
        view, level, StringSlice(":")
    ) or log_view_starts_sequence2(view, level, StringSlice("\t")) or log_view_starts_sequence3(
        view, StringSlice("["), level, StringSlice("]")
    ) or log_view_contains_sequence3(
        view, StringSlice(" "), level, StringSlice(" ")
    ) or log_view_contains_sequence3(
        view, StringSlice(" "), level, StringSlice(":")
    ) or log_view_contains_sequence3(
        view, StringSlice(" ["), level, StringSlice("]")
    ) or log_view_contains_sequence3(
        view, StringSlice(" "), level, StringSlice("\t")
    )


@export("prodex_mojo_log_level_classify_v1")
def prodex_mojo_log_level_classify_v1(
    abi_version: Int64, event_address: UInt, level_address: UInt
) abi("C") -> Int64:
    if (
        abi_version != PRODEX_LOG_LEVEL_ABI_VERSION
        or event_address == 0
        or level_address == 0
    ):
        return 1
    var event_ptr = Pointer[
        mut=False, ProdexRichStringView, ImmUntrackedOrigin
    ](unsafe_from_address=Int(event_address))
    var event = event_ptr[].copy()
    if not rich_view_valid(event, PRODEX_LOG_LEVEL_MAX_BYTES):
        return 2

    var level = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(level_address)
    )
    level[] = 0
    var candidate: Int64 = 1
    while candidate <= 7:
        if log_view_level_matches(event, candidate):
            if candidate >= 4:
                level[] = candidate - 1
            else:
                level[] = candidate
            return 0
        candidate += 1
    return 0


def transcript_codepoint_is_control(codepoint: Int64) -> Bool:
    return codepoint <= 31 or (codepoint >= 127 and codepoint <= 159)


comptime PRODEX_UPSTREAM_PAYLOAD_ABI_VERSION: Int64 = 1
comptime UPSTREAM_BINARY_UNKNOWN: Int64 = 0
comptime UPSTREAM_BINARY_PNG: Int64 = 1
comptime UPSTREAM_BINARY_JPEG: Int64 = 2
comptime UPSTREAM_BINARY_GIF: Int64 = 3
comptime UPSTREAM_BINARY_PDF: Int64 = 4
comptime UPSTREAM_BINARY_ZIP: Int64 = 5
comptime UPSTREAM_BINARY_GZIP: Int64 = 6
comptime UPSTREAM_BINARY_ZSTD: Int64 = 7
comptime UPSTREAM_BINARY_WEBP: Int64 = 8


def upstream_payload_prefix(
    ptr: Pointer[mut=False, UInt8, _], length: Int64, literal: StringSlice
) -> Bool:
    var expected_length = Int64(literal.byte_length())
    if expected_length > length:
        return False
    var expected = literal.unsafe_ptr()
    for index in range(expected_length):
        if ptr[unsafe_offset=index] != expected[unsafe_offset=index]:
            return False
    return True


def upstream_payload_magic_kind(
    ptr: Pointer[mut=False, UInt8, _], length: Int64
) -> Int64:
    if (
        length >= 8
        and ptr[unsafe_offset=0] == 0x89
        and ptr[unsafe_offset=1] == 0x50
        and ptr[unsafe_offset=2] == 0x4E
        and ptr[unsafe_offset=3] == 0x47
        and ptr[unsafe_offset=4] == 0x0D
        and ptr[unsafe_offset=5] == 0x0A
        and ptr[unsafe_offset=6] == 0x1A
        and ptr[unsafe_offset=7] == 0x0A
    ):
        return UPSTREAM_BINARY_PNG
    if length >= 3 and ptr[unsafe_offset=0] == 0xFF and ptr[unsafe_offset=1] == 0xD8 and ptr[unsafe_offset=2] == 0xFF:
        return UPSTREAM_BINARY_JPEG
    if (
        upstream_payload_prefix(ptr, length, StringSlice("GIF87a"))
        or upstream_payload_prefix(ptr, length, StringSlice("GIF89a"))
    ):
        return UPSTREAM_BINARY_GIF
    if upstream_payload_prefix(ptr, length, StringSlice("%PDF-")):
        return UPSTREAM_BINARY_PDF
    if length >= 4 and ptr[unsafe_offset=0] == 0x50 and ptr[unsafe_offset=1] == 0x4B and ptr[unsafe_offset=2] == 0x03 and ptr[unsafe_offset=3] == 0x04:
        return UPSTREAM_BINARY_ZIP
    if length >= 2 and ptr[unsafe_offset=0] == 0x1F and ptr[unsafe_offset=1] == 0x8B:
        return UPSTREAM_BINARY_GZIP
    if (
        length >= 4
        and ptr[unsafe_offset=0] == 0x28
        and ptr[unsafe_offset=1] == 0xB5
        and ptr[unsafe_offset=2] == 0x2F
        and ptr[unsafe_offset=3] == 0xFD
    ):
        return UPSTREAM_BINARY_ZSTD
    if (
        length >= 12
        and upstream_payload_prefix(ptr, length, StringSlice("RIFF"))
        and ptr[unsafe_offset=8] == 0x57
        and ptr[unsafe_offset=9] == 0x45
        and ptr[unsafe_offset=10] == 0x42
        and ptr[unsafe_offset=11] == 0x50
    ):
        return UPSTREAM_BINARY_WEBP
    return UPSTREAM_BINARY_UNKNOWN


@export("prodex_mojo_upstream_payload_classify_v1")
def prodex_mojo_upstream_payload_classify_v1(
    abi_version: Int64,
    input_address: UInt,
    input_length: Int64,
    output_address: UInt,
) abi("C") -> Int64:
    if (
        abi_version != PRODEX_UPSTREAM_PAYLOAD_ABI_VERSION
        or input_length < 0
        or output_address == 0
        or (input_length > 0 and input_address == 0)
    ):
        return 1

    var ptr = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
        unsafe_from_address=Int(input_address)
    )
    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    output[unsafe_offset=0] = 0
    output[unsafe_offset=1] = upstream_payload_magic_kind(ptr, input_length)

    var view = ProdexRichStringView(input_address, UInt(input_length))
    if not rich_view_valid(view, input_length):
        return 0

    var cursor: Int64 = 0
    while cursor < input_length:
        var width = rich_codepoint_width(ptr[unsafe_offset=cursor])
        var codepoint = rich_codepoint(ptr, cursor, width)
        if (
            transcript_codepoint_is_control(codepoint)
            and codepoint != 9
            and codepoint != 10
            and codepoint != 13
        ):
            return 0
        cursor += width
    output[unsafe_offset=0] = 1
    return 0

comptime PREVIOUS_RESPONSE_LOG_ABI_VERSION: Int64 = 1
comptime PREVIOUS_RESPONSE_LOG_NOT_FOUND: Int64 = 0
comptime PREVIOUS_RESPONSE_LOG_RETRY_IMMEDIATE: Int64 = 1
comptime PREVIOUS_RESPONSE_LOG_STALE_CONTINUATION: Int64 = 2
comptime PREVIOUS_RESPONSE_LOG_FRESH_FALLBACK: Int64 = 3
comptime PREVIOUS_RESPONSE_LOG_AFFINITY_RELEASED: Int64 = 4

@fieldwise_init
struct PreviousResponseLogWriter(Copyable):
    var output: Pointer[mut=True, UInt8, MutUntrackedOrigin]
    var capacity: Int64
    var written: Int64


def previous_response_log_put_byte(
    writer: Pointer[mut=True, PreviousResponseLogWriter, _], byte: UInt8
) -> Bool:
    if writer[].written < 0 or writer[].written >= writer[].capacity:
        return False
    writer[].output[unsafe_offset=writer[].written] = byte
    writer[].written += 1
    return True


def previous_response_log_put_literal(
    writer: Pointer[mut=True, PreviousResponseLogWriter, _], value: StringSlice
) -> Bool:
    var source = value.unsafe_ptr()
    for index in range(Int64(value.byte_length())):
        if not previous_response_log_put_byte(
            writer, source[unsafe_offset=index]
        ):
            return False
    return True


def previous_response_log_put_view(
    writer: Pointer[mut=True, PreviousResponseLogWriter, _],
    value: ProdexRichStringView,
) -> Bool:
    var source = rich_view_ptr(value)
    for index in range(Int64(value.len)):
        if not previous_response_log_put_byte(
            writer, source[unsafe_offset=index]
        ):
            return False
    return True


def previous_response_log_put_u64(
    writer: Pointer[mut=True, PreviousResponseLogWriter, _], value: UInt64
) -> Bool:
    if value == 0:
        return previous_response_log_put_byte(writer, UInt8(48))
    var divisor: UInt64 = 1
    while value / divisor >= UInt64(10):
        divisor *= UInt64(10)
    var remaining = value
    while divisor > 0:
        if not previous_response_log_put_byte(
            writer, UInt8(remaining / divisor) + UInt8(48)
        ):
            return False
        remaining %= divisor
        divisor //= UInt64(10)
    return True


def previous_response_log_text(
    address: UInt, index: Int64
) -> ProdexRichStringView:
    var values = Pointer[
        mut=False, ProdexRichStringView, ImmUntrackedOrigin
    ](unsafe_from_address=Int(address))
    return values[unsafe_offset=index].copy()


def previous_response_log_validate_texts(address: UInt, count: Int64) -> Bool:
    if count != 6 or address == 0:
        return False
    var values = Pointer[
        mut=False, ProdexRichStringView, ImmUntrackedOrigin
    ](unsafe_from_address=Int(address))
    for index in range(count):
        var value = values[unsafe_offset=index].copy()
        if not rich_view_valid(value, Int64(value.len)):
            return False
    return True


def previous_response_log_put_suffix(
    writer: Pointer[mut=True, PreviousResponseLogWriter, _],
    text_address: UInt,
    presence: UInt64,
) -> Bool:
    if presence & UInt64(2) == 0:
        return True
    return (
        previous_response_log_put_literal(writer, StringSlice(" via="))
        and previous_response_log_put_view(
            writer, previous_response_log_text(text_address, 2)
        )
    )


def previous_response_log_put_not_found_prefix(
    writer: Pointer[mut=True, PreviousResponseLogWriter, _],
    request_id: UInt64,
    websocket_session: UInt64,
    text_address: UInt,
    presence: UInt64,
) -> Bool:
    if not (
        previous_response_log_put_literal(writer, StringSlice("request="))
        and previous_response_log_put_u64(writer, request_id)
        and previous_response_log_put_literal(writer, StringSlice(" transport="))
        and previous_response_log_put_view(
            writer, previous_response_log_text(text_address, 0)
        )
        and previous_response_log_put_literal(writer, StringSlice(" route="))
        and previous_response_log_put_view(
            writer, previous_response_log_text(text_address, 1)
        )
    ):
        return False
    if presence & UInt64(1) != 0:
        return (
            previous_response_log_put_literal(
                writer, StringSlice(" websocket_session=")
            )
            and previous_response_log_put_u64(writer, websocket_session)
        )
    return True


def previous_response_log_put_event_prefix(
    writer: Pointer[mut=True, PreviousResponseLogWriter, _],
    request_id: UInt64,
    websocket_session: UInt64,
    text_address: UInt,
    presence: UInt64,
) -> Bool:
    if not (
        previous_response_log_put_literal(writer, StringSlice("request="))
        and previous_response_log_put_u64(writer, request_id)
    ):
        return False
    if presence & UInt64(1) != 0:
        return (
            previous_response_log_put_literal(
                writer, StringSlice(" websocket_session=")
            )
            and previous_response_log_put_u64(writer, websocket_session)
        )
    return (
        previous_response_log_put_literal(writer, StringSlice(" transport="))
        and previous_response_log_put_view(
            writer, previous_response_log_text(text_address, 0)
        )
    )


def previous_response_log_render(
    writer: Pointer[mut=True, PreviousResponseLogWriter, _],
    operation: Int64,
    request_id: UInt64,
    websocket_session: UInt64,
    retry_index: UInt64,
    text_address: UInt,
    presence: UInt64,
) -> Bool:
    var profile = previous_response_log_text(text_address, 3)
    if operation == PREVIOUS_RESPONSE_LOG_NOT_FOUND:
        return (
            previous_response_log_put_not_found_prefix(
                writer,
                request_id,
                websocket_session,
                text_address,
                presence,
            )
            and previous_response_log_put_literal(
                writer, StringSlice(" previous_response_not_found profile=")
            )
            and previous_response_log_put_view(writer, profile)
            and previous_response_log_put_literal(
                writer, StringSlice(" retry_index=")
            )
            and previous_response_log_put_u64(writer, retry_index)
            and previous_response_log_put_literal(
                writer, StringSlice(" replay_turn_state=")
            )
            and previous_response_log_put_view(
                writer, previous_response_log_text(text_address, 4)
            )
            and previous_response_log_put_suffix(
                writer, text_address, presence
            )
        )
    if operation == PREVIOUS_RESPONSE_LOG_RETRY_IMMEDIATE:
        return (
            previous_response_log_put_event_prefix(
                writer,
                request_id,
                websocket_session,
                text_address,
                presence,
            )
            and previous_response_log_put_literal(
                writer,
                StringSlice(" previous_response_retry_immediate profile="),
            )
            and previous_response_log_put_view(writer, profile)
            and previous_response_log_put_literal(
                writer, StringSlice(" delay_ms=")
            )
            and previous_response_log_put_view(
                writer, previous_response_log_text(text_address, 4)
            )
            and previous_response_log_put_literal(
                writer, StringSlice(" reason=")
            )
            and previous_response_log_put_view(
                writer, previous_response_log_text(text_address, 5)
            )
            and previous_response_log_put_suffix(
                writer, text_address, presence
            )
        )
    if operation == PREVIOUS_RESPONSE_LOG_STALE_CONTINUATION:
        return (
            previous_response_log_put_event_prefix(
                writer,
                request_id,
                websocket_session,
                text_address,
                presence,
            )
            and previous_response_log_put_literal(
                writer,
                StringSlice(
                    " stale_continuation reason=previous_response_not_found_locked_affinity profile="
                ),
            )
            and previous_response_log_put_view(writer, profile)
            and previous_response_log_put_suffix(
                writer, text_address, presence
            )
        )
    if operation == PREVIOUS_RESPONSE_LOG_FRESH_FALLBACK:
        if not previous_response_log_put_event_prefix(
            writer,
            request_id,
            websocket_session,
            text_address,
            presence,
        ):
            return False
        if presence & UInt64(4) != 0:
            if not previous_response_log_put_literal(
                writer,
                StringSlice(" previous_response_fresh_fallback_blocked"),
            ):
                return False
        elif not previous_response_log_put_literal(
            writer, StringSlice(" previous_response_fresh_fallback")
        ):
            return False
        return (
            previous_response_log_put_literal(
                writer,
                StringSlice(
                    " reason=previous_response_not_found request_shape="
                ),
            )
            and previous_response_log_put_view(
                writer, previous_response_log_text(text_address, 4)
            )
            and previous_response_log_put_literal(
                writer, StringSlice(" outcome=")
            )
            and previous_response_log_put_view(
                writer, previous_response_log_text(text_address, 5)
            )
            and previous_response_log_put_literal(
                writer, StringSlice(" profile=")
            )
            and previous_response_log_put_view(writer, profile)
            and previous_response_log_put_suffix(
                writer, text_address, presence
            )
        )
    return (
        previous_response_log_put_event_prefix(
            writer,
            request_id,
            websocket_session,
            text_address,
            presence,
        )
        and previous_response_log_put_literal(
            writer, StringSlice(" previous_response_affinity_released profile=")
        )
        and previous_response_log_put_view(writer, profile)
        and previous_response_log_put_suffix(writer, text_address, presence)
    )


@export("prodex_mojo_previous_response_log_render_v1")
def prodex_mojo_previous_response_log_render_v1(
    abi_version: Int64,
    operation: Int64,
    request_id: UInt64,
    websocket_session: UInt64,
    retry_index: UInt64,
    text_address: UInt,
    text_count: Int64,
    presence: UInt64,
    output_address: UInt,
    output_capacity: Int64,
    written_address: UInt,
) abi("C") -> Int64:
    if abi_version != PREVIOUS_RESPONSE_LOG_ABI_VERSION:
        return 4
    if (
        operation < PREVIOUS_RESPONSE_LOG_NOT_FOUND
        or operation > PREVIOUS_RESPONSE_LOG_AFFINITY_RELEASED
        or presence > UInt64(7)
        or output_address == 0
        or output_capacity < 0
        or written_address == 0
        or not previous_response_log_validate_texts(text_address, text_count)
    ):
        return 1
    var output = Pointer[mut=True, UInt8, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    var written = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(written_address)
    )
    var writer = PreviousResponseLogWriter(output, output_capacity, 0)
    var ok = previous_response_log_render(
        Pointer(to=writer),
        operation,
        request_id,
        websocket_session,
        retry_index,
        text_address,
        presence,
    )
    written[] = writer.written
    if not ok:
        return 2
    return 0


comptime ROUTE_AFFINITY_LOG_ABI_VERSION: Int64 = 1
comptime ROUTE_AFFINITY_LOG_PREFIX: Int64 = 0
comptime ROUTE_AFFINITY_LOG_RECOMPUTE: Int64 = 1
comptime ROUTE_AFFINITY_LOG_RESULT: Int64 = 2
comptime ROUTE_AFFINITY_LOG_FOLLOWUP_OWNER: Int64 = 3
comptime ROUTE_AFFINITY_LOG_SESSION_OWNER: Int64 = 4

comptime CHAIN_LOG_ABI_VERSION: Int64 = 1
comptime CHAIN_LOG_RETRIED_OWNER: Int64 = 0
comptime CHAIN_LOG_DEAD_UPSTREAM: Int64 = 1


def runtime_log_validate_texts(
    address: UInt, count: Int64, expected: Int64
) -> Bool:
    if count != expected or address == 0:
        return False
    var values = Pointer[
        mut=False, ProdexRichStringView, ImmUntrackedOrigin
    ](unsafe_from_address=Int(address))
    for index in range(count):
        var value = values[unsafe_offset=index].copy()
        if not rich_view_valid(value, Int64(value.len)):
            return False
    return True


def runtime_log_put_bool(
    writer: Pointer[mut=True, PreviousResponseLogWriter, _], value: Bool
) -> Bool:
    return previous_response_log_put_literal(
        writer, StringSlice("true") if value else StringSlice("false")
    )


def route_affinity_log_put_prefix(
    writer: Pointer[mut=True, PreviousResponseLogWriter, _],
    request_id: UInt64,
    websocket_session: UInt64,
    presence: UInt64,
) -> Bool:
    if not (
        previous_response_log_put_literal(writer, StringSlice("request="))
        and previous_response_log_put_u64(writer, request_id)
    ):
        return False
    if presence & UInt64(1) != 0:
        return (
            previous_response_log_put_literal(
                writer, StringSlice(" websocket_session=")
            )
            and previous_response_log_put_u64(writer, websocket_session)
        )
    return previous_response_log_put_literal(
        writer, StringSlice(" transport=http")
    )


def route_affinity_log_render(
    writer: Pointer[mut=True, PreviousResponseLogWriter, _],
    operation: Int64,
    request_id: UInt64,
    websocket_session: UInt64,
    text_address: UInt,
    presence: UInt64,
) -> Bool:
    if not route_affinity_log_put_prefix(
        writer, request_id, websocket_session, presence
    ):
        return False
    if operation == ROUTE_AFFINITY_LOG_PREFIX:
        return True

    if operation == ROUTE_AFFINITY_LOG_RECOMPUTE:
        return (
            previous_response_log_put_literal(
                writer, StringSlice(" route_affinity_recompute reason=")
            )
            and previous_response_log_put_view(
                writer, previous_response_log_text(text_address, 0)
            )
            and previous_response_log_put_literal(
                writer, StringSlice(" previous_response_id_present=")
            )
            and runtime_log_put_bool(writer, presence & UInt64(2) != 0)
            and previous_response_log_put_literal(
                writer, StringSlice(" request_turn_state_present=")
            )
            and runtime_log_put_bool(writer, presence & UInt64(4) != 0)
            and previous_response_log_put_literal(
                writer, StringSlice(" request_session_id_present=")
            )
            and runtime_log_put_bool(writer, presence & UInt64(8) != 0)
            and previous_response_log_put_literal(
                writer, StringSlice(" explicit_session_id_present=")
            )
            and runtime_log_put_bool(writer, presence & UInt64(16) != 0)
        )

    if operation == ROUTE_AFFINITY_LOG_RESULT:
        if not (
            previous_response_log_put_literal(
                writer, StringSlice(" route_affinity_recompute_result reason=")
            )
            and previous_response_log_put_view(
                writer, previous_response_log_text(text_address, 0)
            )
            and previous_response_log_put_literal(
                writer, StringSlice(" previous_response_id_present=")
            )
            and runtime_log_put_bool(writer, presence & UInt64(2) != 0)
            and previous_response_log_put_literal(
                writer, StringSlice(" request_turn_state_present=")
            )
            and runtime_log_put_bool(writer, presence & UInt64(4) != 0)
            and previous_response_log_put_literal(
                writer, StringSlice(" request_session_id_present=")
            )
            and runtime_log_put_bool(writer, presence & UInt64(8) != 0)
            and previous_response_log_put_literal(
                writer, StringSlice(" explicit_session_id_present=")
            )
            and runtime_log_put_bool(writer, presence & UInt64(16) != 0)
        ):
            return False
        for index in range(Int64(5)):
            var label = StringSlice(" bound_session_profile=")
            if index == 1:
                label = StringSlice(" compact_followup_profile=")
            elif index == 2:
                label = StringSlice(" compact_session_profile=")
            elif index == 3:
                label = StringSlice(" session_profile=")
            elif index == 4:
                label = StringSlice(" pinned_profile=")
            if not (
                previous_response_log_put_literal(writer, label)
                and previous_response_log_put_view(
                    writer,
                    previous_response_log_text(text_address, index + 1),
                )
            ):
                return False
        return True

    if operation == ROUTE_AFFINITY_LOG_FOLLOWUP_OWNER:
        if presence & UInt64(32) == 0:
            writer[].written = 0
            return True
        return (
            previous_response_log_put_literal(
                writer, StringSlice(" compact_followup_owner profile=")
            )
            and previous_response_log_put_view(
                writer, previous_response_log_text(text_address, 6)
            )
            and previous_response_log_put_literal(
                writer, StringSlice(" source=")
            )
            and previous_response_log_put_view(
                writer, previous_response_log_text(text_address, 7)
            )
        )

    if presence & UInt64(64) == 0:
        writer[].written = 0
        return True
    return (
        previous_response_log_put_literal(
            writer, StringSlice(" compact_followup_owner profile=")
        )
        and previous_response_log_put_view(
            writer, previous_response_log_text(text_address, 8)
        )
        and previous_response_log_put_literal(
            writer, StringSlice(" source=session_id")
        )
    )


@export("prodex_mojo_route_affinity_log_render_v1")
def prodex_mojo_route_affinity_log_render_v1(
    abi_version: Int64,
    operation: Int64,
    request_id: UInt64,
    websocket_session: UInt64,
    text_address: UInt,
    text_count: Int64,
    presence: UInt64,
    output_address: UInt,
    output_capacity: Int64,
    written_address: UInt,
) abi("C") -> Int64:
    if abi_version != ROUTE_AFFINITY_LOG_ABI_VERSION:
        return 4
    if (
        operation < ROUTE_AFFINITY_LOG_PREFIX
        or operation > ROUTE_AFFINITY_LOG_SESSION_OWNER
        or presence > UInt64(127)
        or output_address == 0
        or output_capacity < 0
        or written_address == 0
        or not runtime_log_validate_texts(text_address, text_count, 9)
    ):
        return 1
    var output = Pointer[mut=True, UInt8, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    var written = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(written_address)
    )
    var writer = PreviousResponseLogWriter(output, output_capacity, 0)
    var ok = route_affinity_log_render(
        Pointer(to=writer),
        operation,
        request_id,
        websocket_session,
        text_address,
        presence,
    )
    written[] = writer.written
    return 0 if ok else 2


@export("prodex_mojo_route_affinity_owner_logs_v1")
def prodex_mojo_route_affinity_owner_logs_v1(
    abi_version: Int64,
    request_id: UInt64,
    websocket_session: UInt64,
    text_address: UInt,
    text_count: Int64,
    presence: UInt64,
    followup_output_address: UInt,
    output_capacity: Int64,
    followup_written_address: UInt,
    session_output_address: UInt,
    session_written_address: UInt,
) abi("C") -> Int64:
    if abi_version != ROUTE_AFFINITY_LOG_ABI_VERSION:
        return 4
    if (
        presence > UInt64(127)
        or followup_output_address == 0
        or session_output_address == 0
        or output_capacity < 0
        or followup_written_address == 0
        or session_written_address == 0
        or not runtime_log_validate_texts(text_address, text_count, 9)
    ):
        return 1
    var followup_output = Pointer[mut=True, UInt8, MutUntrackedOrigin](
        unsafe_from_address=Int(followup_output_address)
    )
    var followup_written = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(followup_written_address)
    )
    var followup_writer = PreviousResponseLogWriter(
        followup_output, output_capacity, 0
    )
    var followup_ok = route_affinity_log_render(
        Pointer(to=followup_writer),
        ROUTE_AFFINITY_LOG_FOLLOWUP_OWNER,
        request_id,
        websocket_session,
        text_address,
        presence,
    )
    followup_written[] = followup_writer.written

    var session_output = Pointer[mut=True, UInt8, MutUntrackedOrigin](
        unsafe_from_address=Int(session_output_address)
    )
    var session_written = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(session_written_address)
    )
    var session_writer = PreviousResponseLogWriter(
        session_output, output_capacity, 0
    )
    var session_ok = route_affinity_log_render(
        Pointer(to=session_writer),
        ROUTE_AFFINITY_LOG_SESSION_OWNER,
        request_id,
        websocket_session,
        text_address,
        presence,
    )
    session_written[] = session_writer.written
    return 0 if followup_ok and session_ok else 2


def chain_log_put_optional(
    writer: Pointer[mut=True, PreviousResponseLogWriter, _],
    text_address: UInt,
    index: Int64,
    present: Bool,
) -> Bool:
    if not present:
        return previous_response_log_put_byte(writer, UInt8(45))
    return previous_response_log_put_view(
        writer, previous_response_log_text(text_address, index)
    )


def chain_log_render(
    writer: Pointer[mut=True, PreviousResponseLogWriter, _],
    operation: Int64,
    request_id: UInt64,
    websocket_session: UInt64,
    text_address: UInt,
    presence: UInt64,
) -> Bool:
    if not (
        previous_response_log_put_literal(writer, StringSlice("request="))
        and previous_response_log_put_u64(writer, request_id)
        and previous_response_log_put_literal(writer, StringSlice(" transport="))
        and previous_response_log_put_view(
            writer, previous_response_log_text(text_address, 0)
        )
        and previous_response_log_put_literal(writer, StringSlice(" route="))
        and previous_response_log_put_view(
            writer, previous_response_log_text(text_address, 1)
        )
        and previous_response_log_put_literal(
            writer, StringSlice(" websocket_session=")
        )
    ):
        return False
    if presence & UInt64(1) != 0:
        if not previous_response_log_put_u64(writer, websocket_session):
            return False
    elif not previous_response_log_put_byte(writer, UInt8(45)):
        return False

    if operation == CHAIN_LOG_RETRIED_OWNER:
        return (
            previous_response_log_put_literal(
                writer, StringSlice(" chain_retried_owner profile=")
            )
            and previous_response_log_put_view(
                writer, previous_response_log_text(text_address, 2)
            )
            and previous_response_log_put_literal(
                writer, StringSlice(" previous_response_id=")
            )
            and chain_log_put_optional(
                writer, text_address, 3, presence & UInt64(2) != 0
            )
            and previous_response_log_put_literal(
                writer, StringSlice(" delay_ms=")
            )
            and previous_response_log_put_view(
                writer, previous_response_log_text(text_address, 6)
            )
            and previous_response_log_put_literal(
                writer, StringSlice(" reason=")
            )
            and previous_response_log_put_view(
                writer, previous_response_log_text(text_address, 4)
            )
            and previous_response_log_put_literal(
                writer, StringSlice(" via=")
            )
            and chain_log_put_optional(
                writer, text_address, 5, presence & UInt64(4) != 0
            )
        )
    return (
        previous_response_log_put_literal(
            writer, StringSlice(" chain_dead_upstream_confirmed profile=")
        )
        and previous_response_log_put_view(
            writer, previous_response_log_text(text_address, 2)
        )
        and previous_response_log_put_literal(
            writer, StringSlice(" previous_response_id=")
        )
        and chain_log_put_optional(
            writer, text_address, 3, presence & UInt64(2) != 0
        )
        and previous_response_log_put_literal(
            writer, StringSlice(" reason=")
        )
        and previous_response_log_put_view(
            writer, previous_response_log_text(text_address, 4)
        )
        and previous_response_log_put_literal(
            writer, StringSlice(" via=")
        )
        and chain_log_put_optional(
            writer, text_address, 5, presence & UInt64(4) != 0
        )
        and previous_response_log_put_literal(
            writer, StringSlice(" event=")
        )
        and chain_log_put_optional(
            writer, text_address, 6, presence & UInt64(8) != 0
        )
    )


@export("prodex_mojo_chain_log_render_v1")
def prodex_mojo_chain_log_render_v1(
    abi_version: Int64,
    operation: Int64,
    request_id: UInt64,
    websocket_session: UInt64,
    text_address: UInt,
    text_count: Int64,
    presence: UInt64,
    output_address: UInt,
    output_capacity: Int64,
    written_address: UInt,
) abi("C") -> Int64:
    if abi_version != CHAIN_LOG_ABI_VERSION:
        return 4
    if (
        operation < CHAIN_LOG_RETRIED_OWNER
        or operation > CHAIN_LOG_DEAD_UPSTREAM
        or presence > UInt64(15)
        or output_address == 0
        or output_capacity < 0
        or written_address == 0
        or not runtime_log_validate_texts(text_address, text_count, 7)
    ):
        return 1
    var output = Pointer[mut=True, UInt8, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    var written = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(written_address)
    )
    var writer = PreviousResponseLogWriter(output, output_capacity, 0)
    var ok = chain_log_render(
        Pointer(to=writer),
        operation,
        request_id,
        websocket_session,
        text_address,
        presence,
    )
    written[] = writer.written
    return 0 if ok else 2


comptime LOG_TUI_ABI_VERSION: Int64 = 1


def log_tui_flag_valid(value: Int64) -> Bool:
    return value == 0 or value == 1


# Terminal width measurements originate in the Rust rendering host. The
# compiled owner decides which header/quota segments fit and how much
# remaining width can be used, including saturating right-alignment gaps.
comptime LOG_TUI_HEADER_OP_OUTER: Int64 = 0
comptime LOG_TUI_HEADER_OP_QUOTA: Int64 = 1
comptime LOG_TUI_HEADER_OP_GAP: Int64 = 2


@export("prodex_mojo_log_tui_header_layout_v1")
def prodex_mojo_log_tui_header_layout_v1(
    abi_version: Int64,
    operation: Int64,
    width: UInt64,
    first_width: UInt64,
    second_width: UInt64,
    present: Int64,
    output_address: UInt,
) abi("C") -> Int64:
    if abi_version != LOG_TUI_ABI_VERSION:
        return 4
    if (
        output_address == 0
        or operation < LOG_TUI_HEADER_OP_OUTER
        or operation > LOG_TUI_HEADER_OP_GAP
        or not log_tui_flag_valid(present)
        or (operation == LOG_TUI_HEADER_OP_GAP and present != 0)
        or (operation == LOG_TUI_HEADER_OP_QUOTA and present == 0 and second_width != 0)
    ):
        return 1
    var output = Pointer[mut=True, UInt64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    var mode: UInt64 = 0
    var width0: UInt64 = 0
    var width1: UInt64 = 0
    var width2: UInt64 = 0
    if operation == LOG_TUI_HEADER_OP_OUTER:
        var inner: UInt64 = 0
        if width > 2:
            inner = width - 2
        width0 = inner
        if inner <= second_width:
            mode = 0 # render a clipped throughput cell
        else:
            var remaining = inner - second_width
            var left_width: UInt64 = 0
            if remaining > 2:
                left_width = remaining - 2
            width1 = left_width
            if first_width > left_width:
                mode = 3 # clip title to the left width
            else:
                mode = 1 # full title, no profile detail
                if left_width > first_width and left_width - first_width > 2:
                    width2 = left_width - first_width - 2
                    if present == 1:
                        mode = 2 # full title and fitting detail
    elif operation == LOG_TUI_HEADER_OP_QUOTA:
        if width == 0:
            mode = 0 # empty cell
        elif present == 0:
            mode = 1 # middle-ellipsize the profile alone
        elif second_width <= width and first_width <= width - second_width:
            mode = 2 # full profile and quota suffix
        elif second_width <= width and width - second_width >= 3:
            mode = 3 # middle-ellipsize profile to the spare width
            width0 = width - second_width
        else:
            mode = 1 # suffix does not fit atomically
    else:
        var inner: UInt64 = 0
        if width > 2:
            inner = width - 2
        if second_width <= inner and first_width <= inner - second_width:
            width0 = inner - second_width - first_width
        # mode=0, width0=required separating whitespace
    output[unsafe_offset=0] = mode
    output[unsafe_offset=1] = width0
    output[unsafe_offset=2] = width1
    output[unsafe_offset=3] = width2
    return 0


# Secure upstream request logging limits. Rust still owns Serde decoding,
# secret redaction and transport logging; Mojo alone decides which original
# JSON string values fit the shared byte budget and exactly where a capped
# UTF-8/log byte prefix ends.
comptime UPSTREAM_PAYLOAD_LOG_BOUNDS_ABI: Int64 = 1
comptime UPSTREAM_PAYLOAD_LOG_MAX_STRINGS: Int64 = 1_048_576


@export("prodex_mojo_upstream_payload_string_budget_v1")
def prodex_mojo_upstream_payload_string_budget_v1(
    abi_version: Int64,
    lengths_address: UInt, count: Int64, budget: UInt64,
    flags_address: UInt, flags_capacity: Int64,
    remaining_address: UInt,
) abi("C") -> Int64:
    if abi_version != UPSTREAM_PAYLOAD_LOG_BOUNDS_ABI:
        return 4
    if (
        count < 0 or count > UPSTREAM_PAYLOAD_LOG_MAX_STRINGS
        or (count > 0 and (lengths_address == 0 or lengths_address % 8 != 0))
        or flags_address == 0 or flags_address % 8 != 0
        or flags_capacity < count
        or remaining_address == 0 or remaining_address % 8 != 0
    ):
        return 1
    var lengths = Pointer[mut=False, UInt64, ImmUntrackedOrigin](
        unsafe_from_address=Int(lengths_address)
    )
    var flags = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(flags_address)
    )
    var remaining = budget
    for index in range(count):
        var length = lengths[unsafe_offset=index]
        if length > remaining:
            flags[unsafe_offset=index] = 1
        else:
            flags[unsafe_offset=index] = 0
            remaining -= length
    Pointer[mut=True, UInt64, MutUntrackedOrigin](
        unsafe_from_address=Int(remaining_address)
    )[] = remaining
    return 0


@export("prodex_mojo_upstream_payload_truncate_v1")
def prodex_mojo_upstream_payload_truncate_v1(
    abi_version: Int64,
    payload_address: UInt, payload_length: Int64, max_bytes: Int64,
    result_address: UInt,
) abi("C") -> Int64:
    if abi_version != UPSTREAM_PAYLOAD_LOG_BOUNDS_ABI:
        return 4
    if (
        payload_length < 0 or max_bytes < 0
        or (payload_length > 0 and payload_address == 0)
        or result_address == 0 or result_address % 8 != 0
    ):
        return 1
    var kept = payload_length
    var truncated = False
    if payload_length > max_bytes:
        truncated = True
        kept = max_bytes
        var ptr = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
            unsafe_from_address=Int(payload_address)
        )
        # Preserve historical fallback: when the capped prefix is not
        # valid UTF-8, keep the bytes through the last ASCII byte.
        if not rich_utf8_valid(ptr, max_bytes):
            kept = 0
            for index in range(max_bytes):
                if ptr[unsafe_offset=index] < 0x80:
                    kept = index + 1
    var result = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(result_address)
    )
    result[unsafe_offset=0] = kept
    result[unsafe_offset=1] = Int64(truncated)
    return 0


# Upstream binary-path display policy picks the FIRST PRESENT metadata key,
# even when that key's value becomes empty after Unicode whitespace trim.
# The host maps seven known field names to 7 owned UTF-8 views and only
# materializes the selected span. This path never touches local filesystem.
comptime UPSTREAM_BINARY_PATH_ABI_VERSION: Int64 = 1
comptime UPSTREAM_BINARY_PATH_FIELD_COUNT: Int64 = 7
comptime UPSTREAM_BINARY_PATH_MAX_VALUE_BYTES: Int64 = 1_048_576


@export("prodex_mojo_upstream_binary_path_plan_v1")
def prodex_mojo_upstream_binary_path_plan_v1(
    abi_version: Int64,
    field_views_address: UInt,
    field_count: Int64,
    output_address: UInt,
) abi("C") -> Int64:
    if abi_version != UPSTREAM_BINARY_PATH_ABI_VERSION:
        return 4
    if (
        field_count != UPSTREAM_BINARY_PATH_FIELD_COUNT
        or field_views_address == 0 or field_views_address % 8 != 0
        or output_address == 0 or output_address % 8 != 0
    ):
        return 1
    # Every entry is (borrowed pointer, byte length, present flag).
    var fields = Pointer[mut=False, UInt64, ImmUntrackedOrigin](
        unsafe_from_address=Int(field_views_address)
    )
    for index in range(UPSTREAM_BINARY_PATH_FIELD_COUNT):
        var presence = fields[unsafe_offset=index * 3 + 2]
        var address = fields[unsafe_offset=index * 3]
        var length = fields[unsafe_offset=index * 3 + 1]
        if presence == 0:
            if address != 0 or length != 0:
                return 1
            continue
        if (
            presence != 1 or length > UInt64(UPSTREAM_BINARY_PATH_MAX_VALUE_BYTES)
            or not rich_view_valid(
                ProdexRichStringView(UInt(address), UInt(length)),
                UPSTREAM_BINARY_PATH_MAX_VALUE_BYTES
            )
        ):
            return 1

    var chosen: Int64 = -1
    var start: Int64 = -1
    var end: Int64 = -1
    for index in range(UPSTREAM_BINARY_PATH_FIELD_COUNT):
        if fields[unsafe_offset=index * 3 + 2] == 1:
            var value = ProdexRichStringView(
                UInt(fields[unsafe_offset=index * 3]),
                UInt(fields[unsafe_offset=index * 3 + 1]),
            )
            var bounds = rich_trim_bounds(value)
            if bounds[1] > bounds[0]:
                chosen = index
                start = bounds[0]
                end = bounds[1]
            # An empty higher-priority field stops the scan. Do not use a
            # lower-priority path, preserving the old first-present contract.
            break
    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    output[unsafe_offset=0] = chosen
    output[unsafe_offset=1] = start
    output[unsafe_offset=2] = end
    return 0
