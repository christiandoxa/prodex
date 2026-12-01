from std.memory import Pointer
from rich_text import rich_view_valid, rich_views_equal
from rich_types import ProdexRichStringView
from runtime_math import INT64_MAX, INT64_MIN

comptime RUNTIME_CANDIDATE_PLAN_FIELD_COUNT: Int64 = 24
comptime RUNTIME_CANDIDATE_PLAN_MAX_COUNT: Int64 = 256
comptime RUNTIME_CANDIDATE_DECISION_FIELD_COUNT_V1: Int64 = 5
comptime RUNTIME_CANDIDATE_DECISION_FIELD_COUNT: Int64 = 6
comptime RICH_MAX_IDENTIFIER_BYTES: Int64 = 4_096
comptime UINT64_MAX: UInt64 = 18446744073709551615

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


def runtime_selection_bool(value: Int64) -> Bool:
    return value == 1


def runtime_selection_duration_is_at_least(
    elapsed_seconds: UInt64,
    elapsed_nanoseconds: UInt64,
    stale_after_seconds: UInt64,
    stale_after_nanoseconds: UInt64,
) -> Bool:
    return elapsed_seconds > stale_after_seconds or (
        elapsed_seconds == stale_after_seconds
        and elapsed_nanoseconds >= stale_after_nanoseconds
    )



@export("prodex_runtime_affinity_selection_plan_v2")
def prodex_runtime_affinity_selection_plan_v2(
    profile_views: Pointer[mut=False, ProdexRichStringView, _],
    route_kind: Int64,
    candidate_name_present: Int64,
    strict_profile_present_for_match: Int64,
    pinned_profile_present_for_match: Int64,
    turn_state_profile_present_for_match: Int64,
    session_profile_present_for_match: Int64,
    compact_session_profile_present: Int64,
    trusted_previous_response_affinity: Int64,
    fresh_fallback_shape_present: Int64,
    previous_response_present: Int64,
    pinned_profile_present: Int64,
    request_turn_state_present: Int64,
    turn_state_profile_present: Int64,
    session_profile_present: Int64,
    saw_inflight_saturation: Int64,
    saw_upstream_failure: Int64,
    previous_response_fresh_fallback_used: Int64,
    reuse_terminal_idle_present: Int64,
    reuse_terminal_idle_ms: UInt64,
    reuse_stale_after_ms: UInt64,
    output: Pointer[mut=True, Int64, _],
) abi("C") -> Int64:
    if route_kind < 0 or route_kind > 3:
        return 1
    for flag in [
        candidate_name_present,
        strict_profile_present_for_match,
        pinned_profile_present_for_match,
        turn_state_profile_present_for_match,
        session_profile_present_for_match,
        compact_session_profile_present,
        trusted_previous_response_affinity,
        fresh_fallback_shape_present,
        previous_response_present,
        pinned_profile_present,
        request_turn_state_present,
        turn_state_profile_present,
        session_profile_present,
        saw_inflight_saturation,
        saw_upstream_failure,
        previous_response_fresh_fallback_used,
        reuse_terminal_idle_present,
    ]:
        if flag != 0 and flag != 1:
            return 1

    for index in range(6):
        if not rich_view_valid(profile_views[unsafe_offset=index].copy(), RICH_MAX_IDENTIFIER_BYTES):
            return 2

    var candidate = profile_views[unsafe_offset=0].copy()
    var strict_profile = profile_views[unsafe_offset=1].copy()
    var pinned_profile = profile_views[unsafe_offset=2].copy()
    var turn_state_profile = profile_views[unsafe_offset=3].copy()
    var session_profile = profile_views[unsafe_offset=4].copy()
    var compact_session_profile = profile_views[unsafe_offset=5].copy()
    var strict_match = False
    if candidate_name_present == 1 and strict_profile_present_for_match == 1:
        strict_match = rich_views_equal(candidate, strict_profile)
    var pinned_match = False
    if candidate_name_present == 1 and pinned_profile_present_for_match == 1:
        pinned_match = rich_views_equal(candidate, pinned_profile)
    var turn_match = False
    if candidate_name_present == 1 and turn_state_profile_present_for_match == 1:
        turn_match = rich_views_equal(candidate, turn_state_profile)
    var session_match = False
    if candidate_name_present == 1 and session_profile_present_for_match == 1:
        session_match = rich_views_equal(candidate, session_profile)
    var compact_session_matches_session = False
    if session_profile_present == 1 and compact_session_profile_present == 1:
        compact_session_matches_session = rich_views_equal(
            session_profile, compact_session_profile
        )
    var trusted = runtime_selection_bool(trusted_previous_response_affinity)
    var no_rotate_affinity: Int64 = 0
    if strict_match:
        no_rotate_affinity = 1
    elif turn_match:
        no_rotate_affinity = 2
    elif trusted and pinned_match:
        no_rotate_affinity = 3
    elif route_kind == 1 and session_match:
        no_rotate_affinity = 4

    var release_quota_affinity = not (
        runtime_selection_bool(fresh_fallback_shape_present)
        or strict_match
        or turn_match
        or (route_kind == 1 and session_match)
    )
    var continuation_priority = (
        runtime_selection_bool(previous_response_present)
        or runtime_selection_bool(pinned_profile_present)
        or runtime_selection_bool(request_turn_state_present)
        or runtime_selection_bool(turn_state_profile_present)
        or runtime_selection_bool(session_profile_present)
    )
    var direct_current_fallback = (
        not continuation_priority
        and not runtime_selection_bool(saw_inflight_saturation)
        and not runtime_selection_bool(saw_upstream_failure)
    )
    var reuse_nonreplayable = (
        runtime_selection_bool(previous_response_present)
        and not runtime_selection_bool(previous_response_fresh_fallback_used)
        and not runtime_selection_bool(request_turn_state_present)
    )
    var reuse_stale = (
        reuse_nonreplayable
        and runtime_selection_bool(reuse_terminal_idle_present)
        and runtime_selection_duration_is_at_least(
            reuse_terminal_idle_ms // 1000,
            (reuse_terminal_idle_ms % 1000) * 1_000_000,
            reuse_stale_after_ms // 1000,
            (reuse_stale_after_ms % 1000) * 1_000_000,
        )
    )
    var wait_owner: Int64 = 0
    if runtime_selection_bool(session_profile_present):
        wait_owner = 4
    if runtime_selection_bool(pinned_profile_present) and trusted:
        wait_owner = 3
    if runtime_selection_bool(turn_state_profile_present):
        wait_owner = 2
    if strict_profile_present_for_match == 1:
        wait_owner = 1
    var noncompact_session_priority = (
        runtime_selection_bool(session_profile_present)
        and not compact_session_matches_session
    )

    output[unsafe_offset=0] = no_rotate_affinity
    output[unsafe_offset=1] = Int64(release_quota_affinity)
    output[unsafe_offset=2] = Int64(continuation_priority)
    output[unsafe_offset=3] = Int64(direct_current_fallback)
    output[unsafe_offset=4] = Int64(reuse_nonreplayable)
    output[unsafe_offset=5] = Int64(reuse_stale)
    output[unsafe_offset=6] = wait_owner
    output[unsafe_offset=7] = Int64(noncompact_session_priority)
    return 0


def runtime_candidate_plan_batch_impl(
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
    decision_field_count: Int64,
) -> Int64:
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
        var decision_offset = index * decision_field_count
        decision_tags[unsafe_offset=decision_offset] = eligible
        decision_tags[unsafe_offset=decision_offset + 1] = availability
        decision_tags[unsafe_offset=decision_offset + 2] = quota_guard_reason
        decision_tags[unsafe_offset=decision_offset + 3] = ready_skip_reason
        decision_tags[unsafe_offset=decision_offset + 4] = fallback_skip_reason
        if decision_field_count == RUNTIME_CANDIDATE_DECISION_FIELD_COUNT:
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


@export("prodex_runtime_candidate_plan_batch")
def prodex_runtime_candidate_plan_batch(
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
    if count > RUNTIME_CANDIDATE_PLAN_MAX_COUNT:
        return 1
    return runtime_candidate_plan_batch_impl(
        fields,
        excluded,
        decision_tags,
        ready_indices,
        ready_count,
        fallback_indices,
        fallback_count,
        count,
        route_kind,
        inflight_soft_limit,
        responses_critical_floor_percent,
        RUNTIME_CANDIDATE_DECISION_FIELD_COUNT_V1,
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
    return runtime_candidate_plan_batch_impl(
        fields,
        excluded,
        decision_tags,
        ready_indices,
        ready_count,
        fallback_indices,
        fallback_count,
        count,
        route_kind,
        inflight_soft_limit,
        responses_critical_floor_percent,
        RUNTIME_CANDIDATE_DECISION_FIELD_COUNT,
    )


comptime RUNTIME_ADAPTIVE_QUALITY_FIELD_COUNT: Int64 = 9
comptime RUNTIME_ADAPTIVE_ROUTING_MAX_COUNT: Int64 = 256
comptime ADAPTIVE_PLAN_REASON_INSUFFICIENT_SAMPLES: Int64 = 0
comptime ADAPTIVE_PLAN_REASON_SHADOW_ONLY: Int64 = 1
comptime ADAPTIVE_PLAN_REASON_ADAPTIVE_ENABLED: Int64 = 2
comptime ADAPTIVE_PLAN_REASON_SHADOW_EXPLORATION: Int64 = 3
comptime ADAPTIVE_PLAN_REASON_ADAPTIVE_EXPLORATION: Int64 = 4


def runtime_adaptive_saturating_add(left: UInt64, right: UInt64) -> UInt64:
    if left > UINT64_MAX - right:
        return UINT64_MAX
    return left + right


def runtime_adaptive_saturating_mul(left: UInt64, right: UInt64) -> UInt64:
    if left == 0 or right == 0:
        return 0
    if left > UINT64_MAX / right:
        return UINT64_MAX
    return left * right


def runtime_adaptive_quality_score(
    samples: UInt64,
    task_completed: UInt64,
    corrective_user_messages: UInt64,
    additional_turns: UInt64,
    previous_response_not_found: UInt64,
    invalid_tool_call_continuation: UInt64,
    errors: UInt64,
    token_savings: UInt64,
    latency_ms_total: UInt64,
) -> Int64:
    var positive = runtime_adaptive_saturating_mul(task_completed, 1_000)
    var savings = token_savings / 100
    if savings > 2_000:
        savings = 2_000
    positive = runtime_adaptive_saturating_add(positive, savings)

    var negative = runtime_adaptive_saturating_mul(
        corrective_user_messages, 1_200
    )
    negative = runtime_adaptive_saturating_add(
        negative, runtime_adaptive_saturating_mul(additional_turns, 200)
    )
    negative = runtime_adaptive_saturating_add(
        negative,
        runtime_adaptive_saturating_mul(previous_response_not_found, 2_000),
    )
    negative = runtime_adaptive_saturating_add(
        negative,
        runtime_adaptive_saturating_mul(invalid_tool_call_continuation, 2_000),
    )
    negative = runtime_adaptive_saturating_add(
        negative, runtime_adaptive_saturating_mul(errors, 1_500)
    )
    var latency = latency_ms_total / 1_000
    if latency > 2_000:
        latency = 2_000
    negative = runtime_adaptive_saturating_add(negative, latency)

    if positive >= negative:
        var difference = positive - negative
        if difference > UInt64(INT64_MAX):
            return INT64_MAX
        return Int64(difference)
    var difference = negative - positive
    if difference >= UInt64(9223372036854775808):
        return INT64_MIN
    return -Int64(difference)


def runtime_adaptive_quality_field(
    fields: Pointer[mut=False, UInt64, _], index: Int64, field: Int64
) -> UInt64:
    return fields[
        unsafe_offset=(index * RUNTIME_ADAPTIVE_QUALITY_FIELD_COUNT) + field
    ]


def runtime_adaptive_seed(value: UInt64) -> UInt64:
    var mixed = value + UInt64(0x9e3779b97f4a7c15)
    mixed = (mixed ^ (mixed >> 30)) * UInt64(0xbf58476d1ce4e5b9)
    mixed = (mixed ^ (mixed >> 27)) * UInt64(0x94d049bb133111eb)
    return mixed ^ (mixed >> 31)


@export("prodex_runtime_gateway_adaptive_plan_v1")
def prodex_runtime_gateway_adaptive_plan_v1(
    quality_fields: Pointer[mut=False, UInt64, _],
    window_present: Pointer[mut=False, Int64, _],
    recommended_index: Pointer[mut=True, Int64, _],
    quality_score_bps: Pointer[mut=True, Int64, _],
    quality_score_present: Pointer[mut=True, Int64, _],
    reason: Pointer[mut=True, Int64, _],
    count: Int64,
    actual_index: Int64,
    shadow_mode: Int64,
    min_samples: UInt64,
    exploration_rate_bps: Int64,
    diagnostic_seed: UInt64,
) abi("C") -> Int64:
    if (
        count < 0
        or count > RUNTIME_ADAPTIVE_ROUTING_MAX_COUNT
        or actual_index < -1
        or actual_index >= count
        or shadow_mode < 0
        or shadow_mode > 1
        or exploration_rate_bps < 0
    ):
        return 1

    recommended_index[unsafe_offset=0] = -1
    quality_score_bps[unsafe_offset=0] = 0
    quality_score_present[unsafe_offset=0] = 0
    reason[unsafe_offset=0] = ADAPTIVE_PLAN_REASON_INSUFFICIENT_SAMPLES

    if count > 0 and exploration_rate_bps > 0:
        if (
            runtime_adaptive_seed(diagnostic_seed) % 10_000
            < UInt64(exploration_rate_bps)
        ):
            var selected = Int64(
                runtime_adaptive_seed(
                    diagnostic_seed ^ UInt64(0x9e3779b97f4a7c15)
                ) % UInt64(count)
            )
            if count > 1 and selected == actual_index:
                selected = (selected + 1) % count
            recommended_index[unsafe_offset=0] = selected
            if shadow_mode == 1:
                reason[unsafe_offset=0] = ADAPTIVE_PLAN_REASON_SHADOW_EXPLORATION
            else:
                reason[unsafe_offset=0] = ADAPTIVE_PLAN_REASON_ADAPTIVE_EXPLORATION
            return 0

    var best_index: Int64 = -1
    var best_score = INT64_MIN
    for index in range(count):
        var present = window_present[unsafe_offset=index]
        if present < 0 or present > 1:
            return 2
        if present == 1 and runtime_adaptive_quality_field(
            quality_fields, index, 0
        ) >= min_samples:
            var score = runtime_adaptive_quality_score(
                runtime_adaptive_quality_field(quality_fields, index, 0),
                runtime_adaptive_quality_field(quality_fields, index, 1),
                runtime_adaptive_quality_field(quality_fields, index, 2),
                runtime_adaptive_quality_field(quality_fields, index, 3),
                runtime_adaptive_quality_field(quality_fields, index, 4),
                runtime_adaptive_quality_field(quality_fields, index, 5),
                runtime_adaptive_quality_field(quality_fields, index, 6),
                runtime_adaptive_quality_field(quality_fields, index, 7),
                runtime_adaptive_quality_field(quality_fields, index, 8),
            )
            if best_index == -1 or score > best_score:
                best_index = index
                best_score = score

    if best_index == -1:
        return 0
    recommended_index[unsafe_offset=0] = best_index
    quality_score_bps[unsafe_offset=0] = best_score
    quality_score_present[unsafe_offset=0] = 1
    if shadow_mode == 1:
        reason[unsafe_offset=0] = ADAPTIVE_PLAN_REASON_SHADOW_ONLY
    else:
        reason[unsafe_offset=0] = ADAPTIVE_PLAN_REASON_ADAPTIVE_ENABLED
    return 0
