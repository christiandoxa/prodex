from std.memory import Pointer
from runtime_math import INT64_MAX, INT64_MIN

comptime UINT32_MAX: Int64 = 4_294_967_295


def runtime_health_saturating_sub(left: Int64, right: Int64) -> Int64:
    if right > 0 and left < INT64_MIN + right:
        return INT64_MIN
    if right < 0 and left > INT64_MAX + right:
        return INT64_MAX
    return left - right


comptime RUNTIME_HEALTH_SCALAR_ABI_VERSION: Int64 = 1
comptime RUNTIME_HEALTH_SCALAR_BACKOFF_SORT_KEY: Int64 = 4
comptime RUNTIME_HEALTH_SCALAR_SCORE_RETAIN: Int64 = 8
comptime RUNTIME_HEALTH_SCALAR_SCORE_REPLACE: Int64 = 9
comptime RUNTIME_HEALTH_SCALAR_SCORE_CLEAR: Int64 = 10
comptime RUNTIME_HEALTH_SCALAR_BACKOFF_RETAIN: Int64 = 12
comptime RUNTIME_HEALTH_SCALAR_BACKOFF_UPDATE_RETAIN: Int64 = 13
comptime RUNTIME_HEALTH_SCALAR_BACKOFF_MERGE: Int64 = 14
comptime RUNTIME_HEALTH_SCALAR_ROUTE_CIRCUIT_RETAIN: Int64 = 17
comptime RUNTIME_HEALTH_SCALAR_RETRY_BACKOFF_PLAN: Int64 = 18
comptime RUNTIME_HEALTH_SCALAR_TRANSPORT_BACKOFF_PLAN: Int64 = 19

def runtime_health_active_until(until: Int64, now: Int64) -> Int64:
    return until if until > now else -1

@export("prodex_runtime_health_scalar_v1")
def prodex_runtime_health_scalar_v1(
    abi_version: Int64,
    operation: Int64,
    fields_address: UInt,
    field_count: Int64,
    output_address: UInt,
    output_count: Int64,
) abi("C") -> Int64:
    if abi_version != RUNTIME_HEALTH_SCALAR_ABI_VERSION:
        return 4
    if field_count < 0 or field_count > 16 or output_count < 1 or output_count > 4:
        return 1
    if fields_address == 0 or output_address == 0:
        return 1
    var fields = Pointer[mut=False, Int64, ImmUntrackedOrigin](
        unsafe_from_address=Int(fields_address)
    )
    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    for index in range(output_count):
        output[unsafe_offset=index] = 0

    if operation == RUNTIME_HEALTH_SCALAR_SCORE_RETAIN:
        if field_count != 4:
            return 1
        if fields[unsafe_offset=0] < 0 or fields[unsafe_offset=0] > 1:
            return 2
        var retention = fields[unsafe_offset=3]
        if retention < 0:
            retention = 0
        var now = fields[unsafe_offset=2]
        var oldest_allowed = runtime_health_saturating_sub(now, retention)
        output[unsafe_offset=0] = Int64(
            fields[unsafe_offset=0] == 1
            and fields[unsafe_offset=1] >= oldest_allowed
        )
        return 0

    if operation == RUNTIME_HEALTH_SCALAR_SCORE_REPLACE:
        if field_count != 5:
            return 1
        var current_present = fields[unsafe_offset=0]
        var current_score = fields[unsafe_offset=1]
        var incoming_score = fields[unsafe_offset=3]
        if (
            current_present < 0
            or current_present > 1
            or current_score < 0
            or current_score > UINT32_MAX
            or incoming_score < 0
            or incoming_score > UINT32_MAX
        ):
            return 2
        if current_present == 0:
            output[unsafe_offset=0] = 1
            return 0
        var current_updated = fields[unsafe_offset=2]
        var incoming_updated = fields[unsafe_offset=4]
        output[unsafe_offset=0] = Int64(
            incoming_updated > current_updated
            or (
                incoming_updated == current_updated
                and (
                    (incoming_score == 0 and current_score != 0)
                    or (
                        incoming_score != 0
                        and current_score != 0
                        and incoming_score > current_score
                    )
                )
            )
        )
        return 0

    if operation == RUNTIME_HEALTH_SCALAR_SCORE_CLEAR:
        if field_count != 2:
            return 1
        if (
            fields[unsafe_offset=0] < 0
            or fields[unsafe_offset=0] > 1
            or fields[unsafe_offset=1] < 0
            or fields[unsafe_offset=1] > UINT32_MAX
        ):
            return 2
        output[unsafe_offset=0] = Int64(
            fields[unsafe_offset=0] == 1 and fields[unsafe_offset=1] != 0
        )
        return 0

    if operation == RUNTIME_HEALTH_SCALAR_BACKOFF_RETAIN:
        if field_count != 3:
            return 1
        if fields[unsafe_offset=0] < 0 or fields[unsafe_offset=0] > 1:
            return 2
        output[unsafe_offset=0] = Int64(
            fields[unsafe_offset=0] == 1
            and fields[unsafe_offset=1] > fields[unsafe_offset=2]
        )
        return 0

    if operation == RUNTIME_HEALTH_SCALAR_BACKOFF_UPDATE_RETAIN:
        if field_count != 4:
            return 1
        if fields[unsafe_offset=0] < 0 or fields[unsafe_offset=0] > 1:
            return 2
        var retention = fields[unsafe_offset=3]
        if retention < 0:
            retention = 0
        var now = fields[unsafe_offset=2]
        var oldest_seconds = runtime_health_saturating_sub(now, retention)
        var oldest_update: Int64
        if oldest_seconds > 0 and oldest_seconds > INT64_MAX / 1000:
            oldest_update = INT64_MAX
        elif oldest_seconds < 0 and oldest_seconds < INT64_MIN / 1000:
            oldest_update = INT64_MIN
        else:
            oldest_update = oldest_seconds * 1000
        output[unsafe_offset=0] = Int64(
            fields[unsafe_offset=0] == 1
            and fields[unsafe_offset=1] >= oldest_update
        )
        return 0

    if operation == RUNTIME_HEALTH_SCALAR_BACKOFF_MERGE:
        if field_count != 5:
            return 1
        for index in [0, 2, 4]:
            if fields[unsafe_offset=index] < 0 or fields[unsafe_offset=index] > 1:
                return 2
        var existing_update_present = fields[unsafe_offset=0] == 1
        var incoming_update_present = fields[unsafe_offset=2] == 1
        var incoming_value_present = fields[unsafe_offset=4] == 1
        var incoming_is_newer = (
            incoming_update_present
            and (
                not existing_update_present
                or fields[unsafe_offset=3] >= fields[unsafe_offset=1]
            )
        )
        if incoming_is_newer:
            output[unsafe_offset=0] = 1 if incoming_value_present else 2
        elif (
            not existing_update_present
            and not incoming_update_present
            and incoming_value_present
        ):
            output[unsafe_offset=0] = 1
        else:
            output[unsafe_offset=0] = 0
        return 0

    if operation == RUNTIME_HEALTH_SCALAR_ROUTE_CIRCUIT_RETAIN:
        if field_count != 3:
            return 1
        var health_score = fields[unsafe_offset=2]
        if health_score < 0 or health_score > UINT32_MAX:
            return 2
        output[unsafe_offset=0] = Int64(
            fields[unsafe_offset=0] > fields[unsafe_offset=1]
            or health_score > 0
        )
        return 0

    if operation == RUNTIME_HEALTH_SCALAR_RETRY_BACKOFF_PLAN:
        if field_count != 3 or output_count != 2:
            return 1
        var retry_after = fields[unsafe_offset=0]
        var default_seconds = fields[unsafe_offset=1]
        var now = fields[unsafe_offset=2]
        if retry_after < 0 or default_seconds < 0:
            return 2
        var seconds = max(default_seconds, retry_after)
        var until: Int64
        if seconds > 0 and now > INT64_MAX - seconds:
            until = INT64_MAX
        elif seconds > 0 and now < INT64_MIN + seconds and now < 0:
            # Positive seconds cannot underflow; keep the branch explicit for ABI safety.
            until = now + seconds
        else:
            until = now + seconds
        output[unsafe_offset=0] = seconds
        output[unsafe_offset=1] = until
        return 0

    if operation == RUNTIME_HEALTH_SCALAR_TRANSPORT_BACKOFF_PLAN:
        if field_count != 4 or output_count != 2:
            return 1
        var existing_remaining = fields[unsafe_offset=0]
        var minimum = fields[unsafe_offset=1]
        var maximum = fields[unsafe_offset=2]
        var now = fields[unsafe_offset=3]
        if (
            existing_remaining < 0
            or minimum < 0
            or maximum < minimum
        ):
            return 2
        var seconds = minimum
        if existing_remaining > 0:
            var doubled: Int64
            if existing_remaining > INT64_MAX / 2:
                doubled = INT64_MAX
            else:
                doubled = existing_remaining * 2
            seconds = min(max(doubled, minimum), maximum)
        var until: Int64
        if seconds > 0 and now > INT64_MAX - seconds:
            until = INT64_MAX
        else:
            until = now + seconds
        output[unsafe_offset=0] = seconds
        output[unsafe_offset=1] = until
        return 0

    if operation == RUNTIME_HEALTH_SCALAR_BACKOFF_SORT_KEY:
        if field_count != 4 or output_count != 4:
            return 1
        var circuit = runtime_health_active_until(fields[unsafe_offset=0], fields[unsafe_offset=3])
        var transport = runtime_health_active_until(fields[unsafe_offset=1], fields[unsafe_offset=3])
        var retry = runtime_health_active_until(fields[unsafe_offset=2], fields[unsafe_offset=3])
        if circuit < 0 and transport < 0 and retry < 0:
            return 0
        if circuit >= 0 and transport < 0 and retry < 0:
            output[unsafe_offset=0] = 1
            output[unsafe_offset=1] = circuit
            return 0
        if circuit < 0 and transport >= 0 and retry < 0:
            output[unsafe_offset=0] = 2
            output[unsafe_offset=1] = transport
            return 0
        if circuit < 0 and transport < 0 and retry >= 0:
            output[unsafe_offset=0] = 3
            output[unsafe_offset=1] = retry
            return 0
        if circuit >= 0 and transport >= 0 and retry < 0:
            output[unsafe_offset=0] = 4
            output[unsafe_offset=1] = min(circuit, transport)
            output[unsafe_offset=2] = max(circuit, transport)
            return 0
        if circuit >= 0 and transport < 0 and retry >= 0:
            output[unsafe_offset=0] = 5
            output[unsafe_offset=1] = min(circuit, retry)
            output[unsafe_offset=2] = max(circuit, retry)
            return 0
        if circuit < 0 and transport >= 0 and retry >= 0:
            output[unsafe_offset=0] = 6
            output[unsafe_offset=1] = min(transport, retry)
            output[unsafe_offset=2] = max(transport, retry)
            return 0
        output[unsafe_offset=0] = 7
        output[unsafe_offset=1] = min(circuit, min(transport, retry))
        output[unsafe_offset=2] = max(circuit, max(transport, retry))
        output[unsafe_offset=3] = retry
        return 0

    return 1
