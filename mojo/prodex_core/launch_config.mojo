from std.memory import Pointer

from launch_args_common import launch_arg, launch_is, launch_view
from rich_text import rich_view_valid

# Goal status: absent=0, active=1, blocked=2, usageLimited=3,
# paused=4, budgetLimited=5, complete=6, unknown=7.
# Thread status: unknown=0, idle=1, systemError=2, active=3, notLoaded=4.
# Native SystemError is quiescent: Codex's running work and approval/input
# waits take precedence and are reported as Active. Never recover Active.
# Action: defer=0, stop=1, resume goal=2, continue non-goal turn=3.
@export("prodex_launch_in_place_recovery_v2")
def prodex_launch_in_place_recovery_v2(
    abi_version: Int64,
    verified: Int64,
    thread_status: Int64,
    expected_goal: Int64,
    goal_status: Int64,
    budget_available: Int64,
) abi("C") -> Int64:
    if abi_version != 2:
        return -3
    for flag in [verified, expected_goal, budget_available]:
        if flag != 0 and flag != 1:
            return -2
    if goal_status < 0 or goal_status > 7 or thread_status < 0 or thread_status > 4:
        return -2
    if verified == 0 or (thread_status != 1 and thread_status != 2):
        return 0
    if goal_status == 0:
        return 1 if expected_goal == 1 else 3
    if goal_status >= 4 or budget_available == 0:
        return 1
    return 2


# These flags carry field presence/type facts, never a Rust recovery decision.
comptime NATIVE_GOAL_PRESENT: Int64 = 1
comptime NATIVE_BUDGET_PRESENT: Int64 = 2
comptime NATIVE_BUDGET_NULL: Int64 = 4
comptime NATIVE_BUDGET_INTEGER: Int64 = 8
comptime NATIVE_USED_INTEGER: Int64 = 16
comptime NATIVE_EXPECTED_GOAL: Int64 = 32


@export("prodex_launch_native_recovery_wire_v1")
def prodex_launch_native_recovery_wire_v1(
    abi_version: Int64, statuses_address: UInt64, statuses_count: Int64,
    flags: Int64, token_budget: Int64, tokens_used: Int64,
) abi("C") -> Int64:
    if abi_version != 1:
        return -3
    if (
        statuses_count != 2 or statuses_address == 0 or statuses_address % 8 != 0
        or flags < 0 or flags > 63
    ):
        return -2
    for index in range(2):
        var value = launch_arg(statuses_address, 0, Int64(index))
        if value.valid_utf8 == 0:
            if value.address != 0 or value.length != 0:
                return -2
        elif value.valid_utf8 != 1 or not rich_view_valid(launch_view(value), 0x7FFFFFFFFFFFFFFF):
            return -2
    var thread = launch_arg(statuses_address, 0, 0)
    var thread_status: Int64 = 0
    if launch_is["idle"](thread):
        thread_status = 1
    elif launch_is["systemError"](thread):
        thread_status = 2
    elif launch_is["active"](thread):
        thread_status = 3
    elif launch_is["notLoaded"](thread):
        thread_status = 4
    var goal = launch_arg(statuses_address, 0, 1)
    var goal_status: Int64 = 0
    if (flags & NATIVE_GOAL_PRESENT) != 0:
        goal_status = 7
        if launch_is["active"](goal):
            goal_status = 1
        elif launch_is["blocked"](goal):
            goal_status = 2
        elif launch_is["usageLimited"](goal):
            goal_status = 3
        elif launch_is["paused"](goal):
            goal_status = 4
        elif launch_is["budgetLimited"](goal):
            goal_status = 5
        elif launch_is["complete"](goal):
            goal_status = 6
    var budget_available = (flags & NATIVE_BUDGET_PRESENT) == 0 or (flags & NATIVE_BUDGET_NULL) != 0
    if not budget_available:
        budget_available = (
            (flags & NATIVE_BUDGET_INTEGER) != 0 and (flags & NATIVE_USED_INTEGER) != 0
            and token_budget > 0 and tokens_used >= 0 and tokens_used < token_budget
        )
    return prodex_launch_in_place_recovery_v2(
        2, 1, thread_status, Int64((flags & NATIVE_EXPECTED_GOAL) != 0),
        goal_status, Int64(budget_available),
    )


# Usage-limit relaunch planning keeps profile facts in Rust and owns only the
# bounded candidate/fallback precedence here. Output is the selected index.
@export("prodex_launch_usage_limit_recovery_candidate_v1")
def prodex_launch_usage_limit_recovery_candidate_v1(
    abi_version: Int64,
    allow_failed_profile: Int64,
    skip_quota_check: Int64,
    failed_profile_eligible: Int64,
    failed_profile_attempted: Int64,
    failed_profile_ready: Int64,
    candidate_eligible_address: UInt,
    candidate_attempted_address: UInt,
    candidate_count: Int64,
    output_address: UInt,
) abi("C") -> Int64:
    if abi_version != 1:
        return -3
    for flag in [
        allow_failed_profile,
        skip_quota_check,
        failed_profile_eligible,
        failed_profile_attempted,
        failed_profile_ready,
    ]:
        if flag != 0 and flag != 1:
            return -2
    if candidate_count < 0 or candidate_count > 256 or output_address == 0:
        return -2
    if candidate_count > 0 and (
        candidate_eligible_address == 0 or candidate_attempted_address == 0
    ):
        return -2

    var selected = Int64(-1)
    var eligible = Pointer[mut=False, Int64, ImmUntrackedOrigin](
        unsafe_from_address=Int(candidate_eligible_address)
    )
    var attempted = Pointer[mut=False, Int64, ImmUntrackedOrigin](
        unsafe_from_address=Int(candidate_attempted_address)
    )
    for index in range(candidate_count):
        if eligible[unsafe_offset=index] != 0 and eligible[unsafe_offset=index] != 1:
            return -2
        if attempted[unsafe_offset=index] != 0 and attempted[unsafe_offset=index] != 1:
            return -2
        if selected < 0 and eligible[unsafe_offset=index] == 1 and attempted[unsafe_offset=index] == 0:
            selected = index

    if selected < 0 and allow_failed_profile == 1 and failed_profile_eligible == 1 and (
        failed_profile_attempted == 0
        and (skip_quota_check == 1 or failed_profile_ready == 1)
    ):
        selected = candidate_count

    var output = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    output[] = selected
    return 0


# Append-only exit text: the host must not reopen an inline TUI over Codex's
# existing session/usage footer. Only canonical UUIDs may enter the command.
def launch_saved_session_literal(
    output: Pointer[mut=True, UInt8, _], offset: Int64, text: StringSlice
) -> Int64:
    var source = text.unsafe_ptr()
    for i in range(Int64(text.byte_length())):
        output[unsafe_offset=offset + i] = source[unsafe_offset=i]
    return offset + Int64(text.byte_length())


@export("prodex_launch_saved_session_guidance_v1")
def prodex_launch_saved_session_guidance_v1(
    abi: Int64,
    session_address: UInt,
    session_length: Int64,
    output_address: UInt,
    output_capacity: Int64,
) abi("C") -> Int64:
    if abi != 1:
        return -4
    if (
        (session_length != 0 and session_length != 36)
        or (session_length > 0 and session_address == 0)
        or output_address == 0
    ):
        return -1
    if output_capacity < 512:
        return -3
    var session = Pointer[mut=False, UInt8, ImmUntrackedOrigin](
        unsafe_from_address=Int(session_address)
    )
    for i in range(session_length):
        var byte = session[unsafe_offset=i]
        if i == 8 or i == 13 or i == 18 or i == 23:
            if byte != 45:
                return -1
        elif not ((byte >= 48 and byte <= 57) or (byte >= 97 and byte <= 102)):
            return -1
    var output = Pointer[mut=True, UInt8, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    var offset = launch_saved_session_literal(output, 0, StringSlice("\r\nProdex saved session\r\n"))
    if session_length == 36:
        offset = launch_saved_session_literal(output, offset, StringSlice("Session ID: "))
        for i in range(session_length):
            output[unsafe_offset=offset + i] = session[unsafe_offset=i]
        offset += session_length
        offset = launch_saved_session_literal(output, offset, StringSlice("\r\nResume: prodex s "))
        for i in range(session_length):
            output[unsafe_offset=offset + i] = session[unsafe_offset=i]
        offset += session_length
        offset = launch_saved_session_literal(output, offset, StringSlice("\r\n"))
    else:
        offset = launch_saved_session_literal(output, offset, StringSlice(
            "Session ID was not reported by this launch.\r\nResume: prodex s resume\r\n"
        ))
    offset = launch_saved_session_literal(output, offset, StringSlice(
        "The temporary app-server has stopped; its socket is closed.\r\n"
        "Saved conversation and attachments remain available.\r\n"
        "Do not reuse the temporary codex --remote socket.\r\n"
        "Paused goals stay paused until /goal resume.\r\n"
    ))
    return offset
