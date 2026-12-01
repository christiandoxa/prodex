from std.memory import Pointer

from rich_text import (
    rich_trim_bounds,
    rich_view_ptr,
    rich_view_valid,
)
from rich_types import ProdexRichStringView

comptime RUNTIME_PROXY_REQUEST_ABI_VERSION: Int64 = 1
comptime RUNTIME_PROXY_REQUEST_OK: Int64 = 0
comptime RUNTIME_PROXY_REQUEST_INVALID: Int64 = 1
comptime RUNTIME_PROXY_REQUEST_CAPACITY: Int64 = 3

def runtime_proxy_path_prefix(
    source: Pointer[mut=False, UInt8, _],
    length: Int64,
    literal: StringSlice,
) -> Bool:
    var target_length = Int64(literal.byte_length())
    if target_length > length:
        return False
    var target = literal.unsafe_ptr()
    for index in range(target_length):
        if source[unsafe_offset=index] != target[unsafe_offset=index]:
            return False
    return True


def runtime_proxy_range_equal(
    source: Pointer[mut=False, UInt8, _],
    start: Int64,
    end: Int64,
    literal: StringSlice,
) -> Bool:
    var target_length = Int64(literal.byte_length())
    if start < 0 or end < start or end - start != target_length:
        return False
    var target = literal.unsafe_ptr()
    for index in range(target_length):
        if source[unsafe_offset=start + index] != target[unsafe_offset=index]:
            return False
    return True


def runtime_proxy_range_ends(
    source: Pointer[mut=False, UInt8, _],
    start: Int64,
    end: Int64,
    literal: StringSlice,
) -> Bool:
    var target_length = Int64(literal.byte_length())
    if start < 0 or end < start or target_length > end - start:
        return False
    return runtime_proxy_range_equal(source, end - target_length, end, literal)


def runtime_proxy_legacy_version_segment(
    source: Pointer[mut=False, UInt8, _], start: Int64, end: Int64
) -> Bool:
    if end <= start:
        return False
    var has_digit = False
    for index in range(start, end):
        var value = source[unsafe_offset=index]
        if value >= 48 and value <= 57:
            has_digit = True
        elif value != 46:
            return False
    return has_digit


def runtime_proxy_mount_suffix_start(
    source: Pointer[mut=False, UInt8, _], path_end: Int64
) -> Int64:
    comptime LEGACY = StringSlice("/backend-api/prodex/v")
    comptime MOUNT = StringSlice("/backend-api/prodex")
    var legacy_length = Int64(LEGACY.byte_length())
    if runtime_proxy_path_prefix(source, path_end, LEGACY):
        var slash = legacy_length
        while slash < path_end and source[unsafe_offset=slash] != 47:
            slash += 1
        if slash < path_end and runtime_proxy_legacy_version_segment(source, legacy_length, slash):
            return slash

    var mount_length = Int64(MOUNT.byte_length())
    if runtime_proxy_path_prefix(source, path_end, MOUNT):
        if path_end == mount_length or source[unsafe_offset=mount_length] == 47:
            return mount_length
    return -1


def runtime_proxy_encoded_dot_segment_length(
    source: Pointer[mut=False, UInt8, _], start: Int64, end: Int64
) -> Int64:
    var index = start
    var dots: Int64 = 0
    while index < end:
        var value = source[unsafe_offset=index]
        if value == 46:
            dots += 1
            index += 1
        elif (
            index + 2 < end
            and value == 37
            and source[unsafe_offset=index + 1] == 50
            and (
                source[unsafe_offset=index + 2] == 69
                or source[unsafe_offset=index + 2] == 101
            )
        ):
            dots += 1
            index += 3
        else:
            return 0
    return dots if dots == 1 or dots == 2 else 0


@export("prodex_runtime_proxy_escape_dot_segments_v1")
def prodex_runtime_proxy_escape_dot_segments_v1(
    abi_version: Int64,
    path_address: UInt,
    path_length: Int64,
    output_address: UInt,
    output_capacity: Int64,
    written_address: UInt,
    changed_address: UInt,
) abi("C") -> Int64:
    if (
        abi_version != RUNTIME_PROXY_REQUEST_ABI_VERSION
        or path_length < 0
        or (path_length > 0 and path_address == 0)
        or output_address == 0
        or output_capacity < 0
        or written_address == 0
        or changed_address == 0
    ):
        return RUNTIME_PROXY_REQUEST_INVALID
    var source = Pointer[mut=False, UInt8, MutUntrackedOrigin](
        unsafe_from_address=Int(path_address)
    )
    var output = Pointer[mut=True, UInt8, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    var written = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(written_address)
    )
    var changed = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(changed_address)
    )
    var path_end = path_length
    var query_index: Int64 = 0
    while query_index < path_length:
        if source[unsafe_offset=query_index] == 63:
            path_end = query_index
            break
        query_index += 1

    var output_length: Int64 = 0
    var index: Int64 = 0
    var did_change = False
    while index < path_end:
        var segment_start = index
        while index < path_end and source[unsafe_offset=index] != 47:
            index += 1
        var dots = runtime_proxy_encoded_dot_segment_length(
            source, segment_start, index
        )
        if dots == 1:
            output_length += 5
            did_change = True
        elif dots == 2:
            output_length += 10
            did_change = True
        else:
            output_length += index - segment_start
        if index < path_end:
            output_length += 1
            index += 1
    output_length += path_length - path_end
    if output_length > output_capacity:
        return RUNTIME_PROXY_REQUEST_CAPACITY

    var output_index: Int64 = 0
    index = 0
    while index < path_end:
        var segment_start = index
        while index < path_end and source[unsafe_offset=index] != 47:
            index += 1
        var dots = runtime_proxy_encoded_dot_segment_length(
            source, segment_start, index
        )
        if dots == 1:
            output[unsafe_offset=output_index] = 37
            output_index += 1
            output[unsafe_offset=output_index] = 50
            output_index += 1
            output[unsafe_offset=output_index] = 53
            output_index += 1
            output[unsafe_offset=output_index] = 50
            output_index += 1
            output[unsafe_offset=output_index] = 101
            output_index += 1
        elif dots == 2:
            for _ in range(2):
                output[unsafe_offset=output_index] = 37
                output_index += 1
                output[unsafe_offset=output_index] = 50
                output_index += 1
                output[unsafe_offset=output_index] = 53
                output_index += 1
                output[unsafe_offset=output_index] = 50
                output_index += 1
                output[unsafe_offset=output_index] = 101
                output_index += 1
        else:
            for source_index in range(segment_start, index):
                output[unsafe_offset=output_index] = source[
                    unsafe_offset=source_index
                ]
                output_index += 1
        if index < path_end:
            output[unsafe_offset=output_index] = 47
            output_index += 1
            index += 1
    while index < path_length:
        output[unsafe_offset=output_index] = source[unsafe_offset=index]
        output_index += 1
        index += 1
    written[] = output_index
    changed[] = Int64(did_change)
    return RUNTIME_PROXY_REQUEST_OK


def runtime_proxy_mount_path_copy(
    source: Pointer[mut=False, UInt8, _],
    start: Int64,
    end: Int64,
    output: Pointer[mut=True, UInt8, _],
    capacity: Int64,
    written: Pointer[mut=True, Int64, _],
) -> Bool:
    if start < 0 or end < start or capacity < 0 or written[] < 0:
        return False
    var mount_start = start
    var mount_end = end
    while mount_start < mount_end and source[unsafe_offset=mount_start] == 47:
        mount_start += 1
    while mount_end > mount_start and source[unsafe_offset=mount_end - 1] == 47:
        mount_end -= 1
    if mount_start == mount_end:
        if written[] >= capacity:
            return False
        output[unsafe_offset=written[]] = 47
        written[] += 1
        return True
    var length = mount_end - mount_start + 1
    if length > capacity - written[]:
        return False
    output[unsafe_offset=written[]] = 47
    written[] += 1
    for index in range(mount_start, mount_end):
        output[unsafe_offset=written[]] = source[unsafe_offset=index]
        written[] += 1
    return True


@export("prodex_runtime_proxy_mount_path_v1")
def prodex_runtime_proxy_mount_path_v1(
    abi_version: Int64,
    mount_address: UInt,
    mount_length: Int64,
    output_address: UInt,
    output_capacity: Int64,
    written_address: UInt,
) abi("C") -> Int64:
    if (
        abi_version != RUNTIME_PROXY_REQUEST_ABI_VERSION
        or mount_length < 0
        or (mount_length > 0 and mount_address == 0)
        or output_address == 0
        or output_capacity < 1
        or written_address == 0
    ):
        return RUNTIME_PROXY_REQUEST_INVALID
    var view = ProdexRichStringView(mount_address, UInt(mount_length))
    if not rich_view_valid(view, mount_length):
        return RUNTIME_PROXY_REQUEST_INVALID
    var bounds = rich_trim_bounds(view)
    var output = Pointer[mut=True, UInt8, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    var written = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(written_address)
    )
    written[] = 0
    if bounds[1] <= bounds[0] or (
        bounds[1] - bounds[0] == 1
        and rich_view_ptr(view)[unsafe_offset=bounds[0]] == 47
    ):
        return RUNTIME_PROXY_REQUEST_OK
    if not runtime_proxy_mount_path_copy(
        rich_view_ptr(view), bounds[0], bounds[1], output, output_capacity, written
    ):
        return RUNTIME_PROXY_REQUEST_CAPACITY
    return RUNTIME_PROXY_REQUEST_OK


def runtime_proxy_effective_ends(
    source: Pointer[mut=False, UInt8, _],
    path_end: Int64,
    suffix_start: Int64,
    literal: StringSlice,
) -> Bool:
    var start = 0 if suffix_start < 0 else suffix_start
    return runtime_proxy_range_ends(source, start, path_end, literal)


def runtime_proxy_effective_responses(
    source: Pointer[mut=False, UInt8, _],
    path_end: Int64,
    suffix_start: Int64,
) -> Bool:
    if suffix_start >= 0:
        return (
            runtime_proxy_range_equal(source, suffix_start, path_end, StringSlice("/responses"))
            or runtime_proxy_range_ends(
                source, suffix_start, path_end, StringSlice("/codex/responses")
            )
        )
    return runtime_proxy_range_ends(
        source, 0, path_end, StringSlice("/codex/responses")
    )


def runtime_proxy_effective_live_call(
    source: Pointer[mut=False, UInt8, _],
    start: Int64,
    end: Int64,
) -> Bool:
    comptime MARKER = StringSlice("/live/")
    var marker = MARKER.unsafe_ptr()
    var marker_length = Int64(MARKER.byte_length())
    if end - start <= marker_length:
        return False
    var index = start
    while index + marker_length < end:
        var matches = True
        for offset in range(marker_length):
            if source[unsafe_offset=index + offset] != marker[unsafe_offset=offset]:
                matches = False
                break
        if matches:
            var call_start = index + marker_length
            if call_start < end:
                var cursor = call_start
                var has_slash = False
                while cursor < end:
                    if source[unsafe_offset=cursor] == 47:
                        has_slash = True
                        break
                    cursor += 1
                if not has_slash:
                    return True
        index += 1
    return False


@export("prodex_runtime_proxy_path_plan_v1")
def prodex_runtime_proxy_path_plan_v1(
    abi_version: Int64,
    path_address: UInt,
    path_length: Int64,
    websocket: Int64,
    output_address: UInt,
) abi("C") -> Int64:
    if (
        abi_version != RUNTIME_PROXY_REQUEST_ABI_VERSION
        or path_length < 0
        or (path_length > 0 and path_address == 0)
        or (websocket != 0 and websocket != 1)
        or output_address == 0
    ):
        return RUNTIME_PROXY_REQUEST_INVALID

    var view = ProdexRichStringView(path_address, UInt(path_length))
    if not rich_view_valid(view, path_length):
        return RUNTIME_PROXY_REQUEST_INVALID
    var source = rich_view_ptr(view)
    var path_end = path_length
    var query_mark: Int64 = -1
    for index in range(path_length):
        if source[unsafe_offset=index] == 63:
            path_end = index
            query_mark = index
            break

    var suffix_start = runtime_proxy_mount_suffix_start(source, path_end)
    var effective_start = 0 if suffix_start < 0 else suffix_start
    var responses = runtime_proxy_effective_responses(source, path_end, suffix_start)
    var chat = runtime_proxy_effective_ends(
        source, path_end, suffix_start, StringSlice("/chat/completions")
    )
    var compact = runtime_proxy_effective_ends(
        source, path_end, suffix_start, StringSlice("/responses/compact")
    )
    var realtime_call = (
        runtime_proxy_effective_ends(
            source, path_end, suffix_start, StringSlice("/realtime/calls")
        )
        or runtime_proxy_effective_ends(
            source, path_end, suffix_start, StringSlice("/live")
        )
    )
    var realtime_websocket = (
        runtime_proxy_effective_ends(
            source, path_end, suffix_start, StringSlice("/realtime")
        )
        or runtime_proxy_effective_ends(
            source, path_end, suffix_start, StringSlice("/live")
        )
        or runtime_proxy_effective_live_call(source, effective_start, path_end)
    )

    var route: Int64 = 3
    if websocket == 1:
        route = 2
    elif compact:
        route = 1
    elif responses or chat:
        route = 0

    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    output[unsafe_offset=0] = Int64(suffix_start >= 0)
    output[unsafe_offset=1] = suffix_start
    output[unsafe_offset=2] = path_end
    output[unsafe_offset=3] = query_mark
    output[unsafe_offset=4] = Int64(responses)
    output[unsafe_offset=5] = Int64(chat)
    output[unsafe_offset=6] = Int64(compact)
    output[unsafe_offset=7] = Int64(realtime_call)
    output[unsafe_offset=8] = Int64(realtime_websocket)
    output[unsafe_offset=9] = route
    output[unsafe_offset=10] = Int64(websocket == 1 or responses or chat)
    return RUNTIME_PROXY_REQUEST_OK


@export("prodex_runtime_proxy_path_plan_v2")
def prodex_runtime_proxy_path_plan_v2(
    abi_version: Int64,
    path_address: UInt,
    path_length: Int64,
    websocket: Int64,
    output_address: UInt,
) abi("C") -> Int64:
    if abi_version != 2:
        return RUNTIME_PROXY_REQUEST_INVALID
    var status = prodex_runtime_proxy_path_plan_v1(
        1, path_address, path_length, websocket, output_address
    )
    if status != RUNTIME_PROXY_REQUEST_OK:
        return status
    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    output[unsafe_offset=11] = 0
    var source = rich_view_ptr(ProdexRichStringView(path_address, UInt(path_length)))
    comptime HTTP_ONLY_PREFIX = StringSlice("/_prodex/http")
    var prefix_length = Int64(HTTP_ONLY_PREFIX.byte_length())
    var path_end = output[unsafe_offset=2]
    if (
        path_end <= prefix_length
        or not runtime_proxy_path_prefix(source, path_end, HTTP_ONLY_PREFIX)
        or source[unsafe_offset=prefix_length] != 47
    ):
        return RUNTIME_PROXY_REQUEST_OK

    # Reuse v1 classification on the actual local mount, keeping the transport
    # marker out of upstream paths and independent of other broker clients.
    status = prodex_runtime_proxy_path_plan_v1(
        1,
        path_address + UInt(prefix_length),
        path_length - prefix_length,
        websocket,
        output_address,
    )
    if status != RUNTIME_PROXY_REQUEST_OK:
        return status
    for index in range(1, 4):
        if output[unsafe_offset=index] >= 0:
            output[unsafe_offset=index] += prefix_length
    output[unsafe_offset=11] = prefix_length
    return RUNTIME_PROXY_REQUEST_OK


comptime RUNTIME_PROVIDER_ROUTE_RESPONSES: Int64 = 0
comptime RUNTIME_PROVIDER_ROUTE_RESPONSES_COMPACT: Int64 = 1
comptime RUNTIME_PROVIDER_ROUTE_CHAT_COMPLETIONS: Int64 = 2
comptime RUNTIME_PROVIDER_ROUTE_MESSAGES: Int64 = 3
comptime RUNTIME_PROVIDER_ROUTE_EMBEDDINGS: Int64 = 4
comptime RUNTIME_PROVIDER_ROUTE_MODELS_LIST: Int64 = 5
comptime RUNTIME_PROVIDER_ROUTE_MODELS_SINGLE: Int64 = 6


@export("prodex_runtime_provider_route_plan_v1")
def prodex_runtime_provider_route_plan_v1(
    abi_version: Int64,
    path_address: UInt,
    path_length: Int64,
    output_address: UInt,
) abi("C") -> Int64:
    if (
        abi_version != RUNTIME_PROXY_REQUEST_ABI_VERSION
        or path_length < 0
        or (path_length > 0 and path_address == 0)
        or output_address == 0
    ):
        return RUNTIME_PROXY_REQUEST_INVALID

    var view = ProdexRichStringView(path_address, UInt(path_length))
    if not rich_view_valid(view, path_length):
        return RUNTIME_PROXY_REQUEST_INVALID
    var source = rich_view_ptr(view)
    var path_end = path_length
    for index in range(path_length):
        if source[unsafe_offset=index] == 63:
            path_end = index
            break

    var route: Int64 = -1
    var model_start: Int64 = -1
    var model_end: Int64 = -1
    if (
        runtime_proxy_range_equal(source, 0, path_end, StringSlice("/v1/responses"))
        or runtime_proxy_range_equal(source, 0, path_end, StringSlice("/responses"))
    ):
        route = RUNTIME_PROVIDER_ROUTE_RESPONSES
    elif (
        runtime_proxy_range_equal(source, 0, path_end, StringSlice("/v1/responses/compact"))
        or runtime_proxy_range_equal(source, 0, path_end, StringSlice("/responses/compact"))
    ):
        route = RUNTIME_PROVIDER_ROUTE_RESPONSES_COMPACT
    elif (
        runtime_proxy_range_equal(source, 0, path_end, StringSlice("/v1/chat/completions"))
        or runtime_proxy_range_equal(source, 0, path_end, StringSlice("/chat/completions"))
    ):
        route = RUNTIME_PROVIDER_ROUTE_CHAT_COMPLETIONS
    elif (
        runtime_proxy_range_equal(source, 0, path_end, StringSlice("/v1/messages"))
        or runtime_proxy_range_equal(source, 0, path_end, StringSlice("/messages"))
    ):
        route = RUNTIME_PROVIDER_ROUTE_MESSAGES
    elif (
        runtime_proxy_range_equal(source, 0, path_end, StringSlice("/v1/embeddings"))
        or runtime_proxy_range_equal(source, 0, path_end, StringSlice("/embeddings"))
    ):
        route = RUNTIME_PROVIDER_ROUTE_EMBEDDINGS
    elif (
        runtime_proxy_range_equal(source, 0, path_end, StringSlice("/v1/models"))
        or runtime_proxy_range_equal(source, 0, path_end, StringSlice("/models"))
    ):
        route = RUNTIME_PROVIDER_ROUTE_MODELS_LIST
    else:
        comptime V1_MODELS = StringSlice("/v1/models/")
        comptime MODELS = StringSlice("/models/")
        var v1_length = Int64(V1_MODELS.byte_length())
        var models_length = Int64(MODELS.byte_length())
        if (
            path_end > v1_length
            and runtime_proxy_path_prefix(source, path_end, V1_MODELS)
        ):
            route = RUNTIME_PROVIDER_ROUTE_MODELS_SINGLE
            model_start = v1_length
            model_end = path_end
        elif (
            path_end > models_length
            and runtime_proxy_path_prefix(source, path_end, MODELS)
        ):
            route = RUNTIME_PROVIDER_ROUTE_MODELS_SINGLE
            model_start = models_length
            model_end = path_end

    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    output[unsafe_offset=0] = route
    output[unsafe_offset=1] = model_start
    output[unsafe_offset=2] = model_end
    output[unsafe_offset=3] = path_end
    return RUNTIME_PROXY_REQUEST_OK
