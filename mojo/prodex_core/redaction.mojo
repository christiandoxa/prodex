from std.memory import Pointer


def reaction_ascii_lower(value: UInt8) -> UInt8:
    if value >= 65 and value <= 90:
        return value + 32
    return value


def reaction_ascii_alphanumeric(value: UInt8) -> Bool:
    return (
        value >= 48 and value <= 57
        or value >= 65 and value <= 90
        or value >= 97 and value <= 122
    )


def reaction_ascii_alphabetic(value: UInt8) -> Bool:
    return value >= 65 and value <= 90 or value >= 97 and value <= 122


def reaction_ascii_whitespace(value: UInt8) -> Bool:
    return value == 9 or value == 10 or value == 11 or value == 12 or value == 13 or value == 32


def reaction_writer_literal(
    output: Pointer[mut=True, UInt8, _],
    capacity: Int64,
    written: Pointer[mut=True, Int64, _],
    literal: StringSlice,
) -> Bool:
    var length = Int64(literal.byte_length())
    if written[] < 0 or length > capacity - written[]:
        return False
    var source = literal.unsafe_ptr()
    for index in range(length):
        output[unsafe_offset=written[]] = source[unsafe_offset=index]
        written[] += 1
    return True


def reaction_writer_range(
    source: Pointer[mut=False, UInt8, _],
    start: Int64,
    end: Int64,
    output: Pointer[mut=True, UInt8, _],
    capacity: Int64,
    written: Pointer[mut=True, Int64, _],
) -> Bool:
    if start < 0 or end < start or end - start > capacity - written[]:
        return False
    for index in range(start, end):
        output[unsafe_offset=written[]] = source[unsafe_offset=index]
        written[] += 1
    return True


def reaction_normalized_key_length(
    source: Pointer[mut=False, UInt8, _], length: Int64
) -> Int64:
    var count: Int64 = 0
    for index in range(length):
        if reaction_ascii_alphanumeric(source[unsafe_offset=index]):
            count += 1
    return count


def reaction_normalized_key_matches(
    source: Pointer[mut=False, UInt8, _],
    length: Int64,
    literal: StringSlice,
) -> Bool:
    if reaction_normalized_key_length(source, length) != Int64(literal.byte_length()):
        return False
    var target = literal.unsafe_ptr()
    var target_index: Int64 = 0
    for index in range(length):
        var value = source[unsafe_offset=index]
        if reaction_ascii_alphanumeric(value):
            if reaction_ascii_lower(value) != target[unsafe_offset=target_index]:
                return False
            target_index += 1
    return True


def reaction_normalized_key_suffix(
    source: Pointer[mut=False, UInt8, _],
    length: Int64,
    literal: StringSlice,
) -> Bool:
    var normalized_length = reaction_normalized_key_length(source, length)
    var target_length = Int64(literal.byte_length())
    if normalized_length < target_length:
        return False
    var skip = normalized_length - target_length
    var target = literal.unsafe_ptr()
    var normalized_index: Int64 = 0
    var target_index: Int64 = 0
    for index in range(length):
        var value = source[unsafe_offset=index]
        if reaction_ascii_alphanumeric(value):
            if normalized_index >= skip:
                if reaction_ascii_lower(value) != target[unsafe_offset=target_index]:
                    return False
                target_index += 1
            normalized_index += 1
    return target_index == target_length


def reaction_normalized_key_substring_matches(
    source: Pointer[mut=False, UInt8, _],
    length: Int64,
    normalized_start: Int64,
    literal: StringSlice,
) -> Bool:
    var target = literal.unsafe_ptr()
    var target_length = Int64(literal.byte_length())
    var normalized_index: Int64 = 0
    var target_index: Int64 = 0
    for index in range(length):
        var value = source[unsafe_offset=index]
        if reaction_ascii_alphanumeric(value):
            if normalized_index >= normalized_start and target_index < target_length:
                if reaction_ascii_lower(value) != target[unsafe_offset=target_index]:
                    return False
                target_index += 1
                if target_index == target_length:
                    return True
            normalized_index += 1
    return False


def reaction_normalized_key_contains(
    source: Pointer[mut=False, UInt8, _],
    length: Int64,
    literal: StringSlice,
) -> Bool:
    var normalized_length = reaction_normalized_key_length(source, length)
    var target_length = Int64(literal.byte_length())
    if target_length == 0:
        return True
    if normalized_length < target_length:
        return False
    for start in range(normalized_length - target_length + 1):
        if reaction_normalized_key_substring_matches(source, length, start, literal):
            return True
    return False


def reaction_key_sensitive_ptr(
    source: Pointer[mut=False, UInt8, _], length: Int64
) -> Bool:
    return (
        reaction_normalized_key_matches(source, length, StringSlice("authorization"))
        or reaction_normalized_key_matches(source, length, StringSlice("apikey"))
        or reaction_normalized_key_matches(source, length, StringSlice("xapikey"))
        or reaction_normalized_key_matches(source, length, StringSlice("authkey"))
        or reaction_normalized_key_matches(source, length, StringSlice("cookie"))
        or reaction_normalized_key_matches(source, length, StringSlice("setcookie"))
        or reaction_normalized_key_matches(source, length, StringSlice("token"))
        or reaction_normalized_key_matches(source, length, StringSlice("accesstoken"))
        or reaction_normalized_key_matches(source, length, StringSlice("refreshtoken"))
        or reaction_normalized_key_matches(source, length, StringSlice("idtoken"))
        or reaction_normalized_key_matches(source, length, StringSlice("secret"))
        or reaction_normalized_key_matches(source, length, StringSlice("password"))
        or reaction_normalized_key_matches(source, length, StringSlice("credential"))
        or reaction_normalized_key_matches(source, length, StringSlice("credentials"))
        or reaction_normalized_key_matches(source, length, StringSlice("email"))
        or reaction_normalized_key_matches(source, length, StringSlice("githublogin"))
        or reaction_normalized_key_matches(source, length, StringSlice("profilearn"))
        or reaction_normalized_key_matches(source, length, StringSlice("profilenameupstream"))
        or reaction_normalized_key_matches(source, length, StringSlice("starturl"))
        or reaction_normalized_key_matches(source, length, StringSlice("accountid"))
        or reaction_normalized_key_matches(source, length, StringSlice("chatgptaccountid"))
        or reaction_normalized_key_matches(source, length, StringSlice("proxyauthorization"))
        or reaction_normalized_key_suffix(source, length, StringSlice("token"))
        or reaction_normalized_key_contains(source, length, StringSlice("apikey"))
        or reaction_normalized_key_contains(source, length, StringSlice("privatekey"))
        or reaction_normalized_key_contains(source, length, StringSlice("secret"))
        or reaction_normalized_key_contains(source, length, StringSlice("password"))
        or reaction_normalized_key_contains(source, length, StringSlice("cookie"))
        or reaction_normalized_key_contains(source, length, StringSlice("credential"))
    )


def reaction_starts_with_ignore_ascii_case(
    source: Pointer[mut=False, UInt8, _],
    length: Int64,
    index: Int64,
    literal: StringSlice,
) -> Bool:
    var target_length = Int64(literal.byte_length())
    if index < 0 or target_length > length - index:
        return False
    var target = literal.unsafe_ptr()
    for offset in range(target_length):
        if reaction_ascii_lower(source[unsafe_offset=index + offset]) != reaction_ascii_lower(
            target[unsafe_offset=offset]
        ):
            return False
    return True


def reaction_skip_ascii_whitespace(
    source: Pointer[mut=False, UInt8, _], length: Int64, index: Int64
) -> Int64:
    var cursor = index
    while cursor < length and reaction_ascii_whitespace(source[unsafe_offset=cursor]):
        cursor += 1
    return cursor


def reaction_secret_token_end(
    source: Pointer[mut=False, UInt8, _], length: Int64, index: Int64
) -> Int64:
    var cursor = index
    while cursor < length:
        var value = source[unsafe_offset=cursor]
        if (
            reaction_ascii_whitespace(value)
            or value == 34
            or value == 39
            or value == 44
            or value == 125
            or value == 93
            or value == 41
            or value == 59
            or value == 38
        ):
            break
        cursor += 1
    return cursor
