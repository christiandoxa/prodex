from std.memory import Pointer

comptime RUNTIME_CANDIDATE_PLAN_FIELD_COUNT: Int64 = 24
comptime RUNTIME_CANDIDATE_DECISION_FIELD_COUNT: Int64 = 6

comptime RUNTIME_CANDIDATE_AVAILABILITY_READY: Int64 = 0
comptime RUNTIME_CANDIDATE_AVAILABILITY_QUOTA_EXHAUSTED: Int64 = 1
comptime RUNTIME_CANDIDATE_AVAILABILITY_TRANSIENT_BACKOFF: Int64 = 2
comptime RUNTIME_CANDIDATE_AVAILABILITY_AUTH_INVALID: Int64 = 3
comptime RUNTIME_CANDIDATE_AVAILABILITY_UNKNOWN: Int64 = 4

comptime RUNTIME_CANDIDATE_SKIP_NONE: Int64 = 0
comptime RUNTIME_CANDIDATE_SKIP_AUTH_FAILURE: Int64 = 1
comptime RUNTIME_CANDIDATE_SKIP_SELECTION_BACKOFF: Int64 = 2
comptime RUNTIME_CANDIDATE_SKIP_QUOTA_EXHAUSTED: Int64 = 3
comptime RUNTIME_CANDIDATE_SKIP_INFLIGHT: Int64 = 5
comptime RUNTIME_CANDIDATE_SKIP_EXCLUDED: Int64 = 6


@export("prodex_runtime_candidate_skip_reason_kind_v1")
def prodex_runtime_candidate_skip_reason_kind_v1(skip_reason: Int64) abi("C") -> Int64:
    if skip_reason == RUNTIME_CANDIDATE_SKIP_NONE:
        return -1
    if skip_reason == RUNTIME_CANDIDATE_SKIP_AUTH_FAILURE:
        return 0  # auth_failure_backoff
    if skip_reason == RUNTIME_CANDIDATE_SKIP_SELECTION_BACKOFF:
        return 1  # selection_backoff
    if skip_reason == RUNTIME_CANDIDATE_SKIP_QUOTA_EXHAUSTED:
        return 13  # quota_exhausted_before_send
    if skip_reason == RUNTIME_CANDIDATE_SKIP_INFLIGHT:
        return 15  # profile_inflight_soft_limit
    if skip_reason == RUNTIME_CANDIDATE_SKIP_EXCLUDED:
        return 19  # excluded
    return -2


def runtime_candidate_field(
    fields: Pointer[mut=False, Int64, _], index: Int64, field: Int64
) -> Int64:
    return fields[
        unsafe_offset=(index * RUNTIME_CANDIDATE_PLAN_FIELD_COUNT) + field
    ]


def runtime_candidate_source_sort_key(
    route_kind: Int64, source: Int64
) -> Int64:
    if route_kind == 0 or route_kind == 2:
        return source
    return 0


def runtime_candidate_ready_less(
    fields: Pointer[mut=False, Int64, _],
    left: Int64,
    right: Int64,
    route_kind: Int64,
) -> Bool:
    var left_value = runtime_candidate_field(fields, left, 1)
    var right_value = runtime_candidate_field(fields, right, 1)
    if left_value != right_value:
        return left_value < right_value

    # quota_sort_key = (band, a, b, c, Reverse(d), Reverse(e), Reverse(f), g, h)
    left_value = runtime_candidate_field(fields, left, 2)
    right_value = runtime_candidate_field(fields, right, 2)
    if left_value != right_value:
        return left_value < right_value
    left_value = runtime_candidate_field(fields, left, 3)
    right_value = runtime_candidate_field(fields, right, 3)
    if left_value != right_value:
        return left_value < right_value
    left_value = runtime_candidate_field(fields, left, 4)
    right_value = runtime_candidate_field(fields, right, 4)
    if left_value != right_value:
        return left_value < right_value
    left_value = runtime_candidate_field(fields, left, 5)
    right_value = runtime_candidate_field(fields, right, 5)
    if left_value != right_value:
        return left_value > right_value
    left_value = runtime_candidate_field(fields, left, 6)
    right_value = runtime_candidate_field(fields, right, 6)
    if left_value != right_value:
        return left_value > right_value
    left_value = runtime_candidate_field(fields, left, 7)
    right_value = runtime_candidate_field(fields, right, 7)
    if left_value != right_value:
        return left_value > right_value
    left_value = runtime_candidate_field(fields, left, 8)
    right_value = runtime_candidate_field(fields, right, 8)
    if left_value != right_value:
        return left_value < right_value
    left_value = runtime_candidate_field(fields, left, 9)
    right_value = runtime_candidate_field(fields, right, 9)
    if left_value != right_value:
        return left_value < right_value

    left_value = runtime_candidate_source_sort_key(
        route_kind,
        runtime_candidate_field(fields, left, 11),
    )
    right_value = runtime_candidate_source_sort_key(
        route_kind,
        runtime_candidate_field(fields, right, 11),
    )
    if left_value != right_value:
        return left_value < right_value
    left_value = runtime_candidate_field(fields, left, 12)
    right_value = runtime_candidate_field(fields, right, 12)
    if left_value != right_value:
        return left_value < right_value
    left_value = runtime_candidate_field(fields, left, 13)
    right_value = runtime_candidate_field(fields, right, 13)
    if left_value != right_value:
        return left_value < right_value
    left_value = runtime_candidate_field(fields, left, 14)
    right_value = runtime_candidate_field(fields, right, 14)
    if left_value != right_value:
        return left_value < right_value
    left_value = runtime_candidate_field(fields, left, 15)
    right_value = runtime_candidate_field(fields, right, 15)
    if left_value != right_value:
        return left_value < right_value
    left_value = runtime_candidate_field(fields, left, 16)
    right_value = runtime_candidate_field(fields, right, 16)
    if left_value != right_value:
        return left_value < right_value
    left_value = runtime_candidate_field(fields, left, 17)
    right_value = runtime_candidate_field(fields, right, 17)
    if left_value != right_value:
        return left_value < right_value
    return left < right


def runtime_candidate_less(
    fields: Pointer[mut=False, Int64, _],
    left: Int64,
    right: Int64,
    route_kind: Int64,
    fallback: Bool,
) -> Bool:
    if fallback:
        var left_value = runtime_candidate_field(fields, left, 18)
        var right_value = runtime_candidate_field(fields, right, 18)
        if left_value != right_value:
            return left_value < right_value
        left_value = runtime_candidate_field(fields, left, 19)
        right_value = runtime_candidate_field(fields, right, 19)
        if left_value != right_value:
            return left_value < right_value
        left_value = runtime_candidate_field(fields, left, 20)
        right_value = runtime_candidate_field(fields, right, 20)
        if left_value != right_value:
            return left_value < right_value
        left_value = runtime_candidate_field(fields, left, 21)
        right_value = runtime_candidate_field(fields, right, 21)
        if left_value != right_value:
            return left_value < right_value
    return runtime_candidate_ready_less(fields, left, right, route_kind)


def runtime_candidate_sift_down(
    fields: Pointer[mut=False, Int64, _],
    indices: Pointer[mut=True, Int64, _],
    root: Int64,
    end: Int64,
    route_kind: Int64,
    fallback: Bool,
) -> None:
    var parent = root
    while True:
        var child = parent * 2 + 1
        if child > end:
            break
        if child + 1 <= end and runtime_candidate_less(
            fields,
            indices[unsafe_offset=child],
            indices[unsafe_offset=child + 1],
            route_kind,
            fallback,
        ):
            child += 1
        if not runtime_candidate_less(
            fields,
            indices[unsafe_offset=parent],
            indices[unsafe_offset=child],
            route_kind,
            fallback,
        ):
            break
        var selected = indices[unsafe_offset=parent]
        indices[unsafe_offset=parent] = indices[unsafe_offset=child]
        indices[unsafe_offset=child] = selected
        parent = child


def runtime_candidate_heap_sort(
    fields: Pointer[mut=False, Int64, _],
    indices: Pointer[mut=True, Int64, _],
    count: Int64,
    route_kind: Int64,
    fallback: Bool,
) -> None:
    var start = count // 2
    while start > 0:
        start -= 1
        runtime_candidate_sift_down(
            fields, indices, start, count - 1, route_kind, fallback
        )

    var end = count
    while end > 1:
        end -= 1
        var selected = indices[unsafe_offset=0]
        indices[unsafe_offset=0] = indices[unsafe_offset=end]
        indices[unsafe_offset=end] = selected
        runtime_candidate_sift_down(
            fields, indices, 0, end - 1, route_kind, fallback
        )


@export("prodex_runtime_candidate_plan_batch_v2")
def prodex_runtime_candidate_plan_batch_v2(
    fields: Pointer[mut=False, Int64, _],
    excluded: Pointer[mut=False, Int64, _],
    decision_tags: Pointer[mut=True, Int64, _],
    ready_indices: Pointer[mut=True, Int64, _],
    ready_count: Pointer[mut=True, Int64, _],
    fallback_indices: Pointer[mut=True, Int64, _],
    fallback_count: Pointer[mut=True, Int64, _],
    count: Int64,
    route_kind: Int64,
    inflight_soft_limit: Int64,
    responses_critical_floor_percent: Int64,
) abi("C") -> Int64:
    if count < 0:
        return 1
    if route_kind < 0 or route_kind > 3:
        return 2
    if inflight_soft_limit < 0 or responses_critical_floor_percent < 0:
        return 2

    for index in range(count):
        if (
            runtime_candidate_field(fields, index, 0) < 0
            or runtime_candidate_field(fields, index, 0) > 1
        ):
            return 2
        if (
            runtime_candidate_field(fields, index, 11) < 0
            or runtime_candidate_field(fields, index, 11) > 1
        ):
            return 2
        if (
            runtime_candidate_field(fields, index, 14) < 0
            or runtime_candidate_field(fields, index, 14) > 1
        ):
            return 2
        if (
            runtime_candidate_field(fields, index, 1) < 0
            or runtime_candidate_field(fields, index, 12) < 0
            or runtime_candidate_field(fields, index, 13) < 0
        ):
            return 2
        if (
            runtime_candidate_field(fields, index, 16) < 0
            or runtime_candidate_field(fields, index, 18) < 0
        ):
            return 2
        if (
            runtime_candidate_field(fields, index, 22) < 0
            or runtime_candidate_field(fields, index, 22) > 1
            or runtime_candidate_field(fields, index, 23) < 0
            or runtime_candidate_field(fields, index, 23) > 4
            or excluded[unsafe_offset=index] < 0
            or excluded[unsafe_offset=index] > 1
        ):
            return 2

        var eligible: Int64 = 1 - excluded[unsafe_offset=index]
        var availability: Int64 = RUNTIME_CANDIDATE_AVAILABILITY_READY
        var quota_guard_reason: Int64 = RUNTIME_CANDIDATE_SKIP_NONE
        var ready_skip_reason: Int64 = RUNTIME_CANDIDATE_SKIP_NONE
        var fallback_skip_reason: Int64 = RUNTIME_CANDIDATE_SKIP_NONE
        var inflight_soft_limited = (
            runtime_candidate_field(fields, index, 12) >= inflight_soft_limit
        )
        if eligible == 0:
            availability = RUNTIME_CANDIDATE_AVAILABILITY_UNKNOWN
            ready_skip_reason = RUNTIME_CANDIDATE_SKIP_EXCLUDED
            fallback_skip_reason = RUNTIME_CANDIDATE_SKIP_EXCLUDED
        elif runtime_candidate_field(fields, index, 22) == 1:
            availability = RUNTIME_CANDIDATE_AVAILABILITY_AUTH_INVALID
            ready_skip_reason = RUNTIME_CANDIDATE_SKIP_AUTH_FAILURE
            fallback_skip_reason = RUNTIME_CANDIDATE_SKIP_AUTH_FAILURE
        elif runtime_candidate_field(fields, index, 23) == 3:
            availability = RUNTIME_CANDIDATE_AVAILABILITY_QUOTA_EXHAUSTED
            quota_guard_reason = RUNTIME_CANDIDATE_SKIP_QUOTA_EXHAUSTED
            ready_skip_reason = RUNTIME_CANDIDATE_SKIP_QUOTA_EXHAUSTED
            fallback_skip_reason = RUNTIME_CANDIDATE_SKIP_QUOTA_EXHAUSTED
        elif runtime_candidate_field(fields, index, 0) == 1:
            availability = RUNTIME_CANDIDATE_AVAILABILITY_TRANSIENT_BACKOFF
            ready_skip_reason = RUNTIME_CANDIDATE_SKIP_SELECTION_BACKOFF
        elif runtime_candidate_field(fields, index, 23) == 4:
            availability = RUNTIME_CANDIDATE_AVAILABILITY_UNKNOWN
        if (
            eligible == 1
            and ready_skip_reason == RUNTIME_CANDIDATE_SKIP_NONE
            and inflight_soft_limited
        ):
            ready_skip_reason = RUNTIME_CANDIDATE_SKIP_INFLIGHT
        var decision_offset = index * RUNTIME_CANDIDATE_DECISION_FIELD_COUNT
        decision_tags[unsafe_offset=decision_offset] = eligible
        decision_tags[unsafe_offset=decision_offset + 1] = availability
        decision_tags[unsafe_offset=decision_offset + 2] = quota_guard_reason
        decision_tags[unsafe_offset=decision_offset + 3] = ready_skip_reason
        decision_tags[unsafe_offset=decision_offset + 4] = fallback_skip_reason
        decision_tags[unsafe_offset=decision_offset + 5] = Int64(
            inflight_soft_limited
        )

    var ready_len: Int64 = 0
    for index in range(count):
        if (
            excluded[unsafe_offset=index] == 0
            and runtime_candidate_field(fields, index, 0) == 0
        ):
            ready_indices[unsafe_offset=ready_len] = index
            ready_len += 1
    ready_count[unsafe_offset=0] = ready_len

    var fallback_len: Int64 = 0
    for index in range(count):
        if excluded[unsafe_offset=index] == 0:
            fallback_indices[unsafe_offset=fallback_len] = index
            fallback_len += 1
    fallback_count[unsafe_offset=0] = fallback_len

    runtime_candidate_heap_sort(fields, ready_indices, ready_len, route_kind, False)
    runtime_candidate_heap_sort(fields, fallback_indices, fallback_len, route_kind, True)
    return 0
