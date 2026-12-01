from std.memory import Pointer

comptime MAX_TOKEN_BYTES: Int64 = 1024 * 1024

def byte_at(address: UInt, index: Int64) -> UInt8:
    return Pointer[mut=False, UInt8, ImmUntrackedOrigin](unsafe_from_address=Int(address))[unsafe_offset=index]

def trim_punctuation_byte(value: UInt8) -> Bool:
    return value == 34 or value == 39 or value == 96 or value == 58 or value == 59 or value == 46 or value == 44 or value == 33 or value == 63 or value == 40 or value == 91 or value == 123 or value == 60 or value == 41 or value == 93 or value == 125 or value == 62

def trim_bounds(address: UInt, length: Int64) -> Tuple[Int64, Int64]:
    var start: Int64 = 0
    var end = length
    while start < end and trim_punctuation_byte(byte_at(address, start)):
        start += 1
    while end > start and trim_punctuation_byte(byte_at(address, end - 1)):
        end -= 1
    return (start, end)

def literal_at[literal: StaticString](address: UInt, start: Int64, end: Int64) -> Bool:
    var n = Int64(literal.byte_length())
    if start < 0 or start + n > end:
        return False
    var wanted = literal.unsafe_ptr()
    for i in range(n):
        if byte_at(address, start + i) != wanted[unsafe_offset=i]:
            return False
    return True

def body_marker_present(address: UInt, length: Int64) -> Bool:
    if length <= 0:
        return False
    for start in range(length):
        if literal_at["psc:"](address, start, length) or literal_at["psc2:"](address, start, length) or literal_at["prodex-artifact:"](address, start, length):
            return True
    return False

def ascii_hex(value: UInt8) -> Bool:
    return value >= 48 and value <= 57 or value >= 65 and value <= 70 or value >= 97 and value <= 102

def ascii_digit(value: UInt8) -> Bool:
    return value >= 48 and value <= 57

def alias_end(address: UInt, start: Int64, end: Int64) -> Int64:
    if start >= end or byte_at(address, start) != 64:
        return -1
    var cursor = start + 1
    while cursor < end and ascii_digit(byte_at(address, cursor)):
        cursor += 1
    return cursor if cursor > start + 1 else -1

def canonical_reference_bounds(
    address: UInt, start: Int64, end: Int64
) -> Tuple[Int64, Int64, Int64]:
    var source_start = start
    var prefix_kind: Int64 = 0
    if literal_at["prodex-artifact:"](address, source_start, end):
        source_start += 16
    elif literal_at["psc2:"](address, source_start, end):
        source_start += 5
        prefix_kind = 4
    elif literal_at["psc:"](address, source_start, end):
        source_start += 4
        if literal_at["sc:"](address, source_start, end):
            prefix_kind = 1
        else:
            prefix_kind = 3

    if prefix_kind == 0:
        if literal_at["sc2:"](address, source_start, end):
            prefix_kind = 2
        elif literal_at["sc:"](address, source_start, end):
            prefix_kind = 1
        else:
            return (-1, -1, -1)

    var hex_start = source_start
    if prefix_kind == 1:
        hex_start += 3
    elif prefix_kind == 2:
        hex_start += 4

    var cursor = hex_start
    while cursor < end and ascii_hex(byte_at(address, cursor)):
        cursor += 1
    var required: Int64 = 64 if prefix_kind == 2 or prefix_kind == 4 else 16
    if cursor - hex_start != required:
        return (-1, -1, -1)
    return (prefix_kind, hex_start, cursor)

def write_literal[literal: StaticString](
    output: Pointer[mut=True, UInt8, _],
    capacity: Int64,
    written: Pointer[mut=True, Int64, _],
) -> Bool:
    var n = Int64(literal.byte_length())
    if written[] + n > capacity:
        return False
    var source = literal.unsafe_ptr()
    for i in range(n):
        output[unsafe_offset=written[] + i] = source[unsafe_offset=i]
    written[] += n
    return True

def write_range(
    address: UInt,
    start: Int64,
    end: Int64,
    output: Pointer[mut=True, UInt8, _],
    capacity: Int64,
    written: Pointer[mut=True, Int64, _],
) -> Bool:
    if start < 0 or end < start or written[] + end - start > capacity:
        return False
    for i in range(end - start):
        output[unsafe_offset=written[] + i] = byte_at(address, start + i)
    written[] += end - start
    return True

def write_canonical_id(
    address: UInt,
    prefix_kind: Int64,
    hex_start: Int64,
    hex_end: Int64,
    output: Pointer[mut=True, UInt8, _],
    capacity: Int64,
    written: Pointer[mut=True, Int64, _],
) -> Bool:
    if prefix_kind == 2 or prefix_kind == 4:
        if not write_literal["sc2:"](output, capacity, written):
            return False
    else:
        if not write_literal["sc:"](output, capacity, written):
            return False
    return write_range(address, hex_start, hex_end, output, capacity, written)

def parse_uint(address: UInt, start: Int64, end: Int64) -> Int64:
    if start >= end:
        return -1
    var value: Int64 = 0
    for i in range(start, end):
        var byte = byte_at(address, i)
        if not ascii_digit(byte):
            return -1
        var digit = Int64(byte) - 48
        if value > 0x7FFFFFFFFFFFFFFF // 10 or (
            value == 0x7FFFFFFFFFFFFFFF // 10 and digit > 7
        ):
            return -1
        value = value * 10 + digit
    return value

def alias_declaration_bounds(address: UInt, length: Int64) -> Tuple[Int64, Int64, Int64, Int64, Int64]:
    var bounds = trim_bounds(address, length)
    var start = bounds[0]
    var end = bounds[1]
    var equals: Int64 = -1
    for i in range(start, end):
        if byte_at(address, i) == 61:
            equals = i
            break
    if equals < 0 or alias_end(address, start, equals) != equals:
        return (-1, -1, -1, -1, -1)
    var ref_start = equals + 1
    var ref_end = end
    while ref_start < ref_end and trim_punctuation_byte(byte_at(address, ref_start)):
        ref_start += 1
    while ref_end > ref_start and trim_punctuation_byte(byte_at(address, ref_end - 1)):
        ref_end -= 1
    var reference = canonical_reference_bounds(address, ref_start, ref_end)
    if reference[0] < 0:
        return (-1, -1, -1, -1, -1)
    return (start, equals, reference[0], reference[1], reference[2])


def range_payload_start(address: UInt, start: Int64, end: Int64) -> Int64:
    if start >= end:
        return end
    var lead = byte_at(address, start)
    if lead != 35 and lead != 58 and lead != 63:
        return end
    var cursor = start + 1
    if literal_at["lines="](address, cursor, end):
        cursor += 6
    return cursor


def range_item(address: UInt, cursor: Int64, end: Int64) -> Tuple[Int64, Int64, Int64]:
    var segment_end = cursor
    while segment_end < end and byte_at(address, segment_end) != 44:
        segment_end += 1
    var first = cursor
    if first < segment_end and (byte_at(address, first) == 76 or byte_at(address, first) == 108):
        first += 1
    var dash: Int64 = -1
    for i in range(first, segment_end):
        if byte_at(address, i) == 45:
            dash = i
            break
    var left_end = dash if dash >= 0 else segment_end
    var right_start = dash + 1 if dash >= 0 else first
    if right_start < segment_end and (byte_at(address, right_start) == 76 or byte_at(address, right_start) == 108):
        right_start += 1
    return (parse_uint(address, first, left_end), parse_uint(address, right_start, segment_end), segment_end + 1)
