# Quota watch layout, filtering, and snapshot decisions.

from std.memory import Pointer

comptime QUOTA_WATCH_ABI_VERSION: Int64 = 1
comptime QUOTA_WATCH_INVALID: Int64 = 1

comptime WATCH_ACTION_UP: Int64 = 0
comptime WATCH_ACTION_DOWN: Int64 = 1
comptime WATCH_ACTION_SORT: Int64 = 2
comptime WATCH_ACTION_FILTER: Int64 = 3
comptime WATCH_ACTION_UPDATE: Int64 = 4
comptime WATCH_ACTION_QUIT: Int64 = 5

comptime WATCH_OUTCOME_CONTINUE: Int64 = 0
comptime WATCH_OUTCOME_SORT: Int64 = 1
comptime WATCH_OUTCOME_FILTER: Int64 = 2
comptime WATCH_OUTCOME_UPDATE: Int64 = 3
comptime WATCH_OUTCOME_QUIT: Int64 = 4

comptime WATCH_FILTER_ALL: Int64 = 0
comptime WATCH_FILTER_OPENAI: Int64 = 1
comptime WATCH_FILTER_GEMINI: Int64 = 2
comptime WATCH_FILTER_ANTHROPIC: Int64 = 3
comptime WATCH_FILTER_COPILOT: Int64 = 4
comptime WATCH_FILTER_KIRO: Int64 = 5
comptime WATCH_FILTER_DEEPSEEK: Int64 = 6
comptime WATCH_FILTER_LOCAL: Int64 = 7
comptime WATCH_FILTER_AGY: Int64 = 8

comptime WATCH_SNAPSHOT_OPENAI: Int64 = 0
comptime WATCH_SNAPSHOT_GEMINI: Int64 = 1
comptime WATCH_SNAPSHOT_COPILOT: Int64 = 2
comptime WATCH_SNAPSHOT_EXTERNAL: Int64 = 3
comptime WATCH_SNAPSHOT_NONE: Int64 = 4


comptime WATCH_SNAPSHOT_USE_NEXT: Int64 = 0
comptime WATCH_SNAPSHOT_KEEP_PREVIOUS: Int64 = 1
comptime WATCH_SNAPSHOT_MERGE_REPORTS: Int64 = 2
def quota_watch_write_i64(address: UInt64, offset: Int64, value: Int64):
    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(address)
    )
    output[unsafe_offset=offset] = value


def quota_watch_ascii_lower(value: UInt8) -> UInt8:
    if value >= 65 and value <= 90:
        return value + 32
    return value


def quota_watch_text_contains(
    address: UInt64,
    length: Int64,
    expected: StringSlice,
) -> Bool:
    if length <= 0 or address == 0:
        return False
    var expected_length = Int64(expected.byte_length())
    if expected_length <= 0 or expected_length > length:
        return expected_length == 0
    var source = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
        unsafe_from_address=Int(address)
    )
    var target = expected.unsafe_ptr()
    for start in range(length - expected_length + 1):
        var matched = True
        for offset in range(expected_length):
            if quota_watch_ascii_lower(source[unsafe_offset=start + offset]) != quota_watch_ascii_lower(
                target[unsafe_offset=offset]
            ):
                matched = False
                break
        if matched:
            return True
    return False


def quota_watch_text_starts_at(
    address: UInt64,
    length: Int64,
    start: Int64,
    expected: StringSlice,
) -> Bool:
    if start < 0 or start > length:
        return False
    var expected_length = Int64(expected.byte_length())
    if expected_length > length - start:
        return False
    var source = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
        unsafe_from_address=Int(address)
    )
    var target = expected.unsafe_ptr()
    for offset in range(expected_length):
        if quota_watch_ascii_lower(source[unsafe_offset=start + offset]) != quota_watch_ascii_lower(
            target[unsafe_offset=offset]
        ):
            return False
    return True


def quota_watch_text_equal(
    address: UInt64,
    length: Int64,
    expected: StringSlice,
) -> Bool:
    var expected_length = Int64(expected.byte_length())
    if length != expected_length or (length > 0 and address == 0):
        return False
    return quota_watch_text_starts_at(address, length, 0, expected)


@export("prodex_quota_watch_filter_matches_v1")
def prodex_quota_watch_filter_matches_v1(
    abi_version: Int64,
    filter_kind: Int64,
    snapshot_kind: Int64,
    auth_address: UInt64,
    auth_length: Int64,
    provider_address: UInt64,
    provider_length: Int64,
    result_address: UInt64,
) abi("C") -> Int64:
    if abi_version != QUOTA_WATCH_ABI_VERSION:
        return 4
    if (
        filter_kind < WATCH_FILTER_ALL
        or filter_kind > WATCH_FILTER_AGY
        or snapshot_kind < WATCH_SNAPSHOT_OPENAI
        or snapshot_kind > WATCH_SNAPSHOT_NONE
        or auth_length < 0
        or provider_length < 0
        or (auth_length > 0 and auth_address == 0)
        or (provider_length > 0 and provider_address == 0)
        or result_address == 0
    ):
        return QUOTA_WATCH_INVALID
    var matches = filter_kind == WATCH_FILTER_ALL
    if not matches and filter_kind == WATCH_FILTER_OPENAI:
        matches = snapshot_kind == WATCH_SNAPSHOT_OPENAI or quota_watch_text_equal(
            auth_address, auth_length, StringSlice("chatgpt")
        )
    elif not matches and filter_kind == WATCH_FILTER_GEMINI:
        matches = snapshot_kind == WATCH_SNAPSHOT_GEMINI or quota_watch_text_equal(
            auth_address, auth_length, StringSlice("gemini")
        )
    elif not matches and filter_kind == WATCH_FILTER_ANTHROPIC:
        matches = quota_watch_text_equal(auth_address, auth_length, StringSlice("anthropic"))
    elif not matches and filter_kind == WATCH_FILTER_COPILOT:
        matches = snapshot_kind == WATCH_SNAPSHOT_COPILOT or quota_watch_text_equal(
            auth_address, auth_length, StringSlice("copilot")
        )
    elif not matches and filter_kind == WATCH_FILTER_KIRO:
        matches = quota_watch_text_equal(auth_address, auth_length, StringSlice("kiro"))
    elif not matches and filter_kind == WATCH_FILTER_DEEPSEEK:
        matches = quota_watch_text_equal(auth_address, auth_length, StringSlice("deepseek-key"))
        if not matches and snapshot_kind == WATCH_SNAPSHOT_EXTERNAL:
            matches = quota_watch_text_equal(
                provider_address, provider_length, StringSlice("deepseek")
            )
    elif not matches and filter_kind == WATCH_FILTER_LOCAL:
        matches = quota_watch_text_equal(auth_address, auth_length, StringSlice("local"))
        if not matches and snapshot_kind == WATCH_SNAPSHOT_EXTERNAL:
            matches = quota_watch_text_equal(
                provider_address, provider_length, StringSlice("local openai-compatible")
            )
    quota_watch_write_i64(result_address, 0, Int64(1) if matches else Int64(0))
    return 0


@export("prodex_quota_watch_key_action_v1")
def prodex_quota_watch_key_action_v1(
    abi_version: Int64,
    key_kind: Int64,
    char_code: Int64,
    control: Int64,
    result_address: UInt64,
) abi("C") -> Int64:
    if (
        abi_version != QUOTA_WATCH_ABI_VERSION
        or key_kind < 0
        or key_kind > 4
        or char_code < 0
        or control < 0
        or control > 1
        or result_address == 0
    ):
        return 4 if abi_version != QUOTA_WATCH_ABI_VERSION else QUOTA_WATCH_INVALID
    var action: Int64 = -1
    if key_kind == 1 or (key_kind == 2 and (char_code == 113 or char_code == 81)):
        action = WATCH_ACTION_QUIT
    elif key_kind == 2 and control == 1 and (char_code == 99 or char_code == 122):
        action = WATCH_ACTION_QUIT
    elif key_kind == 3:
        action = WATCH_ACTION_DOWN
    elif key_kind == 4:
        action = WATCH_ACTION_UP
    elif key_kind == 2 and char_code == 106:
        action = WATCH_ACTION_DOWN
    elif key_kind == 2 and char_code == 107:
        action = WATCH_ACTION_UP
    elif key_kind == 2 and char_code == 115:
        action = WATCH_ACTION_SORT
    elif key_kind == 2 and char_code == 102:
        action = WATCH_ACTION_FILTER
    elif key_kind == 2 and (char_code == 117 or char_code == 85):
        action = WATCH_ACTION_UPDATE
    quota_watch_write_i64(result_address, 0, action)
    return 0


@export("prodex_quota_watch_action_v1")
def prodex_quota_watch_action_v1(
    abi_version: Int64,
    action: Int64,
    scroll_offset: Int64,
    max_scroll_offset: Int64,
    output_address: UInt64,
) abi("C") -> Int64:
    if abi_version != QUOTA_WATCH_ABI_VERSION:
        return 4
    if (
        action < WATCH_ACTION_UP
        or action > WATCH_ACTION_QUIT
        or scroll_offset < 0
        or max_scroll_offset < 0
        or output_address == 0
    ):
        return QUOTA_WATCH_INVALID
    var outcome: Int64 = WATCH_OUTCOME_CONTINUE
    var next_offset = scroll_offset
    if action == WATCH_ACTION_UP:
        if next_offset > 0:
            next_offset -= 1
    elif action == WATCH_ACTION_DOWN:
        if next_offset < max_scroll_offset:
            next_offset += 1
    elif action == WATCH_ACTION_SORT:
        outcome = WATCH_OUTCOME_SORT
    elif action == WATCH_ACTION_FILTER:
        outcome = WATCH_OUTCOME_FILTER
    elif action == WATCH_ACTION_UPDATE:
        outcome = WATCH_OUTCOME_UPDATE
    elif action == WATCH_ACTION_QUIT:
        outcome = WATCH_OUTCOME_QUIT
    quota_watch_write_i64(output_address, 0, outcome)
    quota_watch_write_i64(output_address, 1, next_offset)
    return 0


@export("prodex_quota_watch_merge_v1")
def prodex_quota_watch_merge_v1(
    abi_version: Int64,
    previous_kind: Int64,
    next_kind: Int64,
    output_address: UInt64,
) abi("C") -> Int64:
    if abi_version != QUOTA_WATCH_ABI_VERSION:
        return 4
    if (
        previous_kind < 0
        or previous_kind > 3
        or next_kind < 0
        or next_kind > 3
        or output_address == 0
    ):
        return QUOTA_WATCH_INVALID
    var plan = WATCH_SNAPSHOT_USE_NEXT
    if previous_kind == 1 and next_kind == 1:
        plan = WATCH_SNAPSHOT_MERGE_REPORTS
    elif previous_kind == 1 and next_kind == 3:
        plan = WATCH_SNAPSHOT_KEEP_PREVIOUS
    quota_watch_write_i64(output_address, 0, plan)
    return 0


@export("prodex_quota_watch_preserve_v1")
def prodex_quota_watch_preserve_v1(
    abi_version: Int64,
    previous_success: Int64,
    current_success: Int64,
    current_auth_error: Int64,
    same_profile: Int64,
    same_auth: Int64,
    result_address: UInt64,
) abi("C") -> Int64:
    if abi_version != QUOTA_WATCH_ABI_VERSION:
        return 4
    if (
        previous_success < 0
        or previous_success > 1
        or current_success < 0
        or current_success > 1
        or current_auth_error < 0
        or current_auth_error > 1
        or same_profile < 0
        or same_profile > 1
        or same_auth < 0
        or same_auth > 1
        or result_address == 0
    ):
        return QUOTA_WATCH_INVALID
    var preserve = previous_success == 1 and current_success == 0 and current_auth_error == 0
    preserve = preserve and same_profile == 1 and same_auth == 1
    quota_watch_write_i64(result_address, 0, Int64(1) if preserve else Int64(0))
    return 0
