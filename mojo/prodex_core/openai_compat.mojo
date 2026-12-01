from std.collections import Array

from std.memory import Pointer

from rich_text import rich_trim_bounds, rich_view_matches_literal, rich_view_ptr, rich_view_valid
from rich_types import ProdexRichStringView

comptime PRODEX_RICH_ABI_VERSION: Int64 = 6
comptime OPENAI_COMPAT_KERNEL_MAX_BYTES: Int64 = 4_194_304
comptime OPENAI_COMPAT_STATUS_OK: Int64 = 0
comptime OPENAI_COMPAT_STATUS_INVALID: Int64 = 1
comptime OPENAI_COMPAT_STATUS_UTF8: Int64 = 2
comptime OPENAI_COMPAT_STATUS_CAPACITY: Int64 = 3
comptime OPENAI_COMPAT_STATUS_ABI: Int64 = 4
comptime OPENAI_COMPAT_STATUS_REJECTED: Int64 = 5

comptime OPENAI_COMPAT_VALIDATE_REQUEST: Int64 = 1
comptime OPENAI_COMPAT_PARAMETER_SUPPORT: Int64 = 2
comptime OPENAI_COMPAT_REQUEST_MESSAGE: Int64 = 3
comptime OPENAI_COMPAT_OUTPUT_TEXT: Int64 = 4
comptime OPENAI_COMPAT_RESPONSE_USAGE: Int64 = 5
comptime OPENAI_COMPAT_SPLIT_TOOL_NAME: Int64 = 6

comptime OPENAI_COMPAT_SYSTEM_MESSAGE: Int64 = 1
comptime OPENAI_COMPAT_USER_MESSAGE: Int64 = 2
comptime OPENAI_COMPAT_ROLE_MESSAGE: Int64 = 3
comptime OPENAI_COMPAT_FUNCTION_CALL_MESSAGE: Int64 = 4
comptime OPENAI_COMPAT_FUNCTION_CALL_OUTPUT_MESSAGE: Int64 = 5

comptime OPENAI_COMPAT_FUNCTION_CALL_ARGUMENTS_DELTA_EVENT: Int64 = 3


@fieldwise_init
struct ProdexOpenAiCompatKernelInput(Copyable):
    var operation: Int64
    var message_kind: Int64
    var stream_kind: Int64
    var has_messages: Int64
    var has_response_format: Int64
    var has_reasoning: Int64
    var has_previous_response_id: Int64
    var has_text_format: Int64
    var n_gt_one: Int64
    var has_metadata: Int64
    var has_safety_identifier: Int64
    var has_web_search_options: Int64
    var tools_non_function: Int64
    var tool_choice_invalid: Int64
    var parallel_tool_calls_false: Int64
    var has_logprobs: Int64
    var has_top_logprobs: Int64
    var has_stop_sequences: Int64
    var input_custom_tool: Int64
    var input_non_text: Int64
    var input_tokens: UInt64
    var output_tokens: UInt64
    var total_tokens: UInt64
    var created_at: UInt64
    var total_tokens_present: Int64
    var provider_present: Int64
    var role_present: Int64
    var text_present: Int64
    var call_id_present: Int64
    var namespace_present: Int64
    var name_present: Int64
    var arguments_present: Int64
    var delta_present: Int64
    var response_id_present: Int64
    var model_present: Int64
    var output_present: Int64
    var usage_present: Int64
    var stream_tool_call_present: Int64
    var stream_text_present: Int64
    var stream_finished: Int64
    var provider: ProdexRichStringView
    var role: ProdexRichStringView
    var text: ProdexRichStringView
    var call_id: ProdexRichStringView
    var namespace: ProdexRichStringView
    var name: ProdexRichStringView
    var arguments: ProdexRichStringView
    var delta: ProdexRichStringView
    var response_id: ProdexRichStringView
    var model: ProdexRichStringView
    var output: ProdexRichStringView
    var usage: ProdexRichStringView


@fieldwise_init
struct OpenAiCompatWriter(Copyable):
    var output: Pointer[mut=True, UInt8, MutUntrackedOrigin]
    var capacity: Int64
    var written: Int64
    var measuring: Bool


def openai_compat_put_byte(
    writer: Pointer[mut=True, OpenAiCompatWriter, _], value: UInt8
) -> Bool:
    if writer[].written < 0 or writer[].written == 0x7FFFFFFFFFFFFFFF:
        return False
    if not writer[].measuring:
        if writer[].written >= writer[].capacity:
            return False
        writer[].output[unsafe_offset=writer[].written] = value
    writer[].written += 1
    return True


def openai_compat_put_literal(
    writer: Pointer[mut=True, OpenAiCompatWriter, _], value: StringSlice
) -> Bool:
    var ptr = value.unsafe_ptr()
    for index in range(Int64(value.byte_length())):
        if not openai_compat_put_byte(writer, ptr[unsafe_offset=index]):
            return False
    return True


def openai_compat_put_view(
    writer: Pointer[mut=True, OpenAiCompatWriter, _], view: ProdexRichStringView
) -> Bool:
    if view.len == 0:
        return True
    var ptr = rich_view_ptr(view)
    for index in range(Int64(view.len)):
        if not openai_compat_put_byte(writer, ptr[unsafe_offset=index]):
            return False
    return True


def openai_compat_put_view_range(
    writer: Pointer[mut=True, OpenAiCompatWriter, _],
    view: ProdexRichStringView,
    start: Int64,
    end: Int64,
) -> Bool:
    if start < 0 or end < start or end > Int64(view.len):
        return False
    if start == end:
        return True
    var ptr = rich_view_ptr(view)
    for index in range(start, end):
        if not openai_compat_put_byte(writer, ptr[unsafe_offset=index]):
            return False
    return True


def openai_compat_put_hex_byte(
    writer: Pointer[mut=True, OpenAiCompatWriter, _], value: UInt8
) -> Bool:
    var high = (value >> 4) & 15
    var low = value & 15
    if high < 10:
        high += 48
    else:
        high += 87
    if low < 10:
        low += 48
    else:
        low += 87
    return openai_compat_put_byte(writer, high) and openai_compat_put_byte(writer, low)


def openai_compat_put_json_escaped_range(
    writer: Pointer[mut=True, OpenAiCompatWriter, _],
    view: ProdexRichStringView,
    start: Int64,
    end: Int64,
) -> Bool:
    if start < 0 or end < start or end > Int64(view.len):
        return False
    if start == end:
        return True
    var ptr = rich_view_ptr(view)
    for index in range(start, end):
        var value = ptr[unsafe_offset=index]
        if value == 34 or value == 92:
            if not openai_compat_put_byte(writer, 92) or not openai_compat_put_byte(writer, value):
                return False
        elif value == 8:
            if not openai_compat_put_literal(writer, StringSlice('\\b')):
                return False
        elif value == 9:
            if not openai_compat_put_literal(writer, StringSlice('\\t')):
                return False
        elif value == 10:
            if not openai_compat_put_literal(writer, StringSlice('\\n')):
                return False
        elif value == 12:
            if not openai_compat_put_literal(writer, StringSlice('\\f')):
                return False
        elif value == 13:
            if not openai_compat_put_literal(writer, StringSlice('\\r')):
                return False
        elif value < 32:
            if not openai_compat_put_literal(writer, StringSlice('\\u00')):
                return False
            if not openai_compat_put_hex_byte(writer, value):
                return False
        elif not openai_compat_put_byte(writer, value):
            return False
    return True


def openai_compat_put_json_string(
    writer: Pointer[mut=True, OpenAiCompatWriter, _], view: ProdexRichStringView
) -> Bool:
    return (
        openai_compat_put_byte(writer, 34)
        and openai_compat_put_json_escaped_range(writer, view, 0, Int64(view.len))
        and openai_compat_put_byte(writer, 34)
    )


def openai_compat_put_u64(
    writer: Pointer[mut=True, OpenAiCompatWriter, _], value: UInt64
) -> Bool:
    if value == 0:
        return openai_compat_put_byte(writer, 48)
    var divisor: UInt64 = 1
    while value / divisor >= 10:
        divisor *= 10
    var remaining = value
    while divisor > 0:
        if not openai_compat_put_byte(writer, UInt8(remaining / divisor) + 48):
            return False
        remaining %= divisor
        divisor /= 10
    return True


def openai_compat_put_default_json_string(
    writer: Pointer[mut=True, OpenAiCompatWriter, _],
    present: Int64,
    view: ProdexRichStringView,
    default_value: StringSlice,
) -> Bool:
    if present == 1:
        return openai_compat_put_json_string(writer, view)
    return (
        openai_compat_put_byte(writer, 34)
        and openai_compat_put_literal(writer, default_value)
        and openai_compat_put_byte(writer, 34)
    )


def openai_compat_put_parameter(
    writer: Pointer[mut=True, OpenAiCompatWriter, _],
    provider: ProdexRichStringView,
    field: StringSlice,
    reason_suffix: StringSlice,
) -> Bool:
    return (
        openai_compat_put_literal(writer, field)
        and openai_compat_put_byte(writer, 0)
        and openai_compat_put_view(writer, provider)
        and openai_compat_put_literal(writer, reason_suffix)
        and openai_compat_put_byte(writer, 0x1E)
    )


def openai_compat_provider_is_deepseek(provider: ProdexRichStringView) -> Bool:
    return rich_view_matches_literal['DeepSeek'](provider, False)


def openai_compat_provider_is_gemini(provider: ProdexRichStringView) -> Bool:
    return rich_view_matches_literal['Gemini'](provider, False)


def openai_compat_write_gemini_parameters(
    writer: Pointer[mut=True, OpenAiCompatWriter, _],
    provider: ProdexRichStringView,
) -> Bool:
    return openai_compat_put_parameter(
        writer,
        provider,
        StringSlice('response_format.type'),
        StringSlice(' v1 translator supports only text, json_object, and json_schema response formats'),
    )


def openai_compat_write_deepseek_parameters(
    writer: Pointer[mut=True, OpenAiCompatWriter, _],
    provider: ProdexRichStringView,
) -> Bool:
    return (
        openai_compat_put_parameter(
            writer,
            provider,
            StringSlice('parallel_tool_calls=false'),
            StringSlice(' does not expose a compatible parallel tool disable control'),
        )
        and openai_compat_put_parameter(
            writer,
            provider,
            StringSlice('web_search_options'),
            StringSlice(' v1 translator does not map Responses web search options'),
        )
        and openai_compat_put_parameter(
            writer,
            provider,
            StringSlice('safety_identifier'),
            StringSlice(' v1 translator does not forward Responses safety_identifier'),
        )
        and openai_compat_put_parameter(
            writer,
            provider,
            StringSlice('tools[type!=function]'),
            StringSlice(' v1 translator only forwards plain function tools on Responses'),
        )
        and openai_compat_put_parameter(
            writer,
            provider,
            StringSlice('input[*].content[type!=text]'),
            StringSlice(' v1 translator does not translate multimodal Responses input'),
        )
    )


def openai_compat_reject(
    writer: Pointer[mut=True, OpenAiCompatWriter, _],
    input: ProdexOpenAiCompatKernelInput,
    reason_suffix: StringSlice,
) -> Int64:
    if not openai_compat_put_view(writer, input.provider) or not openai_compat_put_literal(
        writer, reason_suffix
    ):
        return OPENAI_COMPAT_STATUS_CAPACITY
    return OPENAI_COMPAT_STATUS_REJECTED


def openai_compat_write_parameters(
    writer: Pointer[mut=True, OpenAiCompatWriter, _],
    provider: ProdexRichStringView,
) -> Bool:
    if openai_compat_provider_is_deepseek(provider):
        return openai_compat_write_deepseek_parameters(writer, provider)
    if openai_compat_provider_is_gemini(provider):
        return openai_compat_write_gemini_parameters(writer, provider)
    return (
        openai_compat_put_parameter(writer, provider, StringSlice('input[*].content[type!=text]'), StringSlice(' Responses chat-compat currently translates only text input content'))
        and openai_compat_put_parameter(writer, provider, StringSlice('response_format.type'), StringSlice(' Responses chat-compat does not translate response_format controls'))
        and openai_compat_put_parameter(writer, provider, StringSlice('reasoning'), StringSlice(' Responses chat-compat does not map Responses reasoning controls'))
        and openai_compat_put_parameter(writer, provider, StringSlice('text.format'), StringSlice(' Responses chat-compat does not translate text.format controls'))
        and openai_compat_put_parameter(writer, provider, StringSlice('n>1'), StringSlice(' Responses chat-compat returns only the first choice and does not support n>1'))
        and openai_compat_put_parameter(writer, provider, StringSlice('metadata'), StringSlice(' Responses chat-compat does not translate request metadata'))
        and openai_compat_put_parameter(writer, provider, StringSlice('safety_identifier'), StringSlice(' Responses chat-compat does not translate safety_identifier'))
        and openai_compat_put_parameter(writer, provider, StringSlice('web_search_options'), StringSlice(' Responses chat-compat does not translate web_search_options'))
        and openai_compat_put_parameter(writer, provider, StringSlice('input[type=custom_tool_call|tool_search_call]'), StringSlice(' Responses chat-compat only translates message/function-call history items'))
        and openai_compat_put_parameter(writer, provider, StringSlice('messages'), StringSlice(' Responses chat-compat expects Responses input, not raw chat-completions messages'))
        and openai_compat_put_parameter(writer, provider, StringSlice('tools[type!=function]'), StringSlice(' Responses chat-compat only forwards function tools'))
        and openai_compat_put_parameter(writer, provider, StringSlice('tool_choice[type!=function]'), StringSlice(' Responses chat-compat only forwards function tool_choice controls'))
        and openai_compat_put_parameter(writer, provider, StringSlice('parallel_tool_calls=false'), StringSlice(' Responses chat-compat does not prove a compatible parallel_tool_calls=false control'))
        and openai_compat_put_parameter(writer, provider, StringSlice('logprobs/top_logprobs'), StringSlice(' Responses chat-compat does not translate logprobs controls'))
        and openai_compat_put_parameter(writer, provider, StringSlice('stop_sequences'), StringSlice(' Responses chat-compat does not translate stop_sequences'))
        and openai_compat_put_parameter(writer, provider, StringSlice('previous_response_id'), StringSlice(' Responses chat-compat does not map previous_response_id continuation state'))
    )


def openai_compat_validate_request(
    writer: Pointer[mut=True, OpenAiCompatWriter, _],
    input: ProdexOpenAiCompatKernelInput,
) -> Int64:
    if input.has_messages == 1:
        return openai_compat_reject(writer, input, StringSlice(' Responses chat-compat expects Responses input, not raw chat-completions messages'))
    if input.has_response_format == 1:
        return openai_compat_reject(writer, input, StringSlice(' Responses chat-compat does not translate response_format controls'))
    if input.has_reasoning == 1:
        return openai_compat_reject(writer, input, StringSlice(' Responses chat-compat does not map Responses reasoning controls'))
    if input.has_previous_response_id == 1:
        return openai_compat_reject(writer, input, StringSlice(' Responses chat-compat does not map previous_response_id continuation state'))
    if input.has_text_format == 1:
        return openai_compat_reject(writer, input, StringSlice(' Responses chat-compat does not translate text.format controls'))
    if input.n_gt_one == 1:
        return openai_compat_reject(writer, input, StringSlice(' Responses chat-compat returns only the first choice and does not support n>1'))
    if input.has_metadata == 1:
        return openai_compat_reject(writer, input, StringSlice(' Responses chat-compat does not translate request metadata'))
    if input.has_safety_identifier == 1:
        return openai_compat_reject(writer, input, StringSlice(' Responses chat-compat does not translate safety_identifier'))
    if input.has_web_search_options == 1:
        return openai_compat_reject(writer, input, StringSlice(' Responses chat-compat does not translate web_search_options'))
    if input.tools_non_function == 1:
        return openai_compat_reject(writer, input, StringSlice(' Responses chat-compat only forwards function tools'))
    if input.tool_choice_invalid == 1:
        return openai_compat_reject(writer, input, StringSlice(' Responses chat-compat only forwards function tool_choice controls'))
    if input.parallel_tool_calls_false == 1:
        return openai_compat_reject(writer, input, StringSlice(' Responses chat-compat does not prove a compatible parallel_tool_calls=false control'))
    if input.has_logprobs == 1 or input.has_top_logprobs == 1:
        return openai_compat_reject(writer, input, StringSlice(' Responses chat-compat does not translate logprobs controls'))
    if input.has_stop_sequences == 1:
        return openai_compat_reject(writer, input, StringSlice(' Responses chat-compat does not translate stop_sequences'))
    if input.input_custom_tool == 1:
        return openai_compat_reject(writer, input, StringSlice(' Responses chat-compat only translates message/function-call history items'))
    if input.input_non_text == 1:
        return openai_compat_reject(writer, input, StringSlice(' Responses chat-compat currently translates only text input content'))
    return OPENAI_COMPAT_STATUS_OK


def openai_compat_write_request_message(
    writer: Pointer[mut=True, OpenAiCompatWriter, _],
    input: ProdexOpenAiCompatKernelInput,
) -> Bool:
    if input.message_kind == OPENAI_COMPAT_SYSTEM_MESSAGE:
        return (
            openai_compat_put_literal(writer, StringSlice('{"content":'))
            and openai_compat_put_json_string(writer, input.text)
            and openai_compat_put_literal(writer, StringSlice(',"role":"system"}'))
        )
    if input.message_kind == OPENAI_COMPAT_USER_MESSAGE:
        return (
            openai_compat_put_literal(writer, StringSlice('{"content":'))
            and openai_compat_put_json_string(writer, input.text)
            and openai_compat_put_literal(writer, StringSlice(',"role":"user"}'))
        )
    if input.message_kind == OPENAI_COMPAT_ROLE_MESSAGE:
        if not openai_compat_put_literal(writer, StringSlice('{"content":')) or not openai_compat_put_json_string(writer, input.text):
            return False
        if not openai_compat_put_literal(writer, StringSlice(',"role":')):
            return False
        if not openai_compat_put_default_json_string(writer, input.role_present, input.role, StringSlice('user')):
            return False
        return openai_compat_put_byte(writer, 125)
    if input.message_kind == OPENAI_COMPAT_FUNCTION_CALL_MESSAGE:
        if not openai_compat_put_literal(writer, StringSlice('{"content":"","role":"assistant","tool_calls":[{"function":{"arguments":')):
            return False
        if not openai_compat_put_default_json_string(writer, input.arguments_present, input.arguments, StringSlice('{}')):
            return False
        if not openai_compat_put_literal(writer, StringSlice(',"name":')):
            return False
        if input.namespace_present == 1:
            if not openai_compat_put_byte(writer, 34):
                return False
            if not openai_compat_put_json_escaped_range(writer, input.namespace, 0, Int64(input.namespace.len)):
                return False
            if not openai_compat_put_byte(writer, 46):
                return False
            if not openai_compat_put_json_escaped_range(writer, input.name, 0, Int64(input.name.len)):
                return False
            if not openai_compat_put_byte(writer, 34):
                return False
        else:
            if not openai_compat_put_json_string(writer, input.name):
                return False
        if not openai_compat_put_literal(writer, StringSlice('},"id":')):
            return False
        if not openai_compat_put_default_json_string(writer, input.call_id_present, input.call_id, StringSlice('call_1')):
            return False
        return openai_compat_put_literal(writer, StringSlice(',"type":"function"}]}'))
    if input.message_kind == OPENAI_COMPAT_FUNCTION_CALL_OUTPUT_MESSAGE:
        return (
            openai_compat_put_literal(writer, StringSlice('{"content":'))
            and openai_compat_put_json_string(writer, input.text)
            and openai_compat_put_literal(writer, StringSlice(',"role":"tool","tool_call_id":'))
            and openai_compat_put_json_string(writer, input.call_id)
            and openai_compat_put_byte(writer, 125)
        )
    return False


def openai_compat_write_output_text(
    writer: Pointer[mut=True, OpenAiCompatWriter, _],
    input: ProdexOpenAiCompatKernelInput,
) -> Bool:
    return (
        openai_compat_put_literal(writer, StringSlice('{"text":'))
        and openai_compat_put_json_string(writer, input.text)
        and openai_compat_put_literal(writer, StringSlice(',"type":"output_text"}'))
    )


def openai_compat_write_usage(
    writer: Pointer[mut=True, OpenAiCompatWriter, _],
    input: ProdexOpenAiCompatKernelInput,
) -> Bool:
    var total = input.total_tokens
    if input.total_tokens_present == 0:
        total = input.input_tokens + input.output_tokens
    return openai_compat_write_usage_values(
        writer, input.input_tokens, input.output_tokens, total
    )


def openai_compat_write_usage_values(
    writer: Pointer[mut=True, OpenAiCompatWriter, _],
    input_tokens: UInt64,
    output_tokens: UInt64,
    total_tokens: UInt64,
) -> Bool:
    return (
        openai_compat_put_literal(writer, StringSlice('{"input_tokens":'))
        and openai_compat_put_u64(writer, input_tokens)
        and openai_compat_put_literal(writer, StringSlice(',"output_tokens":'))
        and openai_compat_put_u64(writer, output_tokens)
        and openai_compat_put_literal(writer, StringSlice(',"total_tokens":'))
        and openai_compat_put_u64(writer, total_tokens)
        and openai_compat_put_byte(writer, 125)
    )


def openai_compat_find_dot(view: ProdexRichStringView) -> Int64:
    if view.len == 0:
        return -1
    var ptr = rich_view_ptr(view)
    for index in range(Int64(view.len)):
        if ptr[unsafe_offset=index] == 46:
            return index
    return -1


def openai_compat_split_tool_name_parts(
    view: ProdexRichStringView,
) -> Tuple[Bool, ProdexRichStringView, ProdexRichStringView]:
    var dot = openai_compat_find_dot(view)
    if dot < 0:
        return (False, ProdexRichStringView(0, 0), view.copy())
    var prefix = ProdexRichStringView(view.ptr, UInt(dot))
    var bounds = rich_trim_bounds(prefix)
    var rest_start = dot + 1
    if bounds[0] == bounds[1] or rest_start >= Int64(view.len):
        return (False, ProdexRichStringView(0, 0), view.copy())
    return (
        True,
        ProdexRichStringView(prefix.ptr + UInt(bounds[0]), UInt(bounds[1] - bounds[0])),
        ProdexRichStringView(view.ptr + UInt(rest_start), view.len - UInt(rest_start)),
    )


def openai_compat_write_split_tool_name(
    writer: Pointer[mut=True, OpenAiCompatWriter, _],
    input: ProdexOpenAiCompatKernelInput,
) -> Bool:
    var parts = openai_compat_split_tool_name_parts(input.name)
    if not parts[0]:
        return (
            openai_compat_put_literal(writer, StringSlice('{"name":'))
            and openai_compat_put_json_string(writer, input.name)
            and openai_compat_put_byte(writer, 125)
        )
    return (
        openai_compat_put_literal(writer, StringSlice('{"name":'))
        and openai_compat_put_json_string(writer, parts[2])
        and openai_compat_put_literal(writer, StringSlice(',"namespace":'))
        and openai_compat_put_json_string(writer, parts[1])
        and openai_compat_put_byte(writer, 125)
    )


def openai_compat_flag_valid(value: Int64) -> Bool:
    return value == 0 or value == 1


def openai_compat_input_valid(input: ProdexOpenAiCompatKernelInput) -> Bool:
    return (
        input.operation >= OPENAI_COMPAT_VALIDATE_REQUEST
        and input.operation <= OPENAI_COMPAT_SPLIT_TOOL_NAME
        and input.message_kind >= 0
        and input.message_kind <= OPENAI_COMPAT_FUNCTION_CALL_OUTPUT_MESSAGE
        and input.stream_kind >= 0
        and input.stream_kind <= OPENAI_COMPAT_FUNCTION_CALL_ARGUMENTS_DELTA_EVENT
        and openai_compat_flag_valid(input.has_messages)
        and openai_compat_flag_valid(input.has_response_format)
        and openai_compat_flag_valid(input.has_reasoning)
        and openai_compat_flag_valid(input.has_previous_response_id)
        and openai_compat_flag_valid(input.has_text_format)
        and openai_compat_flag_valid(input.n_gt_one)
        and openai_compat_flag_valid(input.has_metadata)
        and openai_compat_flag_valid(input.has_safety_identifier)
        and openai_compat_flag_valid(input.has_web_search_options)
        and openai_compat_flag_valid(input.tools_non_function)
        and openai_compat_flag_valid(input.tool_choice_invalid)
        and openai_compat_flag_valid(input.parallel_tool_calls_false)
        and openai_compat_flag_valid(input.has_logprobs)
        and openai_compat_flag_valid(input.has_top_logprobs)
        and openai_compat_flag_valid(input.has_stop_sequences)
        and openai_compat_flag_valid(input.input_custom_tool)
        and openai_compat_flag_valid(input.input_non_text)
        and openai_compat_flag_valid(input.total_tokens_present)
        and openai_compat_flag_valid(input.provider_present)
        and openai_compat_flag_valid(input.role_present)
        and openai_compat_flag_valid(input.text_present)
        and openai_compat_flag_valid(input.call_id_present)
        and openai_compat_flag_valid(input.namespace_present)
        and openai_compat_flag_valid(input.name_present)
        and openai_compat_flag_valid(input.arguments_present)
        and openai_compat_flag_valid(input.delta_present)
        and openai_compat_flag_valid(input.response_id_present)
        and openai_compat_flag_valid(input.model_present)
        and openai_compat_flag_valid(input.output_present)
        and openai_compat_flag_valid(input.usage_present)
        and openai_compat_flag_valid(input.stream_tool_call_present)
        and openai_compat_flag_valid(input.stream_text_present)
        and openai_compat_flag_valid(input.stream_finished)
        and rich_view_valid(input.provider, OPENAI_COMPAT_KERNEL_MAX_BYTES)
        and rich_view_valid(input.role, OPENAI_COMPAT_KERNEL_MAX_BYTES)
        and rich_view_valid(input.text, OPENAI_COMPAT_KERNEL_MAX_BYTES)
        and rich_view_valid(input.call_id, OPENAI_COMPAT_KERNEL_MAX_BYTES)
        and rich_view_valid(input.namespace, OPENAI_COMPAT_KERNEL_MAX_BYTES)
        and rich_view_valid(input.name, OPENAI_COMPAT_KERNEL_MAX_BYTES)
        and rich_view_valid(input.arguments, OPENAI_COMPAT_KERNEL_MAX_BYTES)
        and rich_view_valid(input.delta, OPENAI_COMPAT_KERNEL_MAX_BYTES)
        and rich_view_valid(input.response_id, OPENAI_COMPAT_KERNEL_MAX_BYTES)
        and rich_view_valid(input.model, OPENAI_COMPAT_KERNEL_MAX_BYTES)
        and rich_view_valid(input.output, OPENAI_COMPAT_KERNEL_MAX_BYTES)
        and rich_view_valid(input.usage, OPENAI_COMPAT_KERNEL_MAX_BYTES)
    )


def openai_compat_writer_status(
    writer: Pointer[mut=True, OpenAiCompatWriter, _], success: Bool
) -> Int64:
    if success:
        return OPENAI_COMPAT_STATUS_OK
    if writer[].written >= writer[].capacity:
        return OPENAI_COMPAT_STATUS_CAPACITY
    return OPENAI_COMPAT_STATUS_INVALID


def openai_compat_write_operation(
    writer: Pointer[mut=True, OpenAiCompatWriter, _],
    input: ProdexOpenAiCompatKernelInput,
) -> Int64:
    if input.operation == OPENAI_COMPAT_VALIDATE_REQUEST:
        if input.provider_present != 1:
            return OPENAI_COMPAT_STATUS_INVALID
        return openai_compat_validate_request(writer, input)
    if input.operation == OPENAI_COMPAT_PARAMETER_SUPPORT:
        if input.provider_present != 1:
            return OPENAI_COMPAT_STATUS_INVALID
        return openai_compat_writer_status(writer, openai_compat_write_parameters(writer, input.provider))
    if input.operation == OPENAI_COMPAT_REQUEST_MESSAGE:
        if input.message_kind == 0:
            return OPENAI_COMPAT_STATUS_INVALID
        return openai_compat_writer_status(writer, openai_compat_write_request_message(writer, input))
    if input.operation == OPENAI_COMPAT_OUTPUT_TEXT:
        return openai_compat_writer_status(writer, openai_compat_write_output_text(writer, input))
    if input.operation == OPENAI_COMPAT_RESPONSE_USAGE:
        return openai_compat_writer_status(writer, openai_compat_write_usage(writer, input))
    if input.operation == OPENAI_COMPAT_SPLIT_TOOL_NAME:
        return openai_compat_writer_status(writer, openai_compat_write_split_tool_name(writer, input))
    return OPENAI_COMPAT_STATUS_INVALID


def openai_compat_kernel_v1(
    abi_version: Int64,
    input_address: UInt,
    output_address: UInt,
    output_capacity: Int64,
    written_address: UInt,
) abi("C") -> Int64:
    if abi_version != PRODEX_RICH_ABI_VERSION:
        return OPENAI_COMPAT_STATUS_ABI
    if input_address == 0 or output_address == 0 or written_address == 0 or output_capacity <= 0:
        return OPENAI_COMPAT_STATUS_INVALID
    var input = Pointer[
        mut=False, ProdexOpenAiCompatKernelInput, ImmUntrackedOrigin
    ](unsafe_from_address=Int(input_address))
    var written = Pointer[mut=True, Int64, MutUntrackedOrigin](
        unsafe_from_address=Int(written_address)
    )
    written[] = 0
    if not openai_compat_input_valid(input[].copy()):
        return OPENAI_COMPAT_STATUS_UTF8
    var output = Pointer[mut=True, UInt8, MutUntrackedOrigin](
        unsafe_from_address=Int(output_address)
    )
    var writer = OpenAiCompatWriter(output, output_capacity, 0, False)
    var writer_ptr = Pointer(to=writer)
    var status = openai_compat_write_operation(writer_ptr, input[].copy())
    written[] = writer.written
    return status
