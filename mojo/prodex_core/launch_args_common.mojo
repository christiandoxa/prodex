from std.memory import Pointer

from rich_text import (
    rich_view_matches_literal,
    rich_view_prefix,
)
from rich_types import ProdexRichStringView

# Input text is borrowed only for this call. Native, non-UTF-8 OS arguments are
# represented by valid_utf8=0 and are returned by index without interpretation.
@fieldwise_init
struct LaunchArgView(Copyable, Movable):
    var address: UInt64
    var length: UInt64
    var valid_utf8: Int64

@fieldwise_init
struct LaunchArgPiece(Copyable, Movable):
    var kind: Int64
    var index: Int64
    var offset: Int64

comptime ARG_ORIGINAL: Int64 = 0
def launch_view(value: LaunchArgView) -> ProdexRichStringView:
    return ProdexRichStringView(UInt(value.address), UInt(value.length))


def launch_is[value: StaticString](arg: LaunchArgView) -> Bool:
    return arg.valid_utf8 == 1 and rich_view_matches_literal[value](launch_view(arg), False)


def launch_prefix[value: StaticString](arg: LaunchArgView) -> Bool:
    return arg.valid_utf8 == 1 and rich_view_prefix[value](launch_view(arg), False)


def launch_arg(arguments: UInt64, index: Int64) -> LaunchArgView:
    return Pointer[mut=False, LaunchArgView, MutUntrackedOrigin](
        unsafe_from_address=Int(arguments)
    )[unsafe_offset=index].copy()


def launch_rust_space(codepoint: Int64) -> Bool:
    # Rust str::trim uses Unicode White_Space, not Python's extra U+001C..1F.
    return (
        codepoint >= 9 and codepoint <= 13 or codepoint == 32
        or codepoint == 0x85 or codepoint == 0xA0 or codepoint == 0x1680
        or codepoint >= 0x2000 and codepoint <= 0x200A
        or codepoint == 0x2028 or codepoint == 0x2029 or codepoint == 0x202F
        or codepoint == 0x205F or codepoint == 0x3000
    )
