from std.collections import Array

from std.memory import Pointer

from rich_text import (
    rich_trim_bounds,
    rich_view_matches_literal,
    rich_view_prefix,
    rich_view_ptr,
    rich_view_valid,
)
from rich_types import ProdexRichStringView

comptime SUPER_EXPOSE_ABI_VERSION: Int64 = 1
comptime SUPER_EXPOSE_MAX_NAME_BYTES: Int64 = 128

comptime SUPER_EXPOSE_TUNNEL_ID_BYTES: Int64 = 39
comptime SUPER_EXPOSE_TUNNEL_PREFIX_BYTES: Int64 = 7

def super_expose_tunnel_id_valid(view: ProdexRichStringView) -> Bool:
    if Int64(view.len) != SUPER_EXPOSE_TUNNEL_ID_BYTES or view.ptr == 0:
        return False
    var ptr = rich_view_ptr(view)
    var prefix = StringSlice("tunnel_").unsafe_ptr()
    for index in range(SUPER_EXPOSE_TUNNEL_PREFIX_BYTES):
        if ptr[unsafe_offset=index] != prefix[unsafe_offset=index]:
            return False
    for index in range(SUPER_EXPOSE_TUNNEL_PREFIX_BYTES, SUPER_EXPOSE_TUNNEL_ID_BYTES):
        var byte = ptr[unsafe_offset=index]
        var lowercase = byte >= 97 and byte <= 122
        var digit = byte >= 48 and byte <= 57
        if not lowercase and not digit:
            return False
    return True

@export("prodex_mojo_super_expose_tunnel_id_valid_v1")
def prodex_mojo_super_expose_tunnel_id_valid_v1(
    abi_version: Int64,
    value_address: UInt,
    value_length: Int64,
    output_address: UInt,
) abi("C") -> Int64:
    if abi_version != SUPER_EXPOSE_ABI_VERSION:
        return 4
    if (
        value_length < 0
        or value_length > SUPER_EXPOSE_MAX_NAME_BYTES
        or output_address == 0
        or (value_length > 0 and value_address == 0)
    ):
        return 1
    var value = ProdexRichStringView(value_address, UInt(value_length))
    if not rich_view_valid(value, value_length):
        return 2
    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    output[] = 1 if super_expose_tunnel_id_valid(value) else 0
    return 0



def super_expose_ascii_lower(byte: UInt8) -> UInt8:
    if byte >= 65 and byte <= 90:
        return byte + 32
    return byte


def super_expose_range_equals_ascii_ignore_case(
    view: ProdexRichStringView,
    start: Int64,
    end: Int64,
    literal: StringSlice,
) -> Bool:
    var n = Int64(literal.byte_length())
    if start < 0 or end < start or end - start != n:
        return False
    var ptr = rich_view_ptr(view)
    var wanted = literal.unsafe_ptr()
    for index in range(n):
        if super_expose_ascii_lower(ptr[unsafe_offset=start + index]) != (
            super_expose_ascii_lower(wanted[unsafe_offset=index])
        ):
            return False
    return True


def super_expose_unicode_trim_range(
    view: ProdexRichStringView,
    start: Int64,
    end: Int64,
) -> Array[Int64, 2]:
    var result = Array[Int64, 2](fill=0)
    if start < 0 or end < start or end > Int64(view.len):
        result[0] = start
        result[1] = start
        return result^
    var subview = ProdexRichStringView(
        UInt(Int(view.ptr) + Int(start)), UInt(end - start)
    )
    var bounds = rich_trim_bounds(subview)
    result[0] = start + bounds[0]
    result[1] = start + bounds[1]
    return result^


def super_expose_media_part_is_json(
    view: ProdexRichStringView,
    start: Int64,
    end: Int64,
) -> Bool:
    var semicolon = end
    var ptr = rich_view_ptr(view)
    for index in range(start, end):
        if ptr[unsafe_offset=index] == 59:
            semicolon = index
            break
    var bounds = super_expose_unicode_trim_range(view, start, semicolon)
    return super_expose_range_equals_ascii_ignore_case(
        view, bounds[0], bounds[1], StringSlice("application/json")
    )


@export("prodex_mojo_super_expose_media_header_v1")
def prodex_mojo_super_expose_media_header_v1(
    abi_version: Int64,
    kind: Int64,
    present: Int64,
    address: UInt,
    length: Int64,
    output_address: UInt,
) abi("C") -> Int64:
    if abi_version != SUPER_EXPOSE_ABI_VERSION:
        return 4
    if (
        kind < 0
        or kind > 1
        or (present != 0 and present != 1)
        or length < 0
        or output_address == 0
        or (present == 1 and length > 0 and address == 0)
    ):
        return 1
    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    if present == 0:
        output[] = 0
        return 0
    var value = ProdexRichStringView(address, UInt(length))
    if not rich_view_valid(value, length):
        return 2

    if kind == 0:
        output[] = Int64(
            super_expose_media_part_is_json(value, 0, length)
        )
        return 0

    var ptr = rich_view_ptr(value)
    var start: Int64 = 0
    while start <= length:
        var end = start
        while end < length and ptr[unsafe_offset=end] != 44:
            end += 1
        if super_expose_media_part_is_json(value, start, end):
            output[] = 1
            return 0
        if end >= length:
            break
        start = end + 1
    output[] = 0
    return 0


@export("prodex_mojo_super_expose_json_nesting_v1")
def prodex_mojo_super_expose_json_nesting_v1(
    abi_version: Int64,
    address: UInt,
    length: Int64,
    limit: Int64,
    output_address: UInt,
) abi("C") -> Int64:
    if abi_version != SUPER_EXPOSE_ABI_VERSION:
        return 4
    if (
        length < 0
        or length > 16 * 1024 * 1024
        or limit < 0
        or output_address == 0
        or (length > 0 and address == 0)
    ):
        return 1
    var ptr = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
        unsafe_from_address=Int(address)
    )
    var depth: Int64 = 0
    var escaped = False
    var in_string = False
    var valid = True
    for index in range(length):
        var byte = ptr[unsafe_offset=index]
        if in_string:
            if escaped:
                escaped = False
            elif byte == 92:
                escaped = True
            elif byte == 34:
                in_string = False
            continue
        if byte == 34:
            in_string = True
        elif byte == 123 or byte == 91:
            depth += 1
            if depth > limit:
                valid = False
                break
        elif byte == 125 or byte == 93:
            if depth <= 0:
                valid = False
                break
            depth -= 1
    if in_string or escaped or depth != 0:
        valid = False

    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    output[] = Int64(valid)
    return 0


# HTTP URL parsing stays at the Rust host boundary. The compiled Super Expose
# owner exclusively decides whether the parsed, normalized Origin is allowed.
comptime SUPER_EXPOSE_ORIGIN_ABI_VERSION: Int64 = 1
comptime SUPER_EXPOSE_ORIGIN_VALID_URL: Int64 = 1
comptime SUPER_EXPOSE_ORIGIN_USERNAME_EMPTY: Int64 = 2
comptime SUPER_EXPOSE_ORIGIN_NO_PASSWORD: Int64 = 4
comptime SUPER_EXPOSE_ORIGIN_NO_PORT: Int64 = 8
comptime SUPER_EXPOSE_ORIGIN_ROOT_PATH: Int64 = 16
comptime SUPER_EXPOSE_ORIGIN_NO_QUERY: Int64 = 32
comptime SUPER_EXPOSE_ORIGIN_NO_FRAGMENT: Int64 = 64
comptime SUPER_EXPOSE_ORIGIN_MAX_FLAGS: Int64 = 127


def super_expose_origin_host_equal_folded(
    actual: ProdexRichStringView,
    expected: ProdexRichStringView,
) -> Bool:
    if actual.len != expected.len:
        return False
    var actual_ptr = rich_view_ptr(actual)
    var expected_ptr = rich_view_ptr(expected)
    for index in range(Int64(actual.len)):
        var left = actual_ptr[unsafe_offset=index]
        var right = expected_ptr[unsafe_offset=index]
        if left >= 65 and left <= 90:
            left += 32
        if right >= 65 and right <= 90:
            right += 32
        if left != right:
            return False
    return True


def super_expose_origin_exact_local_http(
    host: ProdexRichStringView,
    origin: ProdexRichStringView,
) -> Bool:
    if (
        not rich_view_prefix["127.0.0.1:"](host, False)
        or origin.len != host.len + UInt(7)
        or not rich_view_prefix["http://"](origin, False)
    ):
        return False
    var origin_ptr = rich_view_ptr(origin)
    var host_ptr = rich_view_ptr(host)
    for index in range(Int64(host.len)):
        if origin_ptr[unsafe_offset=index + 7] != host_ptr[unsafe_offset=index]:
            return False
    return True


@export("prodex_mojo_super_expose_origin_allowed_v1")
def prodex_mojo_super_expose_origin_allowed_v1(
    abi_version: Int64,
    host_address: UInt,
    host_length: Int64,
    origin_present: Int64,
    origin_address: UInt,
    origin_length: Int64,
    scheme_address: UInt,
    scheme_length: Int64,
    parsed_host_address: UInt,
    parsed_host_length: Int64,
    parsed_flags: Int64,
    output_address: UInt,
) abi("C") -> Int64:
    if abi_version != SUPER_EXPOSE_ORIGIN_ABI_VERSION:
        return 4
    if (
        host_length < 0 or origin_length < 0 or scheme_length < 0
        or parsed_host_length < 0 or (origin_present != 0 and origin_present != 1)
        or parsed_flags < 0 or parsed_flags > SUPER_EXPOSE_ORIGIN_MAX_FLAGS
        or (host_length > 0 and host_address == 0)
        or (origin_length > 0 and origin_address == 0)
        or (scheme_length > 0 and scheme_address == 0)
        or (parsed_host_length > 0 and parsed_host_address == 0)
        or output_address == 0
    ):
        return 1
    var host = ProdexRichStringView(host_address, UInt(host_length))
    var origin = ProdexRichStringView(origin_address, UInt(origin_length))
    var scheme = ProdexRichStringView(scheme_address, UInt(scheme_length))
    var parsed_host = ProdexRichStringView(parsed_host_address, UInt(parsed_host_length))
    if (
        not rich_view_valid(host, 0x7FFFFFFFFFFFFFFF)
        or not rich_view_valid(origin, 0x7FFFFFFFFFFFFFFF)
        or not rich_view_valid(scheme, 0x7FFFFFFFFFFFFFFF)
        or not rich_view_valid(parsed_host, 0x7FFFFFFFFFFFFFFF)
    ):
        return 1
    var allowed = origin_present == 0
    if origin_present == 1:
        var trim = rich_trim_bounds(origin)
        if (
            trim[0] == 0 and trim[1] == origin_length
            and (parsed_flags & SUPER_EXPOSE_ORIGIN_VALID_URL) != 0
        ):
            var local_http = super_expose_origin_exact_local_http(host, origin)
            var trusted_https = (
                rich_view_matches_literal["https"](scheme, False)
                and parsed_host.len > 0
                and (parsed_flags & SUPER_EXPOSE_ORIGIN_NO_PORT) != 0
                and (
                    super_expose_origin_host_equal_folded(parsed_host, host)
                    or rich_view_matches_literal["chatgpt.com"](parsed_host, True)
                    or rich_view_matches_literal["chat.openai.com"](parsed_host, True)
                )
            )
            allowed = (
                (local_http or trusted_https)
                and (parsed_flags & SUPER_EXPOSE_ORIGIN_USERNAME_EMPTY) != 0
                and (parsed_flags & SUPER_EXPOSE_ORIGIN_NO_PASSWORD) != 0
                and (parsed_flags & SUPER_EXPOSE_ORIGIN_ROOT_PATH) != 0
                and (parsed_flags & SUPER_EXPOSE_ORIGIN_NO_QUERY) != 0
                and (parsed_flags & SUPER_EXPOSE_ORIGIN_NO_FRAGMENT) != 0
            )
    Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )[] = Int64(allowed)
    return 0
