from std.collections import Array
from std.memory import Pointer

from json_view import (
    deepseek_json_byte,
    deepseek_json_fragment_valid,
    deepseek_json_object_member,
    deepseek_json_raw_equals,
    deepseek_json_skip_ws,
    deepseek_json_value_end,
)
from launch_args_common import launch_rust_space
from rich_types import ProdexRichStringView
from rich_text import (
    rich_codepoint,
    rich_codepoint_width,
    rich_view_ptr,
    rich_view_valid,
)

comptime SESSION_REPORT_ABI_VERSION: Int64 = 1
comptime SESSION_REPORT_OK: Int64 = 0
comptime SESSION_REPORT_INVALID: Int64 = 1

def session_raw_present(bounds: Array[Int64, 2]) -> Bool:
    return bounds[0] >= 0 and bounds[1] > bounds[0]


def session_raw_root(view: ProdexRichStringView) -> Array[Int64, 2]:
    var result = Array[Int64, 2](fill=-1)
    var start = deepseek_json_skip_ws(view, 0, Int64(view.len))
    var end = deepseek_json_value_end(view, start, Int64(view.len), 0)
    if (
        end < 0
        or deepseek_json_skip_ws(view, end, Int64(view.len)) != Int64(view.len)
        or start >= Int64(view.len)
        or deepseek_json_byte(view, start) != 123
    ):
        return result^
    result[0] = start
    result[1] = end
    return result^


def session_raw_object_field(
    view: ProdexRichStringView,
    object: Array[Int64, 2],
    name: StringSlice,
) -> Array[Int64, 2]:
    if not session_raw_present(object):
        return Array[Int64, 2](fill=-1)^
    var field = deepseek_json_object_member(
        view, object[0], object[1], name
    )
    if (
        not session_raw_present(field)
        or deepseek_json_byte(view, field[0]) != 123
    ):
        return Array[Int64, 2](fill=-1)^
    return field^


def session_json_hex(value: UInt8) -> Int64:
    if value >= 48 and value <= 57:
        return Int64(value - 48)
    if value >= 65 and value <= 70:
        return Int64(value - 65 + 10)
    if value >= 97 and value <= 102:
        return Int64(value - 97 + 10)
    return -1


def session_raw_string_nonblank(
    view: ProdexRichStringView,
    bounds: Array[Int64, 2],
) -> Bool:
    if (
        not session_raw_present(bounds)
        or deepseek_json_byte(view, bounds[0]) != 34
        or deepseek_json_byte(view, bounds[1] - 1) != 34
    ):
        return False
    var ptr = rich_view_ptr(view)
    var index = bounds[0] + 1
    var end = bounds[1] - 1
    while index < end:
        var value = ptr[unsafe_offset=index]
        var codepoint: Int64
        if value == 92:
            if index + 1 >= end:
                return False
            var escaped = ptr[unsafe_offset=index + 1]
            if escaped == 116:
                codepoint = 9
                index += 2
            elif escaped == 110:
                codepoint = 10
                index += 2
            elif escaped == 114:
                codepoint = 13
                index += 2
            elif escaped == 102:
                codepoint = 12
                index += 2
            elif escaped == 98:
                codepoint = 8
                index += 2
            elif escaped == 117:
                if index + 5 >= end:
                    return False
                codepoint = 0
                for offset in range(2, 6):
                    var digit = session_json_hex(
                        ptr[unsafe_offset=index + Int64(offset)]
                    )
                    if digit < 0:
                        return False
                    codepoint = codepoint * 16 + digit
                index += 6
            elif escaped == 34 or escaped == 92 or escaped == 47:
                codepoint = Int64(escaped)
                index += 2
            else:
                return False
        else:
            var width = rich_codepoint_width(value)
            if index + width > end:
                return False
            codepoint = rich_codepoint(ptr, index, width)
            index += width
        if not launch_rust_space(codepoint):
            return True
    return False


def session_raw_string_token(
    view: ProdexRichStringView,
    bounds: Array[Int64, 2],
) -> Bool:
    return (
        session_raw_present(bounds)
        and deepseek_json_byte(view, bounds[0]) == 34
        and deepseek_json_byte(view, bounds[1] - 1) == 34
    )


def session_raw_string_equals_literal(
    view: ProdexRichStringView,
    bounds: Array[Int64, 2],
    literal: StringSlice,
) -> Bool:
    if not session_raw_string_token(view, bounds):
        return False
    var source = rich_view_ptr(view)
    var expected = literal.unsafe_ptr()
    var expected_length = Int64(literal.byte_length())
    var expected_index: Int64 = 0
    var index = bounds[0] + 1
    var end = bounds[1] - 1
    while index < end:
        if expected_index >= expected_length:
            return False
        var value = source[unsafe_offset=index]
        var decoded: Int64
        if value == 92:
            if index + 1 >= end:
                return False
            var escaped = source[unsafe_offset=index + 1]
            if escaped == 117:
                if index + 5 >= end:
                    return False
                decoded = 0
                for offset in range(2, 6):
                    var digit = session_json_hex(
                        source[unsafe_offset=index + Int64(offset)]
                    )
                    if digit < 0:
                        return False
                    decoded = decoded * 16 + digit
                index += 6
                if decoded >= 55296 and decoded <= 57343:
                    return False
            else:
                if escaped == 34 or escaped == 92 or escaped == 47:
                    decoded = Int64(escaped)
                elif escaped == 98:
                    decoded = 8
                elif escaped == 102:
                    decoded = 12
                elif escaped == 110:
                    decoded = 10
                elif escaped == 114:
                    decoded = 13
                elif escaped == 116:
                    decoded = 9
                else:
                    return False
                index += 2
        else:
            if value >= 128:
                return False
            decoded = Int64(value)
            index += 1
        if decoded != Int64(expected[unsafe_offset=expected_index]):
            return False
        expected_index += 1
    return expected_index == expected_length


def session_raw_string_field(
    view: ProdexRichStringView,
    object: Array[Int64, 2],
    name: StringSlice,
) -> Array[Int64, 2]:
    if not session_raw_present(object):
        return Array[Int64, 2](fill=-1)^
    var field = deepseek_json_object_member(
        view, object[0], object[1], name
    )
    if not session_raw_string_nonblank(view, field):
        return Array[Int64, 2](fill=-1)^
    return field^


def session_raw_nested_string5(
    view: ProdexRichStringView,
    object: Array[Int64, 2],
    first: StringSlice,
    second: StringSlice,
    third: StringSlice,
    fourth: StringSlice,
    name: StringSlice,
) -> Array[Int64, 2]:
    var one = session_raw_object_field(view, object, first)
    if not session_raw_present(one):
        return Array[Int64, 2](fill=-1)^
    var two = session_raw_object_field(view, one, second)
    if not session_raw_present(two):
        return Array[Int64, 2](fill=-1)^
    var three = session_raw_object_field(view, two, third)
    if not session_raw_present(three):
        return Array[Int64, 2](fill=-1)^
    var four = session_raw_object_field(view, three, fourth)
    if not session_raw_present(four):
        return Array[Int64, 2](fill=-1)^
    return session_raw_string_field(view, four, name)


def session_raw_write_span(
    output: Pointer[mut=True, Int64, _],
    offset: Int64,
    bounds: Array[Int64, 2],
):
    if session_raw_present(bounds):
        output[unsafe_offset=offset] = bounds[0]
        output[unsafe_offset=offset + 1] = bounds[1]


def session_digit(value: ProdexRichStringView, index: Int64) -> Int64:
    if index < 0 or index >= Int64(value.len):
        return -1
    var byte = rich_view_ptr(value)[unsafe_offset=index]
    return Int64(byte - UInt8(48)) if byte >= 48 and byte <= 57 else -1

def session_parse_i64(value: ProdexRichStringView) -> Tuple[Bool, Int64]:
    var length = Int64(value.len)
    if length == 0:
        return False, 0
    var ptr = rich_view_ptr(value)
    var index: Int64 = 0
    var negative = False
    if ptr[unsafe_offset=0] == 45 or ptr[unsafe_offset=0] == 43:
        negative = ptr[unsafe_offset=0] == 45
        index = 1
    if index == length:
        return False, 0

    var limit: UInt64 = 9223372036854775807
    if negative:
        limit = 9223372036854775808
    var magnitude: UInt64 = 0
    while index < length:
        var digit = session_digit(value, index)
        if digit < 0 or magnitude > (limit - UInt64(digit)) // 10:
            return False, 0
        magnitude = magnitude * 10 + UInt64(digit)
        index += 1
    if negative:
        if magnitude == 9223372036854775808:
            return True, -9223372036854775807 - 1
        return True, -Int64(magnitude)
    return True, Int64(magnitude)

def session_raw_numeric_field(
    view: ProdexRichStringView,
    object: Array[Int64, 2],
    name: StringSlice,
) -> Tuple[Bool, Int64]:
    if not session_raw_present(object):
        return False, 0
    var field = deepseek_json_object_member(
        view, object[0], object[1], name
    )
    if not session_raw_present(field):
        return False, 0
    var token = ProdexRichStringView(
        view.ptr + UInt(field[0]), UInt(field[1] - field[0])
    )
    return session_parse_i64(token)

def session_report_raw_metadata(
    view: ProdexRichStringView,
    root: Array[Int64, 2],
    output: Pointer[mut=True, Int64, _],
):
    var payload = session_raw_object_field(
        view, root, StringSlice("payload")
    )
    var metadata = session_raw_object_field(
        view, root, StringSlice("metadata")
    )
    var payload_metadata = session_raw_object_field(
        view, payload, StringSlice("metadata")
    )

    var type_token = deepseek_json_object_member(
        view, root[0], root[1], StringSlice("type")
    )
    var type_class: Int64 = 0
    if session_raw_string_token(view, type_token):
        if deepseek_json_raw_equals(
            view, type_token[0], type_token[1], StringSlice("session_meta")
        ):
            type_class = 1
        elif deepseek_json_raw_equals(
            view, type_token[0], type_token[1], StringSlice("turn_context")
        ):
            type_class = 2
        else:
            type_class = 3
    output[unsafe_offset=0] = type_class

    var resume = session_raw_string_field(
        view, payload, StringSlice("id")
    )
    if not session_raw_present(resume):
        resume = session_raw_string_field(
            view, payload, StringSlice("session_id")
        )
    if not session_raw_present(resume):
        resume = session_raw_string_field(
            view, root, StringSlice("id")
        )
    if not session_raw_present(resume):
        resume = session_raw_string_field(
            view, root, StringSlice("session_id")
        )
    session_raw_write_span(output, 1, resume)

    if type_class == 2:
        var model = session_raw_string_field(
            view, payload, StringSlice("model")
        )
        if not session_raw_present(model):
            model = session_raw_string_field(
                view, root, StringSlice("model")
            )
        session_raw_write_span(output, 3, model)

        var effort = session_raw_string_field(
            view, payload, StringSlice("effort")
        )
        if not session_raw_present(effort):
            effort = session_raw_string_field(
                view, payload, StringSlice("reasoning_effort")
            )
        if not session_raw_present(effort):
            effort = session_raw_string_field(
                view, root, StringSlice("effort")
            )
        if not session_raw_present(effort):
            effort = session_raw_string_field(
                view, root, StringSlice("reasoning_effort")
            )
        session_raw_write_span(output, 5, effort)

    var thread_name = session_raw_string_field(
        view, payload, StringSlice("thread_name")
    )
    if not session_raw_present(thread_name):
        thread_name = session_raw_string_field(
            view, payload, StringSlice("title")
        )
    if not session_raw_present(thread_name):
        thread_name = session_raw_string_field(
            view, payload_metadata, StringSlice("thread_name")
        )
    if not session_raw_present(thread_name):
        thread_name = session_raw_string_field(
            view, root, StringSlice("thread_name")
        )
    if not session_raw_present(thread_name):
        thread_name = session_raw_string_field(
            view, root, StringSlice("title")
        )
    if not session_raw_present(thread_name):
        thread_name = session_raw_string_field(
            view, metadata, StringSlice("thread_name")
        )
    session_raw_write_span(output, 7, thread_name)

    var cwd = session_raw_string_field(
        view, payload, StringSlice("cwd")
    )
    if not session_raw_present(cwd):
        cwd = session_raw_string_field(
            view, payload_metadata, StringSlice("cwd")
        )
    if not session_raw_present(cwd):
        cwd = session_raw_string_field(
            view, payload, StringSlice("workdir")
        )
    if not session_raw_present(cwd):
        cwd = session_raw_string_field(
            view, root, StringSlice("cwd")
        )
    if not session_raw_present(cwd):
        cwd = session_raw_string_field(
            view, metadata, StringSlice("cwd")
        )
    if not session_raw_present(cwd):
        cwd = session_raw_string_field(
            view, root, StringSlice("workdir")
        )
    session_raw_write_span(output, 9, cwd)

    var updated = session_raw_string_field(
        view, root, StringSlice("updated_at")
    )
    if not session_raw_present(updated):
        updated = session_raw_string_field(
            view, root, StringSlice("timestamp")
        )
    if not session_raw_present(updated):
        updated = session_raw_string_field(
            view, payload, StringSlice("updated_at")
        )
    if not session_raw_present(updated):
        updated = session_raw_string_field(
            view, payload, StringSlice("timestamp")
        )
    session_raw_write_span(output, 11, updated)

    var parent = session_raw_nested_string5(
        view,
        root,
        StringSlice("payload"),
        StringSlice("source"),
        StringSlice("subagent"),
        StringSlice("thread_spawn"),
        StringSlice("parent_thread_id"),
    )
    if not session_raw_present(parent):
        var source = session_raw_object_field(
            view, root, StringSlice("source")
        )
        var subagent = session_raw_object_field(
            view, source, StringSlice("subagent")
        )
        var spawn = session_raw_object_field(
            view, subagent, StringSlice("thread_spawn")
        )
        parent = session_raw_string_field(
            view, spawn, StringSlice("parent_thread_id")
        )
    if not session_raw_present(parent):
        parent = session_raw_string_field(
            view, payload, StringSlice("parent_thread_id")
        )
    if not session_raw_present(parent):
        parent = session_raw_string_field(
            view, root, StringSlice("parent_thread_id")
        )
    session_raw_write_span(output, 13, parent)

    var provider = session_raw_string_field(
        view, payload, StringSlice("model_provider")
    )
    if not session_raw_present(provider):
        provider = session_raw_string_field(
            view, payload_metadata, StringSlice("model_provider")
        )
    if not session_raw_present(provider):
        provider = session_raw_string_field(
            view, root, StringSlice("model_provider")
        )
    if not session_raw_present(provider):
        provider = session_raw_string_field(
            view, metadata, StringSlice("model_provider")
        )
    session_raw_write_span(output, 15, provider)


@export("prodex_session_report_update_json_v2")
def prodex_session_report_update_json_v2(
    abi_version: Int64,
    raw_address: UInt,
    raw_length: Int64,
    output_address: UInt,
) abi("C") -> Int64:
    if (
        abi_version != 2
        or raw_length <= 0
        or raw_address == 0
        or output_address == 0
    ):
        return SESSION_REPORT_INVALID

    var view = ProdexRichStringView(raw_address, UInt(raw_length))
    if (
        not rich_view_valid(view, 0x7FFFFFFFFFFFFFFF)
        or not deepseek_json_fragment_valid(view)
    ):
        return SESSION_REPORT_INVALID
    var root = session_raw_root(view)
    if not session_raw_present(root):
        return SESSION_REPORT_INVALID

    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    for index in range(28):
        output[unsafe_offset=index] = -1
    output[unsafe_offset=0] = 0
    output[unsafe_offset=19] = 0
    output[unsafe_offset=20] = 0

    session_report_raw_metadata(view, root, output)

    if (
        (output[unsafe_offset=0] == 0 or output[unsafe_offset=0] == 1)
        and output[unsafe_offset=1] >= 0
    ):
        output[unsafe_offset=17] = output[unsafe_offset=1]
        output[unsafe_offset=18] = output[unsafe_offset=2]

    if output[unsafe_offset=11] < 0:
        var payload = session_raw_object_field(
            view, root, StringSlice("payload")
        )
        var parsed = session_raw_numeric_field(
            view, root, StringSlice("updated_at")
        )
        if not parsed[0]:
            parsed = session_raw_numeric_field(
                view, root, StringSlice("ts")
            )
        if not parsed[0]:
            parsed = session_raw_numeric_field(
                view, root, StringSlice("timestamp")
            )
        if not parsed[0]:
            parsed = session_raw_numeric_field(
                view, payload, StringSlice("updated_at")
            )
        if not parsed[0]:
            parsed = session_raw_numeric_field(
                view, payload, StringSlice("ts")
            )
        if not parsed[0]:
            parsed = session_raw_numeric_field(
                view, payload, StringSlice("timestamp")
            )
        if parsed[0]:
            output[unsafe_offset=19] = 1
            output[unsafe_offset=20] = parsed[1]
    session_meta_repair_fields(view, root, output)
    return SESSION_REPORT_OK


def session_meta_repair_fields(
    view: ProdexRichStringView,
    root: Array[Int64, 2],
    output: Pointer[mut=True, Int64, _],
):
    var payload = session_raw_object_field(
        view, root, StringSlice("payload")
    )
    var root_timestamp_token = deepseek_json_object_member(
        view, root[0], root[1], StringSlice("timestamp")
    )
    var root_type_token = deepseek_json_object_member(
        view, root[0], root[1], StringSlice("type")
    )
    var structural = (
        session_raw_string_token(view, root_timestamp_token)
        and session_raw_string_equals_literal(
            view, root_type_token, StringSlice("session_meta")
        )
        and session_raw_present(payload)
    )
    if structural:
        for name_index in range(5):
            var field = Array[Int64, 2](fill=-1)
            if name_index == 0:
                field = deepseek_json_object_member(
                    view, payload[0], payload[1], StringSlice("id")
                )
            elif name_index == 1:
                field = deepseek_json_object_member(
                    view, payload[0], payload[1], StringSlice("timestamp")
                )
            elif name_index == 2:
                field = deepseek_json_object_member(
                    view, payload[0], payload[1], StringSlice("cwd")
                )
            elif name_index == 3:
                field = deepseek_json_object_member(
                    view, payload[0], payload[1], StringSlice("originator")
                )
            else:
                field = deepseek_json_object_member(
                    view, payload[0], payload[1], StringSlice("cli_version")
                )
            if not session_raw_string_token(view, field):
                structural = False
                break
    output[unsafe_offset=21] = Int64(structural)

    var repair_timestamp = session_raw_string_field(
        view, root, StringSlice("timestamp")
    )
    if not session_raw_present(repair_timestamp):
        repair_timestamp = session_raw_string_field(
            view, payload, StringSlice("timestamp")
        )
    session_raw_write_span(output, 22, repair_timestamp)

    var repair_cwd = session_raw_string_field(
        view, payload, StringSlice("cwd")
    )
    if not session_raw_present(repair_cwd):
        repair_cwd = session_raw_string_field(
            view, root, StringSlice("cwd")
        )
    session_raw_write_span(output, 24, repair_cwd)

    var repair_provider = session_raw_string_field(
        view, payload, StringSlice("model_provider")
    )
    if not session_raw_present(repair_provider):
        repair_provider = session_raw_string_field(
            view, root, StringSlice("model_provider")
        )
    session_raw_write_span(output, 26, repair_provider)


@export("prodex_session_report_record_shape_v1")
def prodex_session_report_record_shape_v1(
    abi_version: Int64,
    raw_address: UInt,
    raw_length: Int64,
    output_address: UInt,
) abi("C") -> Int64:
    if (
        abi_version != SESSION_REPORT_ABI_VERSION
        or raw_length <= 0
        or raw_address == 0
        or output_address == 0
    ):
        return SESSION_REPORT_INVALID
    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    output[] = 0
    var view = ProdexRichStringView(raw_address, UInt(raw_length))
    if not rich_view_valid(view, 0x7FFFFFFFFFFFFFFF):
        return SESSION_REPORT_INVALID
    if not deepseek_json_fragment_valid(view):
        return SESSION_REPORT_OK
    var root = session_raw_root(view)
    if not session_raw_present(root):
        return SESSION_REPORT_OK
    var type_token = deepseek_json_object_member(
        view, root[0], root[1], StringSlice("type")
    )
    var payload = deepseek_json_object_member(
        view, root[0], root[1], StringSlice("payload")
    )
    if not session_raw_string_token(view, type_token) or not session_raw_present(payload):
        return SESSION_REPORT_OK
    if deepseek_json_raw_equals(
        view, type_token[0], type_token[1], StringSlice("event_msg")
    ) or deepseek_json_raw_equals(
        view, type_token[0], type_token[1], StringSlice("response_item")
    ):
        if deepseek_json_byte(view, payload[0]) != 123:
            return SESSION_REPORT_OK
        var payload_type = deepseek_json_object_member(
            view, payload[0], payload[1], StringSlice("type")
        )
        output[] = Int64(session_raw_string_token(view, payload_type))
        return SESSION_REPORT_OK
    if deepseek_json_raw_equals(
        view, type_token[0], type_token[1], StringSlice("session_meta")
    ) or deepseek_json_raw_equals(
        view, type_token[0], type_token[1], StringSlice("turn_context")
    ):
        output[] = Int64(deepseek_json_byte(view, payload[0]) == 123)
        return SESSION_REPORT_OK
    output[] = 1
    return SESSION_REPORT_OK
