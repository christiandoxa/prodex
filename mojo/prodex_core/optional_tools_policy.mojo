from std.memory import Pointer

from rich_text import (
    rich_trim_bounds, rich_view_ptr, rich_view_valid,
)
from rich_types import ProdexRichStringView

comptime OPTIONAL_TOOLS_POLICY_ABI_VERSION: Int64 = 1

def optional_tool_view(address: UInt, length: Int64) -> ProdexRichStringView:
    return ProdexRichStringView(address, UInt(length))


def optional_tool_views_equal(
    left: ProdexRichStringView, right: ProdexRichStringView
) -> Bool:
    if left.len != right.len:
        return False
    if left.len == 0:
        return True
    var left_ptr = rich_view_ptr(left)
    var right_ptr = rich_view_ptr(right)
    for index in range(Int64(left.len)):
        if left_ptr[unsafe_offset=index] != right_ptr[unsafe_offset=index]:
            return False
    return True


# Deterministic optional-tool config-shape preflight before any host mutation.
# Rust extracts TOML section kinds; only this owner decides selected section
# precedence and which wrong shape is a user-visible configuration error.
comptime OPTIONAL_TOOL_CONFIG_SHAPE_ABI_VERSION: Int64 = 1
comptime OPTIONAL_TOOL_CONFIG_SHAPE_FIELD_COUNT: Int64 = 8
comptime OPTIONAL_TOOL_CONFIG_PONYTAIL: Int64 = 1
comptime OPTIONAL_TOOL_CONFIG_MEMORY: Int64 = 2
comptime OPTIONAL_TOOL_CONFIG_PLAYWRIGHT: Int64 = 4


@export("prodex_optional_tool_config_shape_v1")
def prodex_optional_tool_config_shape_v1(
    abi_version: Int64,
    selected_mask: Int64,
    shape_address: UInt,
    shape_count: Int64,
    issue_address: UInt,
) abi("C") -> Int64:
    if abi_version != OPTIONAL_TOOL_CONFIG_SHAPE_ABI_VERSION:
        return 4
    if (
        selected_mask < 0 or selected_mask > 7
        or shape_address == 0
        or shape_count != OPTIONAL_TOOL_CONFIG_SHAPE_FIELD_COUNT
        or issue_address == 0
    ):
        return 1
    var shape = Pointer[mut=False, Int64, ImmUntrackedOrigin](
        unsafe_from_address=Int(shape_address)
    )
    # Zero is absent, one is a table, two is a present non-table. Validate
    # all bits prior to emitting any output, even when a section is unselected.
    for index in range(OPTIONAL_TOOL_CONFIG_SHAPE_FIELD_COUNT):
        var value = shape[unsafe_offset=index]
        if value < 0 or value > 2:
            return 1
    var issue: Int64 = 0
    if (selected_mask & OPTIONAL_TOOL_CONFIG_PONYTAIL) != 0:
        for index in range(5):
            if shape[unsafe_offset=index] == 2:
                issue = Int64(index + 1)
                break
    if (
        issue == 0
        and (selected_mask & (OPTIONAL_TOOL_CONFIG_MEMORY | OPTIONAL_TOOL_CONFIG_PLAYWRIGHT)) != 0
    ):
        if shape[unsafe_offset=5] == 2:
            issue = 6
        elif shape[unsafe_offset=5] == 1:
            if (
                (selected_mask & OPTIONAL_TOOL_CONFIG_MEMORY) != 0
                and shape[unsafe_offset=6] == 2
            ):
                issue = 7
            elif (
                (selected_mask & OPTIONAL_TOOL_CONFIG_PLAYWRIGHT) != 0
                and shape[unsafe_offset=7] == 2
            ):
                issue = 8
    Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(issue_address)
    )[] = issue
    return 0


# Required MCP config equality is a security gate, not an overwrite policy:
# inherited command and argument vectors must exactly match the managed
# command plan, with enabled absent/true only. Rust supplies TOML facts.
@export("prodex_optional_tool_required_mcp_contract_v1")
def prodex_optional_tool_required_mcp_contract_v1(
    abi_version: Int64,
    enabled_tag: Int64,
    actual_command_address: UInt,
    actual_command_length: Int64,
    expected_command_address: UInt,
    expected_command_length: Int64,
    actual_args_address: UInt,
    actual_args_count: Int64,
    expected_args_address: UInt,
    expected_args_count: Int64,
    output_address: UInt,
) abi("C") -> Int64:
    if abi_version != OPTIONAL_TOOLS_POLICY_ABI_VERSION:
        return 4
    if (
        enabled_tag < 0 or enabled_tag > 3
        or actual_command_length < -1 or expected_command_length < 0
        or actual_args_count < -1 or expected_args_count < 0
        or (actual_command_length > 0 and actual_command_address == 0)
        or (expected_command_length > 0 and expected_command_address == 0)
        or (actual_args_count > 0 and actual_args_address == 0)
        or (expected_args_count > 0 and expected_args_address == 0)
        or output_address == 0
    ):
        return 1
    var actual_command = optional_tool_view(
        actual_command_address,
        max(actual_command_length, Int64(0)),
    )
    var expected_command = optional_tool_view(
        expected_command_address,
        expected_command_length,
    )
    if (
        not rich_view_valid(actual_command, 0x7FFFFFFFFFFFFFFF)
        or not rich_view_valid(expected_command, 0x7FFFFFFFFFFFFFFF)
    ):
        return 1
    var actual_args = Pointer[
        mut=False, ProdexRichStringView, ImmUntrackedOrigin
    ](unsafe_from_address=Int(actual_args_address))
    var expected_args = Pointer[
        mut=False, ProdexRichStringView, ImmUntrackedOrigin
    ](unsafe_from_address=Int(expected_args_address))
    for index in range(actual_args_count):
        if not rich_view_valid(actual_args[unsafe_offset=index], 0x7FFFFFFFFFFFFFFF):
            return 1
    for index in range(expected_args_count):
        if not rich_view_valid(expected_args[unsafe_offset=index], 0x7FFFFFFFFFFFFFFF):
            return 1
    var issue: Int64 = 0
    if enabled_tag == 2:
        issue = 1
    elif enabled_tag == 3:
        issue = 2
    elif actual_command_length < 0 or actual_args_count != expected_args_count:
        issue = 3
    elif not optional_tool_views_equal(actual_command, expected_command):
        issue = 3
    else:
        for index in range(actual_args_count):
            if not optional_tool_views_equal(
                actual_args[unsafe_offset=index],
                expected_args[unsafe_offset=index],
            ):
                issue = 3
                break
    Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )[] = issue
    return 0

# AGENTS.md / override.md marked-block stripping. The byte-level UTF-8
# operation matches Rust's repeated find(begin), find(end after begin),
# replace_range(..., "") and final unmatched-end detection. Original text
# is cloned into caller-owned output, then edits are applied in place.
comptime OPTIONAL_TOOL_MARKED_BLOCK_ABI_VERSION: Int64 = 1
comptime OPTIONAL_TOOL_MARKED_BLOCK_MAX_BYTES: Int64 = 1_048_576


def optional_tool_marked_block_find(
    value: Pointer[mut=True, UInt8, MutUntrackedOrigin],
    length: Int64,
    pattern: Pointer[mut=False, UInt8, ImmUntrackedOrigin],
    pattern_length: Int64,
    offset: Int64,
) -> Int64:
    if offset > length or pattern_length > length - offset:
        return -1
    var position = offset
    while position <= length - pattern_length:
        var matched = True
        for index in range(pattern_length):
            if value[unsafe_offset=position + index] != pattern[unsafe_offset=index]:
                matched = False
                break
        if matched:
            return position
        position += 1
    return -1


@export("prodex_optional_tool_marked_block_strip_v1")
def prodex_optional_tool_marked_block_strip_v1(
    abi_version: Int64,
    text_address: UInt,
    text_length: Int64,
    begin_address: UInt,
    begin_length: Int64,
    end_address: UInt,
    end_length: Int64,
    output_address: UInt,
    output_capacity: Int64,
    written_address: UInt,
) abi("C") -> Int64:
    if abi_version != OPTIONAL_TOOL_MARKED_BLOCK_ABI_VERSION:
        return 4
    if (
        text_length < 0 or text_length > OPTIONAL_TOOL_MARKED_BLOCK_MAX_BYTES
        or begin_length <= 0 or begin_length > OPTIONAL_TOOL_MARKED_BLOCK_MAX_BYTES
        or end_length <= 0 or end_length > OPTIONAL_TOOL_MARKED_BLOCK_MAX_BYTES
        or output_capacity < text_length
        or (text_length > 0 and (text_address == 0 or output_address == 0))
        or begin_address == 0 or end_address == 0
        or written_address == 0 or written_address % 8 != 0
    ):
        return 1
    var text = ProdexRichStringView(text_address, UInt(text_length))
    var begin = ProdexRichStringView(begin_address, UInt(begin_length))
    var end = ProdexRichStringView(end_address, UInt(end_length))
    if (
        not rich_view_valid(text, OPTIONAL_TOOL_MARKED_BLOCK_MAX_BYTES)
        or not rich_view_valid(begin, OPTIONAL_TOOL_MARKED_BLOCK_MAX_BYTES)
        or not rich_view_valid(end, OPTIONAL_TOOL_MARKED_BLOCK_MAX_BYTES)
    ):
        return 1

    var source = rich_view_ptr(text)
    var begin_bytes = rich_view_ptr(begin)
    var end_bytes = rich_view_ptr(end)
    var output = Pointer[mut=True, UInt8, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    var length = text_length
    for index in range(length):
        output[unsafe_offset=index] = source[unsafe_offset=index]

    while True:
        var start = optional_tool_marked_block_find(
            output, length, begin_bytes, begin_length, 0
        )
        if start == -1:
            break
        var end_start = optional_tool_marked_block_find(
            output, length, end_bytes, end_length, start + begin_length
        )
        if end_start == -1:
            return 2
        var stop = end_start + end_length
        var removed = stop - start
        for index in range(stop, length):
            output[unsafe_offset=index - removed] = output[unsafe_offset=index]
        length -= removed

    # An unmatched trailing end marker is an error even without a begin.
    if optional_tool_marked_block_find(
        output, length, end_bytes, end_length, 0
    ) >= 0:
        return 3
    Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(written_address)
    )[] = length
    return 0

# Canonical managed AGENTS reference update: full Rust str::lines behavior,
# Unicode trim and exact reference first-occurrence detection are in Mojo.
# The host constructs the @path reference, reads/writes files only.
comptime OPTIONAL_TOOL_AGENTS_REFERENCE_ABI: Int64 = 1
comptime OPTIONAL_TOOL_AGENTS_REFERENCE_MAX_BYTES: Int64 = 1_048_576


@export("prodex_optional_tool_agents_reference_update_v1")
def prodex_optional_tool_agents_reference_update_v1(
    abi_version: Int64,
    text_address: UInt,
    text_length: Int64,
    reference_address: UInt,
    reference_length: Int64,
    output_address: UInt,
    output_capacity: Int64,
    result_address: UInt,
) abi("C") -> Int64:
    if abi_version != OPTIONAL_TOOL_AGENTS_REFERENCE_ABI:
        return 4
    if (
        text_length < 0 or text_length > OPTIONAL_TOOL_AGENTS_REFERENCE_MAX_BYTES
        or reference_length <= 0 or reference_length > OPTIONAL_TOOL_AGENTS_REFERENCE_MAX_BYTES
        or (text_length > 0 and text_address == 0)
        or reference_address == 0
        or output_capacity < text_length + reference_length + 3
        or output_address == 0 or result_address == 0 or result_address % 8 != 0
    ):
        return 1
    var contents = ProdexRichStringView(text_address, UInt(text_length))
    var reference = ProdexRichStringView(reference_address, UInt(reference_length))
    if (
        not rich_view_valid(contents, OPTIONAL_TOOL_AGENTS_REFERENCE_MAX_BYTES)
        or not rich_view_valid(reference, OPTIONAL_TOOL_AGENTS_REFERENCE_MAX_BYTES)
    ):
        return 1

    var source = rich_view_ptr(contents)
    var reference_bytes = rich_view_ptr(reference)
    var output = Pointer[mut=True, UInt8, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    var source_pos: Int64 = 0
    var written: Int64 = 0
    var kept_count: Int64 = 0
    var reference_seen = False
    # Rust str::lines splits on LF, omits the final empty tail and removes
    # optional CR at the end of each line.
    while source_pos < text_length:
        var line_end = source_pos
        while line_end < text_length and source[unsafe_offset=line_end] != 10:
            line_end += 1
        var next_pos = line_end + 1
        if line_end > source_pos and source[unsafe_offset=line_end - 1] == 13:
            line_end -= 1

        var line = ProdexRichStringView(
            text_address + UInt(source_pos), UInt(line_end - source_pos)
        )
        var bounds = rich_trim_bounds(line)
        var normalized = ProdexRichStringView(
            text_address + UInt(source_pos + bounds[0]),
            UInt(bounds[1] - bounds[0]),
        )
        if optional_tool_views_equal(normalized, reference):
            reference_seen = True
        else:
            if kept_count > 0:
                output[unsafe_offset=written] = 10
                written += 1
            for index in range(source_pos, line_end):
                output[unsafe_offset=written] = source[unsafe_offset=index]
                written += 1
            kept_count += 1
        source_pos = next_pos

    var trimmed = rich_trim_bounds(
        ProdexRichStringView(output_address, UInt(written))
    )
    written = trimmed[1] if trimmed[1] > trimmed[0] else Int64(0)
    if written > 0:
        output[unsafe_offset=written] = 10
        output[unsafe_offset=written + 1] = 10
        written += 2
    for index in range(reference_length):
        output[unsafe_offset=written] = reference_bytes[unsafe_offset=index]
        written += 1
    output[unsafe_offset=written] = 10
    written += 1

    # Preserve Rust's reference_seen && updated == contents idempotence:
    # absent original reference causes an explicit write even if equal.
    var should_write = not reference_seen or written != text_length
    if reference_seen and written == text_length:
        for index in range(written):
            if output[unsafe_offset=index] != source[unsafe_offset=index]:
                should_write = True
                break
    var result = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(result_address)
    )
    result[unsafe_offset=0] = written
    result[unsafe_offset=1] = Int64(should_write)
    return 0

# Managed AGENTS block text projection: the host supplies the prior contents,
# compiled-stripped contents, block delimiters and user block. Mojo chooses
# Unicode trim rules, paragraph separators, removal/no-op and exact output.
comptime OPTIONAL_TOOL_AGENTS_BLOCK_RENDER_ABI: Int64 = 1
comptime OPTIONAL_TOOL_AGENTS_BLOCK_MAX_TEXT: Int64 = 1_048_576
comptime OPTIONAL_TOOL_AGENTS_BLOCK_VIEW_COUNT: Int64 = 5


@export("prodex_optional_tool_agents_block_render_v1")
def prodex_optional_tool_agents_block_render_v1(
    abi_version: Int64,
    operation: Int64,
    views_address: UInt,
    view_count: Int64,
    output_address: UInt,
    output_capacity: Int64,
    result_address: UInt,
) abi("C") -> Int64:
    if abi_version != OPTIONAL_TOOL_AGENTS_BLOCK_RENDER_ABI:
        return 4
    if (
        operation != 0 and operation != 1
        or view_count != OPTIONAL_TOOL_AGENTS_BLOCK_VIEW_COUNT
        or views_address == 0 or views_address % 8 != 0
        or output_address == 0 or output_capacity < 0
        or result_address == 0 or result_address % 8 != 0
    ):
        return 1
    var views = Pointer[mut=False, ProdexRichStringView, ImmUntrackedOrigin](
        unsafe_from_address=Int(views_address)
    )
    for index in range(OPTIONAL_TOOL_AGENTS_BLOCK_VIEW_COUNT):
        if not rich_view_valid(
            views[unsafe_offset=index], OPTIONAL_TOOL_AGENTS_BLOCK_MAX_TEXT
        ):
            return 1
    var original = views[unsafe_offset=0].copy()
    var cleaned = views[unsafe_offset=1].copy()
    var begin = views[unsafe_offset=2].copy()
    var end = views[unsafe_offset=3].copy()
    var block = views[unsafe_offset=4].copy()
    var required = Int64(cleaned.len)
    if operation == 0:
        required += Int64(begin.len) + Int64(end.len) + Int64(block.len) + 8
    if required > output_capacity:
        return 3
    var result = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(result_address)
    )
    if operation == 1 and optional_tool_views_equal(original, cleaned):
        result[unsafe_offset=0] = 0
        result[unsafe_offset=1] = 0
        return 0

    var output = Pointer[mut=True, UInt8, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    var written: Int64 = 0
    var bounds = rich_trim_bounds(cleaned)
    var content_end = bounds[1] if bounds[1] > bounds[0] else Int64(0)
    if operation == 1:
        var source = rich_view_ptr(cleaned)
        for index in range(content_end):
            output[unsafe_offset=written] = source[unsafe_offset=index]
            written += 1
    else:
        if content_end > 0:
            var source = rich_view_ptr(cleaned)
            for index in range(content_end):
                output[unsafe_offset=written] = source[unsafe_offset=index]
                written += 1
            output[unsafe_offset=written] = 10
            output[unsafe_offset=written + 1] = 10
            written += 2
        var begin_bytes = rich_view_ptr(begin)
        for index in range(Int64(begin.len)):
            output[unsafe_offset=written] = begin_bytes[unsafe_offset=index]
            written += 1
        output[unsafe_offset=written] = 10
        written += 1
        var body = rich_trim_bounds(block)
        var block_bytes = rich_view_ptr(block)
        for index in range(body[0], body[1]):
            output[unsafe_offset=written] = block_bytes[unsafe_offset=index]
            written += 1
        output[unsafe_offset=written] = 10
        written += 1
        var end_bytes = rich_view_ptr(end)
        for index in range(Int64(end.len)):
            output[unsafe_offset=written] = end_bytes[unsafe_offset=index]
            written += 1
        output[unsafe_offset=written] = 10
        written += 1
    result[unsafe_offset=0] = written
    result[unsafe_offset=1] = 1
    return 0
