from std.memory import Pointer
from index_order import index_order_sort

from rich_text import (
    rich_view_compare,
    rich_views_equal,
    rich_view_matches_literal,
    rich_view_valid,
)
from rich_types import ProdexRichStringView

comptime RUNTIME_OVERLAY_OK: Int64 = 0
comptime RUNTIME_OVERLAY_INVALID: Int64 = 1
comptime RUNTIME_OVERLAY_ABI: Int64 = 4

# Planned trusted workspace entries are serialized by Rust, but Mojo owns
# first-occurrence de-duplication, input order and the total projects cap.
# Records are [path pointer, UTF-8 byte len, serialized entry byte len].
comptime OVERLAY_TRUST_ENTRY_ABI_VERSION: Int64 = 1
comptime OVERLAY_TRUST_ENTRY_MAX_COUNT: Int64 = 65_536
comptime OVERLAY_TRUST_ENTRY_MAX_PATH_BYTES: Int64 = 1_048_576


def runtime_overlay_trust_path(
    records: Pointer[mut=False, UInt64, _], index: Int64
) -> ProdexRichStringView:
    return ProdexRichStringView(
        UInt(records[unsafe_offset=index * 3]),
        UInt(records[unsafe_offset=index * 3 + 1]),
    )


def runtime_overlay_trust_entry_compare(
    records_address: UInt, _width: Int64, left: Int64, right: Int64
) -> Int64:
    var records = Pointer[mut=False, UInt64, ImmUntrackedOrigin](
        unsafe_from_address=Int(records_address)
    )
    var comparison = rich_view_compare(
        runtime_overlay_trust_path(records, left),
        runtime_overlay_trust_path(records, right),
    )
    if comparison != 0:
        return comparison
    # Heap sort itself is not stable. Exact ties retain the earlier source.
    return Int64(-1) if left < right else Int64(1) if left > right else Int64(0)


@export("prodex_runtime_overlay_trust_entry_plan_v1")
def prodex_runtime_overlay_trust_entry_plan_v1(
    abi_version: Int64,
    records_address: UInt,
    count: Int64,
    max_encoded_bytes: UInt64,
    output_address: UInt,
    output_capacity: Int64,
    scratch_address: UInt,
    scratch_capacity: Int64,
    written_address: UInt,
) abi("C") -> Int64:
    if abi_version != OVERLAY_TRUST_ENTRY_ABI_VERSION:
        return RUNTIME_OVERLAY_ABI
    if (
        count < 0 or count > OVERLAY_TRUST_ENTRY_MAX_COUNT
        or output_capacity < count
        or scratch_capacity < count * 2
        or (count > 0 and (
            records_address == 0 or records_address % 8 != 0
            or output_address == 0 or output_address % 8 != 0
            or scratch_address == 0 or scratch_address % 8 != 0
        ))
        or written_address == 0 or written_address % 8 != 0
    ):
        return RUNTIME_OVERLAY_INVALID
    var records = Pointer[mut=False, UInt64, ImmUntrackedOrigin](
        unsafe_from_address=Int(records_address)
    )
    for index in range(count):
        var path = runtime_overlay_trust_path(records, index)
        if not rich_view_valid(path, OVERLAY_TRUST_ENTRY_MAX_PATH_BYTES):
            return RUNTIME_OVERLAY_INVALID

    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    var scratch = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(scratch_address)
    )
    var written = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(written_address)
    )
    for index in range(count):
        scratch[unsafe_offset=index] = index
        scratch[unsafe_offset=count + index] = 0
    if count > 1:
        index_order_sort[runtime_overlay_trust_entry_compare](
            records_address, 3, scratch, count
        )
    var previous: Int64 = -1
    for position in range(count):
        var index = scratch[unsafe_offset=position]
        if previous == -1 or not rich_views_equal(
            runtime_overlay_trust_path(records, previous),
            runtime_overlay_trust_path(records, index),
        ):
            scratch[unsafe_offset=count + index] = 1
        previous = index

    var selected_count: Int64 = 0
    var encoded_bytes = UInt128(11)  # len("projects={}") in UTF-8
    for index in range(count):
        if scratch[unsafe_offset=count + index] == 0:
            continue
        var separator = UInt128(1) if selected_count > 0 else UInt128(0)
        var length = UInt128(records[unsafe_offset=index * 3 + 2])
        var projected = encoded_bytes + separator + length
        # Preserve original behavior: first entry is retained unconditionally
        # even if the resulting projects assignment exceeds the target size.
        if selected_count > 0 and projected > UInt128(max_encoded_bytes):
            break
        output[unsafe_offset=selected_count] = index
        selected_count += 1
        encoded_bytes = projected
    written[unsafe_offset=0] = selected_count
    return RUNTIME_OVERLAY_OK

# Component-only lexical alias normalization. Rust's std::path owns
# platform-specific component acquisition, prefix representation and push.
# Kinds: 0 prefix, 1 root, 2 current, 3 normal, 4 parent.
comptime OVERLAY_LEXICAL_PATH_ABI_VERSION: Int64 = 1
comptime OVERLAY_LEXICAL_PATH_MAX_COMPONENTS: Int64 = 65_536


@export("prodex_runtime_overlay_lexical_path_v1")
def prodex_runtime_overlay_lexical_path_v1(
    abi_version: Int64,
    kinds_address: UInt,
    count: Int64,
    output_address: UInt,
    output_capacity: Int64,
    written_address: UInt,
) abi("C") -> Int64:
    if abi_version != OVERLAY_LEXICAL_PATH_ABI_VERSION:
        return RUNTIME_OVERLAY_ABI
    if (
        count < 0 or count > OVERLAY_LEXICAL_PATH_MAX_COMPONENTS
        or output_capacity < count
        or (count > 0 and (
            kinds_address == 0 or kinds_address % 8 != 0
            or output_address == 0 or output_address % 8 != 0
        ))
        or written_address == 0 or written_address % 8 != 0
    ):
        return RUNTIME_OVERLAY_INVALID
    var kinds = Pointer[mut=False, Int64, ImmUntrackedOrigin](
        unsafe_from_address=Int(kinds_address)
    )
    # All tags must be valid before any caller-owned output is mutated.
    for index in range(count):
        var kind = kinds[unsafe_offset=index]
        if kind < 0 or kind > 4:
            return RUNTIME_OVERLAY_INVALID
    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    var written = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(written_address)
    )
    var rooted = False
    var length: Int64 = 0
    for index in range(count):
        var kind = kinds[unsafe_offset=index]
        if kind == 0 or kind == 1:
            output[unsafe_offset=length] = index
            length += 1
            rooted = True
        elif kind == 2:
            continue
        elif kind == 3:
            output[unsafe_offset=length] = index
            length += 1
        else:
            var previous = kinds[unsafe_offset=output[unsafe_offset=length - 1]] if length > 0 else Int64(-1)
            if previous == 3:
                length -= 1
            elif not rooted and (length == 0 or previous == 4):
                output[unsafe_offset=length] = index
                length += 1
    written[unsafe_offset=0] = length
    return RUNTIME_OVERLAY_OK

# Hook-trust read-only JSON status classification. Rust owns app-server RPC,
# DOM parsing, key/hash validation and the eventual config write.
comptime OVERLAY_HOOK_TRUST_ABI_VERSION: Int64 = 1
comptime OVERLAY_HOOK_TRUST_MAX_COUNT: Int64 = 65_536
comptime OVERLAY_HOOK_TRUST_MAX_STATUS_BYTES: Int64 = 65_536


@export("prodex_runtime_overlay_hook_trust_policy_v1")
def prodex_runtime_overlay_hook_trust_policy_v1(
    abi_version: Int64,
    operation: Int64,
    statuses_address: UInt,
    count: Int64,
    output_address: UInt,
    output_capacity: Int64,
    written_address: UInt,
) abi("C") -> Int64:
    if abi_version != OVERLAY_HOOK_TRUST_ABI_VERSION:
        return RUNTIME_OVERLAY_ABI
    if (
        operation < 0 or operation > 1
        or count < 0 or count > OVERLAY_HOOK_TRUST_MAX_COUNT
        or (operation == 1 and count != 1)
        or output_capacity < count
        or (count > 0 and (
            statuses_address == 0 or statuses_address % 8 != 0
            or output_address == 0 or output_address % 8 != 0
        ))
        or written_address == 0 or written_address % 8 != 0
    ):
        return RUNTIME_OVERLAY_INVALID
    var statuses = Pointer[
        mut=False, ProdexRichStringView, ImmUntrackedOrigin
    ](unsafe_from_address=Int(statuses_address))
    for index in range(count):
        var status = statuses[unsafe_offset=index].copy()
        if not rich_view_valid(status, OVERLAY_HOOK_TRUST_MAX_STATUS_BYTES):
            return RUNTIME_OVERLAY_INVALID
    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    var written = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(written_address)
    )
    if operation == 1:
        var status = statuses[unsafe_offset=0].copy()
        output[unsafe_offset=0] = Int64(
            rich_view_matches_literal["ok"](status, False)
            or rich_view_matches_literal["okOverridden"](status, False)
        )
        written[unsafe_offset=0] = 1
        return RUNTIME_OVERLAY_OK

    var selected: Int64 = 0
    for index in range(count):
        var status = statuses[unsafe_offset=index].copy()
        if rich_view_matches_literal["untrusted"](status, False) or rich_view_matches_literal["modified"](status, False):
            output[unsafe_offset=selected] = index
            selected += 1
    written[unsafe_offset=0] = selected
    return RUNTIME_OVERLAY_OK
