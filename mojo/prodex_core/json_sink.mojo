# A capacity-measured writer: the first call counts bytes without a heap or
# output access; the second call writes into the exact Rust-owned allocation.
from std.memory import Pointer, unsafe_memcpy
from rich_types import ProdexRichStringView
from rich_text import rich_view_ptr
from parsed_json import ParsedJson, pj_literal

@fieldwise_init
struct JsonSink(Copyable):
    var output: Pointer[mut=True, UInt8, MutUntrackedOrigin]
    var capacity: Int64
    var written: Int64
    var measuring: Bool
    var failed: Bool


def js_byte(sink: Pointer[mut=True, JsonSink, _], value: UInt8):
    if sink[].failed:
        return
    if sink[].written == 0x7FFFFFFFFFFFFFFF:
        sink[].failed = True
        return
    if not sink[].measuring:
        if sink[].written >= sink[].capacity:
            sink[].failed = True
            return
        sink[].output[unsafe_offset=sink[].written] = value
    sink[].written += 1


def js_view(sink: Pointer[mut=True, JsonSink, _], view: ProdexRichStringView):
    if sink[].failed:
        return
    if view.len > UInt(0x7FFFFFFFFFFFFFFF) or Int64(view.len) > 0x7FFFFFFFFFFFFFFF - sink[].written:
        sink[].failed = True
        return
    var length = Int64(view.len)
    var start = sink[].written
    if not sink[].measuring:
        if length > sink[].capacity - start:
            sink[].failed = True
            return
        # All callers supply distinct input and output allocations.
        if length > 0:
            unsafe_memcpy(dest=sink[].output.unsafe_offset(Int(start)), src=rich_view_ptr(view), count=Int(length))
    sink[].written += length


def js_literal(sink: Pointer[mut=True, JsonSink, _], text: StringSlice):
    js_view(sink, ProdexRichStringView(UInt(Int(text.unsafe_ptr())), UInt(text.byte_length())))


def js_u64(sink: Pointer[mut=True, JsonSink, _], value: UInt64):
    if value == 0:
        js_byte(sink, 48)
        return
    var divisor: UInt64 = 1
    while value / divisor >= 10:
        divisor *= 10
    var remaining = value
    while divisor > 0:
        js_byte(sink, UInt8(remaining / divisor) + 48)
        remaining %= divisor
        divisor /= 10


def js_i64(sink: Pointer[mut=True, JsonSink, _], value: Int64):
    if value < 0:
        js_byte(sink, 45)
        js_u64(sink, UInt64(-(value + 1)) + 1)
    else:
        js_u64(sink, UInt64(value))


def js_u128(sink: Pointer[mut=True, JsonSink, _], value: UInt128):
    if value <= UInt128(18_446_744_073_709_551_615):
        js_u64(sink, UInt64(value))
        return
    js_u128(sink, value // UInt128(10))
    js_byte(sink, UInt8(value % UInt128(10)) + 48)


def js_escaped(sink: Pointer[mut=True, JsonSink, _], view: ProdexRichStringView):
    var ptr = rich_view_ptr(view)
    var run_start: Int64 = 0
    for index in range(Int64(view.len)):
        var byte = ptr[unsafe_offset=index]
        if byte != 34 and byte != 92 and byte >= 32:
            continue
        js_view(sink, ProdexRichStringView(view.ptr + UInt(run_start), UInt(index - run_start)))
        run_start = index + 1
        if byte == 34 or byte == 92:
            js_byte(sink, 92)
            js_byte(sink, byte)
        elif byte == 8:
            js_literal(sink, StringSlice("\\b"))
        elif byte == 9:
            js_literal(sink, StringSlice("\\t"))
        elif byte == 10:
            js_literal(sink, StringSlice("\\n"))
        elif byte == 12:
            js_literal(sink, StringSlice("\\f"))
        elif byte == 13:
            js_literal(sink, StringSlice("\\r"))
        else:
            js_literal(sink, StringSlice("\\u00"))
            var high = byte >> 4
            var low = byte & 15
            js_byte(sink, high + UInt8(48 if high < 10 else 87))
            js_byte(sink, low + UInt8(48 if low < 10 else 87))
    js_view(sink, ProdexRichStringView(view.ptr + UInt(run_start), view.len - UInt(run_start)))


def js_string(sink: Pointer[mut=True, JsonSink, _], view: ProdexRichStringView):
    js_byte(sink, 34)
    js_escaped(sink, view)
    js_byte(sink, 34)


def js_text_span(sink: Pointer[mut=True, JsonSink, _], tone: StringSlice, text: ProdexRichStringView):
    js_byte(sink, 91)
    js_string(sink, pj_literal(tone))
    js_byte(sink, 44)
    js_string(sink, text)
    js_byte(sink, 93)


def js_literal_span(sink: Pointer[mut=True, JsonSink, _], tone: StringSlice, text: StringSlice):
    js_text_span(sink, tone, pj_literal(text))


def js_raw_view(tree: ParsedJson, index: Int64) -> ProdexRichStringView:
    var node = tree.nodes[unsafe_offset=index].copy()
    return ProdexRichStringView(tree.raw.ptr + UInt(node.raw_start), UInt(node.raw_length))


def js_raw(sink: Pointer[mut=True, JsonSink, _], tree: ParsedJson, index: Int64):
    js_view(sink, js_raw_view(tree, index))
