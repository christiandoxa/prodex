from std.memory import Pointer
from rich_text import rich_trim_bounds, rich_view_valid
from rich_types import ProdexRichStringView

comptime REPO_MAP_ABI_VERSION: Int64 = 1
comptime REPO_MAP_OK: Int64 = 0
comptime REPO_MAP_INVALID: Int64 = 1

@export("prodex_runtime_repo_path_distance_v1")
def prodex_runtime_repo_path_distance_v1(
    abi_version: Int64,
    start: Int64,
    end: Int64,
    line: Int64,
) abi("C") -> Int64:
    if (
        abi_version != REPO_MAP_ABI_VERSION
        or start < 0
        or end < start
        or line < 0
    ):
        return -1
    if start <= line and line <= end:
        return 0
    var left = start - line if start >= line else line - start
    var right = end - line if end >= line else line - end
    return min(left, right)


def repo_lexical_less(
    left: Pointer[mut=False, UInt8, _],
    left_length: Int64,
    right: Pointer[mut=False, UInt8, _],
    right_length: Int64,
) -> Bool:
    var common = min(left_length, right_length)
    for index in range(common):
        var left_byte = left[unsafe_offset=index]
        var right_byte = right[unsafe_offset=index]
        if left_byte < right_byte:
            return True
        if left_byte > right_byte:
            return False
    return left_length < right_length


# Nearest-path batch selection for repository symbol/error projections.
# The existing compiled path-distance owner is reused without per-row
# FFI, and Mojo alone chooses minimum distance, then lowest start, then
# first original position for an exact tie.
comptime REPO_NEAREST_PATH_BATCH_ABI: Int64 = 1
comptime REPO_NEAREST_PATH_BATCH_MAX: Int64 = 1_048_576


@export("prodex_runtime_repo_nearest_path_v1")
def prodex_runtime_repo_nearest_path_v1(
    abi_version: Int64,
    rows_address: UInt, row_count: Int64,
    target_line: Int64,
    result_address: UInt,
) abi("C") -> Int64:
    if abi_version != REPO_NEAREST_PATH_BATCH_ABI:
        return 4
    if (
        row_count < 0 or row_count > REPO_NEAREST_PATH_BATCH_MAX
        or target_line < 0
        or (row_count > 0 and (rows_address == 0 or rows_address % 8 != 0))
        or result_address == 0 or result_address % 8 != 0
    ):
        return REPO_MAP_INVALID
    var rows = Pointer[mut=False, Int64, ImmUntrackedOrigin](
        unsafe_from_address=Int(rows_address)
    )
    for index in range(row_count):
        var offset = index * 3
        var available = rows[unsafe_offset=offset + 2]
        if available != 0 and available != 1:
            return REPO_MAP_INVALID
        if available == 1 and (
            rows[unsafe_offset=offset] < 0
            or rows[unsafe_offset=offset + 1] < rows[unsafe_offset=offset]
        ):
            return REPO_MAP_INVALID
    var winner = Int64(-1)
    var best_distance = Int64(0)
    var best_start = Int64(0)
    for index in range(row_count):
        var offset = index * 3
        if rows[unsafe_offset=offset + 2] == 0:
            continue
        var start = rows[unsafe_offset=offset]
        var end = rows[unsafe_offset=offset + 1]
        var distance = prodex_runtime_repo_path_distance_v1(
            REPO_MAP_ABI_VERSION, start, end, target_line,
        )
        if distance < 0:
            return REPO_MAP_INVALID
        if winner < 0 or distance < best_distance or (
            distance == best_distance and start < best_start
        ):
            winner = index
            best_distance = distance
            best_start = start
    Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(result_address)
    )[] = winner
    return REPO_MAP_OK


# Sorted, unique, non-whitespace repository paths from file/diff ranges.
# The host retains the original optional String references and applies
# selected source indexes. Mojo alone owns Unicode trim filtering,
# lexicographic precedence and exact raw-path de-duplication.
comptime REPO_MAP_PATH_SET_ABI: Int64 = 1
comptime REPO_MAP_PATH_SET_MAX: Int64 = 1_048_576
comptime REPO_MAP_PATH_SET_FIELDS: Int64 = 3


def repo_map_path_set_view(
    rows: Pointer[mut=False, UInt64, _], index: Int64,
) -> ProdexRichStringView:
    var offset = index * REPO_MAP_PATH_SET_FIELDS
    return ProdexRichStringView(
        UInt(rows[unsafe_offset=offset + 1]),
        UInt(rows[unsafe_offset=offset + 2]),
    )


def repo_map_path_set_present(
    rows: Pointer[mut=False, UInt64, _], index: Int64,
) -> Bool:
    var offset = index * REPO_MAP_PATH_SET_FIELDS
    if rows[unsafe_offset=offset] == 0:
        return False
    var bounds = rich_trim_bounds(repo_map_path_set_view(rows, index))
    return bounds[1] > bounds[0]


def repo_map_path_set_less(
    rows: Pointer[mut=False, UInt64, _],
    left: Int64, right: Int64,
) -> Bool:
    var present_left = repo_map_path_set_present(rows, left)
    var present_right = repo_map_path_set_present(rows, right)
    if present_left != present_right:
        return present_left
    if not present_left:
        return left < right
    var left_view = repo_map_path_set_view(rows, left)
    var right_view = repo_map_path_set_view(rows, right)
    var lhs = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
        unsafe_from_address=Int(left_view.ptr)
    )
    var rhs = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
        unsafe_from_address=Int(right_view.ptr)
    )
    var left_len = Int64(left_view.len)
    var right_len = Int64(right_view.len)
    if repo_lexical_less(lhs, left_len, rhs, right_len):
        return True
    if repo_lexical_less(rhs, right_len, lhs, left_len):
        return False
    return left < right


def repo_map_path_set_equal(
    rows: Pointer[mut=False, UInt64, _], left: Int64, right: Int64,
) -> Bool:
    var lhs = repo_map_path_set_view(rows, left)
    var rhs = repo_map_path_set_view(rows, right)
    if lhs.len != rhs.len:
        return False
    var a = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
        unsafe_from_address=Int(lhs.ptr)
    )
    var b = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
        unsafe_from_address=Int(rhs.ptr)
    )
    for index in range(Int64(lhs.len)):
        if a[unsafe_offset=index] != b[unsafe_offset=index]:
            return False
    return True


def repo_map_path_set_heap_down(
    rows: Pointer[mut=False, UInt64, _],
    output: Pointer[mut=True, Int64, _],
    first: Int64, count: Int64,
):
    var root = first
    while root * 2 + 1 < count:
        var child = root * 2 + 1
        var swap = root
        if repo_map_path_set_less(
            rows, output[unsafe_offset=swap], output[unsafe_offset=child],
        ):
            swap = child
        if child + 1 < count and repo_map_path_set_less(
            rows, output[unsafe_offset=swap], output[unsafe_offset=child + 1],
        ):
            swap = child + 1
        if swap == root:
            return
        var saved = output[unsafe_offset=root]
        output[unsafe_offset=root] = output[unsafe_offset=swap]
        output[unsafe_offset=swap] = saved
        root = swap


@export("prodex_runtime_repo_map_path_set_v1")
def prodex_runtime_repo_map_path_set_v1(
    abi_version: Int64,
    rows_address: UInt, count: Int64,
    output_address: UInt, capacity: Int64,
    selected_count_address: UInt,
) abi("C") -> Int64:
    if abi_version != REPO_MAP_PATH_SET_ABI:
        return 4
    if (
        count < 0 or count > REPO_MAP_PATH_SET_MAX
        or (count > 0 and (rows_address == 0 or rows_address % 8 != 0))
        or output_address == 0 or output_address % 8 != 0
        or capacity < count
        or selected_count_address == 0 or selected_count_address % 8 != 0
    ):
        return REPO_MAP_INVALID
    var rows = Pointer[mut=False, UInt64, ImmUntrackedOrigin](
        unsafe_from_address=Int(rows_address)
    )
    for index in range(count):
        var offset = index * REPO_MAP_PATH_SET_FIELDS
        var present = rows[unsafe_offset=offset]
        var address = rows[unsafe_offset=offset + 1]
        var length = rows[unsafe_offset=offset + 2]
        if (
            present > 1 or length > UInt64(9223372036854775807)
            or (present == 0 and (address != 0 or length != 0))
            or (present == 1 and length > 0 and address == 0)
        ):
            return REPO_MAP_INVALID
        if present == 1 and not rich_view_valid(
            repo_map_path_set_view(rows, index), 0x7FFFFFFFFFFFFFFF,
        ):
            return REPO_MAP_INVALID

    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    for index in range(count):
        output[unsafe_offset=index] = index
    var start = count // 2
    while start > 0:
        start -= 1
        repo_map_path_set_heap_down(rows, output, start, count)
    var end = count
    while end > 1:
        end -= 1
        var saved = output[unsafe_offset=0]
        output[unsafe_offset=0] = output[unsafe_offset=end]
        output[unsafe_offset=end] = saved
        repo_map_path_set_heap_down(rows, output, 0, end)

    var chosen = Int64(0)
    for index in range(count):
        var original = output[unsafe_offset=index]
        if not repo_map_path_set_present(rows, original):
            break
        if chosen > 0 and repo_map_path_set_equal(
            rows, output[unsafe_offset=chosen - 1], original,
        ):
            continue
        output[unsafe_offset=chosen] = original
        chosen += 1
    Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(selected_count_address)
    )[] = chosen
    return REPO_MAP_OK


# Complete Smart Context chunk duplicate grouping and selection. Prior Rust
# BTreeMap grouped (content_hash, byte_len) in sorted key order, preserving
# source traversal order among occurrences. This Mojo batch owns the entire
# grouping, bounded group/occurrence selection and metadata completeness.
comptime REPO_CHUNK_DUPLICATE_GROUP_ABI: Int64 = 1
comptime REPO_CHUNK_DUPLICATE_GROUP_MAX: Int64 = 65_536
comptime REPO_CHUNK_DUPLICATE_GROUP_WORDS: Int64 = 3


def repo_chunk_group_view(
    rows: Pointer[mut=False, UInt64, _],
    index: Int64,
) -> ProdexRichStringView:
    var offset = index * REPO_CHUNK_DUPLICATE_GROUP_WORDS
    return ProdexRichStringView(
        UInt(rows[unsafe_offset=offset]),
        UInt(rows[unsafe_offset=offset + 1]),
    )


def repo_chunk_group_compare(
    rows: Pointer[mut=False, UInt64, _],
    left: Int64, right: Int64,
) -> Int64:
    var left_view = repo_chunk_group_view(rows, left)
    var right_view = repo_chunk_group_view(rows, right)
    var left_ptr = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
        unsafe_from_address=Int(left_view.ptr)
    )
    var right_ptr = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
        unsafe_from_address=Int(right_view.ptr)
    )
    var left_len = Int64(left_view.len)
    var right_len = Int64(right_view.len)
    if repo_lexical_less(left_ptr, left_len, right_ptr, right_len):
        return -1
    if repo_lexical_less(right_ptr, right_len, left_ptr, left_len):
        return 1
    var left_bytes = rows[
        unsafe_offset=left * REPO_CHUNK_DUPLICATE_GROUP_WORDS + 2
    ]
    var right_bytes = rows[
        unsafe_offset=right * REPO_CHUNK_DUPLICATE_GROUP_WORDS + 2
    ]
    if left_bytes != right_bytes:
        return -1 if left_bytes < right_bytes else 1
    if left != right:
        return -1 if left < right else 1
    return 0


def repo_chunk_group_equal(
    rows: Pointer[mut=False, UInt64, _],
    left: Int64, right: Int64,
) -> Bool:
    var left_bytes = rows[
        unsafe_offset=left * REPO_CHUNK_DUPLICATE_GROUP_WORDS + 2
    ]
    var right_bytes = rows[
        unsafe_offset=right * REPO_CHUNK_DUPLICATE_GROUP_WORDS + 2
    ]
    if left_bytes != right_bytes:
        return False
    var lhs = repo_chunk_group_view(rows, left)
    var rhs = repo_chunk_group_view(rows, right)
    if lhs.len != rhs.len:
        return False
    var a = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
        unsafe_from_address=Int(lhs.ptr)
    )
    var b = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
        unsafe_from_address=Int(rhs.ptr)
    )
    for index in range(Int64(lhs.len)):
        if a[unsafe_offset=index] != b[unsafe_offset=index]:
            return False
    return True


def repo_chunk_group_heap_down(
    rows: Pointer[mut=False, UInt64, _],
    indices: Pointer[mut=True, Int64, _],
    first: Int64, count: Int64,
):
    var root = first
    while root * 2 + 1 < count:
        var child = root * 2 + 1
        var swap = root
        if repo_chunk_group_compare(
            rows, indices[unsafe_offset=swap], indices[unsafe_offset=child],
        ) < 0:
            swap = child
        if child + 1 < count and repo_chunk_group_compare(
            rows, indices[unsafe_offset=swap], indices[unsafe_offset=child + 1],
        ) < 0:
            swap = child + 1
        if swap == root:
            return
        var saved = indices[unsafe_offset=root]
        indices[unsafe_offset=root] = indices[unsafe_offset=swap]
        indices[unsafe_offset=swap] = saved
        root = swap


@export("prodex_runtime_repo_duplicate_groups_v1")
def prodex_runtime_repo_duplicate_groups_v1(
    abi_version: Int64,
    rows_address: UInt, count: Int64,
    max_groups: Int64, max_occurrences: Int64,
    indices_address: UInt, indices_capacity: Int64,
    groups_address: UInt, groups_capacity: Int64,
    result_address: UInt,
) abi("C") -> Int64:
    if abi_version != REPO_CHUNK_DUPLICATE_GROUP_ABI:
        return 4
    if (
        count < 0 or count > REPO_CHUNK_DUPLICATE_GROUP_MAX
        or max_groups < 0 or max_groups > REPO_CHUNK_DUPLICATE_GROUP_MAX
        or max_occurrences < 0 or max_occurrences > REPO_CHUNK_DUPLICATE_GROUP_MAX
        or (count > 0 and (rows_address == 0 or rows_address % 8 != 0))
        or indices_address == 0 or indices_address % 8 != 0
        or indices_capacity < count
        or groups_address == 0 or groups_address % 8 != 0
        or groups_capacity < max_groups * REPO_CHUNK_DUPLICATE_GROUP_WORDS
        or result_address == 0 or result_address % 8 != 0
    ):
        return REPO_MAP_INVALID

    var rows = Pointer[mut=False, UInt64, ImmUntrackedOrigin](
        unsafe_from_address=Int(rows_address)
    )
    for index in range(count):
        var offset = index * REPO_CHUNK_DUPLICATE_GROUP_WORDS
        var hash_address = rows[unsafe_offset=offset]
        var hash_length = rows[unsafe_offset=offset + 1]
        var byte_len = rows[unsafe_offset=offset + 2]
        if (
            hash_length > UInt64(9223372036854775807)
            or byte_len > UInt64(9223372036854775807)
            or (hash_length > 0 and hash_address == 0)
            or not rich_view_valid(
                repo_chunk_group_view(rows, index), 0x7FFFFFFFFFFFFFFF,
            )
        ):
            return REPO_MAP_INVALID

    var order = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(indices_address)
    )
    for index in range(count):
        order[unsafe_offset=index] = index
    var start = count // 2
    while start > 0:
        start -= 1
        repo_chunk_group_heap_down(rows, order, start, count)
    var end = count
    while end > 1:
        end -= 1
        var saved = order[unsafe_offset=0]
        order[unsafe_offset=0] = order[unsafe_offset=end]
        order[unsafe_offset=end] = saved
        repo_chunk_group_heap_down(rows, order, 0, end)

    var groups = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(groups_address)
    )
    var emitted = Int64(0)
    var complete = Int64(1)
    var cursor = Int64(0)
    while cursor < count:
        var group_end = cursor + 1
        while group_end < count and repo_chunk_group_equal(
            rows,
            order[unsafe_offset=cursor],
            order[unsafe_offset=group_end],
        ):
            group_end += 1
        var occurrences = group_end - cursor
        if occurrences >= 2:
            if emitted >= max_groups:
                complete = 0
                break
            var keep = min(occurrences, max_occurrences)
            groups[unsafe_offset=emitted * 3] = cursor
            groups[unsafe_offset=emitted * 3 + 1] = occurrences
            groups[unsafe_offset=emitted * 3 + 2] = keep
            emitted += 1
            if keep < occurrences:
                complete = 0
        cursor = group_end

    var result = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(result_address)
    )
    result[unsafe_offset=0] = emitted
    result[unsafe_offset=1] = complete
    return REPO_MAP_OK
