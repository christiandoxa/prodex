from std.memory import Pointer
from json_sink import JsonSink, js_byte, js_view

from rich_text import rich_view_ptr, rich_view_valid
from rich_types import ProdexRichStringView

comptime SHARED_ATTACHMENT_ABI_VERSION: Int64 = 1
comptime SHARED_ATTACHMENT_OK: Int64 = 0
comptime SHARED_ATTACHMENT_INVALID: Int64 = 1
comptime SHARED_ATTACHMENT_ABI: Int64 = 4
comptime SHARED_ATTACHMENT_MAX_BYTES: Int64 = 67_108_864

def shared_bytes_match(
    source: Pointer[mut=False, UInt8, _],
    start: Int64,
    end: Int64,
    literal: StringSlice,
) -> Bool:
    var length = Int64(literal.byte_length())
    if start < 0 or length < 0 or start + length > end:
        return False
    var expected = literal.unsafe_ptr()
    for index in range(length):
        if source[unsafe_offset=start + index] != expected[unsafe_offset=index]:
            return False
    return True


def shared_find(
    view: ProdexRichStringView,
    literal: StringSlice,
    start: Int64,
) -> Int64:
    var length = Int64(literal.byte_length())
    var end = Int64(view.len)
    if start < 0 or start > end or length > end - start:
        return -1
    var source = rich_view_ptr(view)
    for index in range(start, end - length + 1):
        if shared_bytes_match(source, index, end, literal):
            return index
    return -1


def shared_image_prefix_start(
    view: ProdexRichStringView, escaped: Bool
) -> Int64:
    var source = rich_view_ptr(view)
    var length = Int64(view.len)
    var pattern_length: Int64 = 7 if escaped else 6
    if length < pattern_length:
        return -1
    for start in range(length - pattern_length + 1):
        if (
            source[unsafe_offset=start] == 112
            and source[unsafe_offset=start + 1] == 97
            and source[unsafe_offset=start + 2] == 116
            and source[unsafe_offset=start + 3] == 104
            and source[unsafe_offset=start + 4] == 61
        ):
            if escaped:
                if (
                    source[unsafe_offset=start + 5] == 92
                    and source[unsafe_offset=start + 6] == 34
                ):
                    return start
            elif source[unsafe_offset=start + 5] == 34:
                return start
    return -1


def shared_image_tag_range(
    view: ProdexRichStringView,
) -> Tuple[Bool, Int64, Int64]:
    var source = rich_view_ptr(view)
    var prefix_start = shared_image_prefix_start(view, True)
    var escaped = prefix_start >= 0
    var prefix_length: Int64 = 7
    if not escaped:
        prefix_start = shared_image_prefix_start(view, False)
        if prefix_start < 0:
            return (False, Int64(0), Int64(0))
        prefix_length = 6

    var path_start = prefix_start + prefix_length
    var path_end = path_start
    if escaped:
        while path_end + 1 < Int64(view.len):
            if source[unsafe_offset=path_end] == 92 and source[unsafe_offset=path_end + 1] == 34:
                return (True, path_start, path_end)
            path_end += 1
    else:
        while path_end < Int64(view.len):
            if source[unsafe_offset=path_end] == 34:
                return (True, path_start, path_end)
            path_end += 1
    return (False, Int64(0), Int64(0))


def shared_image_tag_paths(
    view: ProdexRichStringView, rewrite_paths: Bool, output_address: UInt,
) -> Int64:
    var cursor: Int64 = 0
    var count: Int64 = 0
    var output = Pointer[mut=True, UInt64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    while cursor < Int64(view.len):
        var tag_start = shared_find(view, StringSlice("<image "), cursor)
        if tag_start < 0:
            break
        var tag_end = shared_find(view, StringSlice(">"), tag_start)
        if tag_end < 0:
            break
        var tag = ProdexRichStringView(
            view.ptr + UInt(tag_start), UInt(tag_end - tag_start)
        )
        var path = shared_image_tag_range(tag)
        cursor = tag_end
        if path[0]:
            var path_start = tag_start + path[1]
            var path_end = tag_start + path[2]
            if output_address != 0:
                output[unsafe_offset=count * 2] = UInt64(path_start)
                output[unsafe_offset=count * 2 + 1] = UInt64(path_end)
            count += 1
            if rewrite_paths:
                cursor = path_end
    return count


# Count before writing so insufficient caller capacity never exposes a partial plan.
@export("prodex_shared_image_tag_paths_v1")
def prodex_shared_image_tag_paths_v1(
    abi_version: Int64,
    mode: Int64,
    input_address: UInt,
    input_length: Int64,
    output_address: UInt,
    output_capacity: Int64,
    required_address: UInt,
) abi("C") -> Int64:
    if abi_version != SHARED_ATTACHMENT_ABI_VERSION:
        return SHARED_ATTACHMENT_ABI
    if (
        (mode != 0 and mode != 1)
        or input_length < 0 or input_length > SHARED_ATTACHMENT_MAX_BYTES
        or (input_length > 0 and input_address == 0)
        or output_capacity < 0
        or (output_capacity > 0 and output_address == 0)
        or output_address % 8 != 0
        or required_address == 0 or required_address % 8 != 0
    ):
        return SHARED_ATTACHMENT_INVALID
    var view = ProdexRichStringView(input_address, UInt(input_length))
    if not rich_view_valid(view, SHARED_ATTACHMENT_MAX_BYTES):
        return SHARED_ATTACHMENT_INVALID
    var count = shared_image_tag_paths(view, mode == 1, 0)
    Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(required_address)
    )[] = count
    if count > output_capacity:
        return 3
    _ = shared_image_tag_paths(view, mode == 1, output_address)
    return SHARED_ATTACHMENT_OK


def shared_session_path_escape_width(view: ProdexRichStringView) -> Int64:
    var source = rich_view_ptr(view)
    var width = Int64(view.len) + 1
    var run: Int64 = 0
    for index in range(Int64(view.len)):
        if source[unsafe_offset=index] == 92:
            run += 1
        elif run > 0:
            width = min(width, run)
            run = 0
    if run > 0:
        width = min(width, run)
    return Int64(1) if width > Int64(view.len) else width


def shared_emit_session_path(
    sink: Pointer[mut=True, JsonSink, _], mode: Int64,
    value: ProdexRichStringView, width: Int64,
):
    if width <= 1:
        js_view(sink, value)
        return
    var source = rich_view_ptr(value)
    var cursor: Int64 = 0
    while cursor < Int64(value.len):
        var start = cursor
        while cursor < Int64(value.len) and source[unsafe_offset=cursor] != 92:
            cursor += 1
        js_view(sink, ProdexRichStringView(value.ptr + UInt(start), UInt(cursor - start)))
        start = cursor
        while cursor < Int64(value.len) and source[unsafe_offset=cursor] == 92:
            cursor += 1
        var run = cursor - start
        # Both input lengths are bounded to 64 MiB, so this product fits Int64.
        var count = (run + width - 1) // width if mode == 0 else run * width
        if sink[].measuring:
            sink[].written += count
        else:
            for _ in range(count):
                js_byte(sink, 92)


@export("prodex_shared_session_path_codec_v1")
def prodex_shared_session_path_codec_v1(
    abi_version: Int64, mode: Int64,
    value_address: UInt, value_length: Int64,
    template_address: UInt, template_length: Int64,
    measuring: Int64, output_address: UInt, capacity: Int64, metadata_address: UInt,
) abi("C") -> Int64:
    if abi_version != SHARED_ATTACHMENT_ABI_VERSION:
        return SHARED_ATTACHMENT_ABI
    if (
        mode < 0 or mode > 1 or value_length < 0 or template_length < 0
        or measuring < 0 or measuring > 1 or capacity < 0
        or metadata_address == 0 or metadata_address % 8 != 0
        or (measuring == 1 and (output_address != 0 or capacity != 0))
        or (measuring == 0 and output_address == 0)
    ):
        return SHARED_ATTACHMENT_INVALID
    var value = ProdexRichStringView(value_address, UInt(value_length))
    var template = ProdexRichStringView(template_address, UInt(template_length))
    if (
        not rich_view_valid(value, SHARED_ATTACHMENT_MAX_BYTES)
        or not rich_view_valid(template, SHARED_ATTACHMENT_MAX_BYTES)
    ):
        return SHARED_ATTACHMENT_INVALID
    var width = shared_session_path_escape_width(value if mode == 0 else template)
    var output = Pointer[mut=True, UInt8, MutUntrackedOrigin](unsafe_from_address=Int(output_address))
    var sink = JsonSink(output, capacity, 0, True, False)
    shared_emit_session_path(Pointer(to=sink), mode, value, width)
    if sink.failed:
        return 3
    var required = sink.written
    if measuring == 0:
        if capacity < required:
            return 3
        sink = JsonSink(output, capacity, 0, False, False)
        shared_emit_session_path(Pointer(to=sink), mode, value, width)
        if sink.failed or sink.written != required:
            return 3
    var metadata = Pointer[mut=True, Int64, MutUntrackedOrigin](unsafe_from_address=Int(metadata_address))
    metadata[unsafe_offset=0] = 1
    metadata[unsafe_offset=1] = required
    return SHARED_ATTACHMENT_OK
