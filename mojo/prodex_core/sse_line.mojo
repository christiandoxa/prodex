
from std.memory import Pointer
from rich_text import rich_view_valid
from rich_types import ProdexRichStringView

comptime SSE_LINE_BLANK: Int64 = 0
comptime SSE_LINE_IGNORE: Int64 = 1
comptime SSE_LINE_DATA: Int64 = 2


# Identify newline boundaries in a bounded chunk of streaming SSE bytes.
# Rust owns transport I/O and buffered line data, but no longer scans bytes
# for LF or duplicates its chunk framing in separate inspection paths.
comptime SSE_CHUNK_MAX_BOUNDARIES: Int64 = 256

@export("prodex_runtime_sse_chunk_line_offsets_v1")
def prodex_runtime_sse_chunk_line_offsets_v1(
    abi_version: Int64,
    input_address: UInt,
    input_length: Int64,
    offsets_address: UInt,
    offsets_capacity: Int64,
    result_address: UInt,
) abi("C") -> Int64:
    if abi_version != 1:
        return 4
    if (
        input_length < 0
        or (input_length > 0 and input_address == 0)
        or offsets_address == 0
        or result_address == 0
        or offsets_capacity < 1
        or offsets_capacity > SSE_CHUNK_MAX_BOUNDARIES
    ):
        return 1
    var source = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
        unsafe_from_address=Int(input_address)
    )
    var offsets = Pointer[mut=True, UInt64, MutUntrackedOrigin](
        unsafe_from_address=Int(offsets_address)
    )
    var result = Pointer[mut=True, UInt64, MutUntrackedOrigin](
        unsafe_from_address=Int(result_address)
    )
    var cursor: Int64 = 0
    var count: Int64 = 0
    while cursor < input_length:
        if source[unsafe_offset=cursor] == 10:
            offsets[unsafe_offset=count] = UInt64(cursor)
            count += 1
            cursor += 1
            if count == offsets_capacity:
                break
        else:
            cursor += 1
    result[unsafe_offset=0] = UInt64(cursor)
    result[unsafe_offset=1] = UInt64(count)
    return 0


# SSE data payload assembly is a Mojo-owned wire operation: join data:
# line bodies using LF and remove repeated leading UTF-8 BOM sequences.
# The host owns String data and serde_json decoding of the resulting bytes.
@export("prodex_runtime_sse_payload_join_v1")
def prodex_runtime_sse_payload_join_v1(
    abi_version: Int64,
    views_address: UInt,
    line_count: Int64,
    output_address: UInt,
    output_capacity: Int64,
    written_address: UInt,
) abi("C") -> Int64:
    if abi_version != 1:
        return 4
    if (
        line_count < 1
        or views_address == 0
        or output_address == 0
        or written_address == 0
        or output_capacity < 0
    ):
        return 1
    var views = Pointer[mut=False, UInt64, ImmUntrackedOrigin](
        unsafe_from_address=Int(views_address)
    )
    var first_address = views[unsafe_offset=0]
    var first_length = views[unsafe_offset=1]
    if first_length > UInt64(9223372036854775807):
        return 1
    if first_length > 0 and first_address == 0:
        return 1
    var first_skip: Int64 = 0
    if first_length >= 3:
        var first = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
            unsafe_from_address=Int(first_address)
        )
        while first_skip + 3 <= Int64(first_length):
            if (
                first[unsafe_offset=first_skip] != 239
                or first[unsafe_offset=first_skip + 1] != 187
                or first[unsafe_offset=first_skip + 2] != 191
            ):
                break
            first_skip += 3

    # Check all lengths and required capacity before touching caller output.
    var required: Int64 = 0
    for index in range(line_count):
        var address = views[unsafe_offset=index * 2]
        var length = views[unsafe_offset=index * 2 + 1]
        if length > UInt64(9223372036854775807):
            return 1
        if length > 0 and address == 0:
            return 1
        var portion = Int64(length)
        if index == 0:
            portion -= first_skip
        else:
            if portion == 9223372036854775807:
                return 1
            portion += 1
        if portion > output_capacity - required:
            return 3
        required += portion

    var output = Pointer[mut=True, UInt8, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    var written = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(written_address)
    )
    var cursor: Int64 = 0
    for index in range(line_count):
        if index > 0:
            output[unsafe_offset=cursor] = 10
            cursor += 1
        var address = views[unsafe_offset=index * 2]
        var length = Int64(views[unsafe_offset=index * 2 + 1])
        if length > 0:
            var source = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
                unsafe_from_address=Int(address)
            )
            var offset: Int64 = first_skip if index == 0 else 0
            while offset < length:
                output[unsafe_offset=cursor] = source[unsafe_offset=offset]
                cursor += 1
                offset += 1
    written[] = cursor
    return 0


@export("prodex_runtime_sse_line_plan_v1")
def prodex_runtime_sse_line_plan_v1(
    address: UInt,
    length: Int64,
    output_address: UInt,
) abi("C") -> Int64:
    if length < 0 or output_address == 0 or (length > 0 and address == 0):
        return 1

    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    var ptr = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
        unsafe_from_address=Int(address)
    )
    var end = length
    while end > 0 and (
        ptr[unsafe_offset=end - 1] == 13 or ptr[unsafe_offset=end - 1] == 10
    ):
        end -= 1

    output[unsafe_offset=0] = SSE_LINE_IGNORE
    output[unsafe_offset=1] = end
    output[unsafe_offset=2] = end

    if end == 0:
        output[unsafe_offset=0] = SSE_LINE_BLANK
        return 0
    if ptr[unsafe_offset=0] == 58:
        return 0

    var separator: Int64 = -1
    for index in range(end):
        if ptr[unsafe_offset=index] == 58:
            separator = index
            break

    var field_end = end if separator < 0 else separator
    if field_end != 4:
        return 0
    if (
        ptr[unsafe_offset=0] != 100
        or ptr[unsafe_offset=1] != 97
        or ptr[unsafe_offset=2] != 116
        or ptr[unsafe_offset=3] != 97
    ):
        return 0

    var value_start = end
    if separator >= 0:
        value_start = separator + 1
        if value_start < end and ptr[unsafe_offset=value_start] == 32:
            value_start += 1
    output[unsafe_offset=0] = SSE_LINE_DATA
    output[unsafe_offset=1] = value_start
    output[unsafe_offset=2] = end
    return 0


# Response-ID collection from inspection events. The host retains all
# String allocations; compiled Mojo owns lexicographic byte ordering and
# deduplication, replacing Rust's former BTreeSet policy.
comptime SSE_RESPONSE_ID_ORDER_ABI: Int64 = 1
comptime SSE_RESPONSE_ID_ORDER_MAX: Int64 = 1_048_576


def sse_response_id_less(
    views: Pointer[mut=False, UInt64, _], left: Int64, right: Int64,
) -> Bool:
    var a_offset = left * 2
    var b_offset = right * 2
    var a_size = Int64(views[unsafe_offset=a_offset + 1])
    var b_size = Int64(views[unsafe_offset=b_offset + 1])
    var common = min(a_size, b_size)
    var a = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
        unsafe_from_address=Int(views[unsafe_offset=a_offset])
    )
    var b = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
        unsafe_from_address=Int(views[unsafe_offset=b_offset])
    )
    for i in range(common):
        var lhs = a[unsafe_offset=i]
        var rhs = b[unsafe_offset=i]
        if lhs != rhs:
            return lhs < rhs
    if a_size != b_size:
        return a_size < b_size
    return left < right


def sse_response_id_equal(
    views: Pointer[mut=False, UInt64, _], left: Int64, right: Int64,
) -> Bool:
    var a_offset = left * 2
    var b_offset = right * 2
    var a_size = Int64(views[unsafe_offset=a_offset + 1])
    var b_size = Int64(views[unsafe_offset=b_offset + 1])
    if a_size != b_size:
        return False
    if a_size == 0:
        return True
    var a = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
        unsafe_from_address=Int(views[unsafe_offset=a_offset])
    )
    var b = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
        unsafe_from_address=Int(views[unsafe_offset=b_offset])
    )
    for index in range(a_size):
        if a[unsafe_offset=index] != b[unsafe_offset=index]:
            return False
    return True


def sse_response_id_heap_down(
    views: Pointer[mut=False, UInt64, _],
    indices: Pointer[mut=True, Int64, _],
    start: Int64, count: Int64,
):
    var root = start
    while root * 2 + 1 < count:
        var child = root * 2 + 1
        var swap = root
        if sse_response_id_less(
            views, indices[unsafe_offset=swap], indices[unsafe_offset=child],
        ):
            swap = child
        if child + 1 < count and sse_response_id_less(
            views, indices[unsafe_offset=swap], indices[unsafe_offset=child + 1],
        ):
            swap = child + 1
        if swap == root:
            return
        var saved = indices[unsafe_offset=root]
        indices[unsafe_offset=root] = indices[unsafe_offset=swap]
        indices[unsafe_offset=swap] = saved
        root = swap


@export("prodex_runtime_sse_response_id_order_v1")
def prodex_runtime_sse_response_id_order_v1(
    abi_version: Int64,
    views_address: UInt, view_count: Int64,
    indices_address: UInt, indices_capacity: Int64,
    written_address: UInt,
) abi("C") -> Int64:
    if abi_version != SSE_RESPONSE_ID_ORDER_ABI:
        return 4
    if (
        view_count < 0 or view_count > SSE_RESPONSE_ID_ORDER_MAX
        or (view_count > 0 and (views_address == 0 or views_address % 8 != 0))
        or indices_address == 0 or indices_address % 8 != 0
        or indices_capacity < view_count
        or written_address == 0 or written_address % 8 != 0
    ):
        return 1
    var views = Pointer[mut=False, UInt64, ImmUntrackedOrigin](
        unsafe_from_address=Int(views_address)
    )
    # Validate each borrowed UTF-8 slice before publishing any indices.
    for index in range(view_count):
        var address = views[unsafe_offset=index * 2]
        var length = views[unsafe_offset=index * 2 + 1]
        if length > UInt64(9223372036854775807):
            return 1
        if length > 0 and address == 0:
            return 1
        if not rich_view_valid(
            ProdexRichStringView(UInt(address), UInt(length)),
            0x7FFFFFFFFFFFFFFF,
        ):
            return 1
    var indices = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(indices_address)
    )
    for index in range(view_count):
        indices[unsafe_offset=index] = index
    var start = view_count // 2
    while start > 0:
        start -= 1
        sse_response_id_heap_down(views, indices, start, view_count)
    var end = view_count
    while end > 1:
        end -= 1
        var saved = indices[unsafe_offset=0]
        indices[unsafe_offset=0] = indices[unsafe_offset=end]
        indices[unsafe_offset=end] = saved
        sse_response_id_heap_down(views, indices, 0, end)
    var unique: Int64 = 0
    for index in range(view_count):
        var next_index = indices[unsafe_offset=index]
        if unique == 0 or not sse_response_id_equal(
            views, indices[unsafe_offset=unique - 1], next_index,
        ):
            indices[unsafe_offset=unique] = next_index
            unique += 1
    Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(written_address)
    )[] = unique
    return 0
