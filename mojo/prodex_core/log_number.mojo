# Shared checked number parsing and completed-rate computation for log policies.
from std.memory import Pointer


def log_parse_u64_text(
    address: UInt64,
    length: UInt64,
) -> Tuple[Bool, UInt64]:
    if length == 0 or length > UInt64(0x7FFF_FFFF_FFFF_FFFF) or address == 0:
        return (False, UInt64(0))
    var source = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
        unsafe_from_address=Int(address)
    )
    var index: UInt64 = 0
    if source[unsafe_offset=0] == 43:
        index = 1
        if index == length:
            return (False, UInt64(0))
    var value: UInt64 = 0
    while index < length:
        var byte = source[unsafe_offset=Int(index)]
        if byte < 48 or byte > 57:
            return (False, UInt64(0))
        var digit = UInt64(byte - 48)
        if value > (UInt64(0xFFFFFFFFFFFFFFFF) - digit) // 10:
            return (False, UInt64(0))
        value = value * 10 + digit
        index += 1
    return (True, value)


def log_completed_rate(output_tokens: UInt64, generation_ms: UInt64) -> Tuple[Bool, Float64]:
    if output_tokens == 0 or generation_ms == 0:
        return (False, Float64(0))
    return (True, Float64(output_tokens) * 1000.0 / Float64(generation_ms))
