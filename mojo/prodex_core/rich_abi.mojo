from std.memory import Pointer
from std.sys.info import align_of, size_of

from rich_types import (
    ProdexRichContextRecord,
    ProdexRichContextResult,
    ProdexRichCatalogReasoningResult,
    ProdexRichCatalogPlanChoice,
    ProdexRichCatalogPlanModel,
    ProdexRichCatalogPlanResult,
    ProdexRichFallbackRecord,
    ProdexRichFallbackResult,
    ProdexRichIssue,
    ProdexRichPlanAction,
    ProdexRichPlanItem,
    ProdexRichPlanResult,
    ProdexRichRouteInput,
    ProdexRichRouteRecord,
    ProdexRichRouteResult,
    ProdexRichSlice,
    ProdexRichStringView,
)
from gemini_response import (
    gemini_buffered_response_kernel_v2,
    gemini_grounding_v1,
    gemini_response_kernel_v1,
)
# DeepSeek shares the rich ABI while keeping its provider wire semantics isolated.
from deepseek import (
    deepseek_kernel_v2,
    deepseek_request_policy_v1,
    deepseek_responses_request_v1,
)
# Kiro shares the rich ABI while keeping ACP transport and session behavior in Rust.
from kiro import (
    kiro_anthropic_response_rewrite_v1,
    kiro_anthropic_sse_body_v1,
    kiro_chat_request_rewrite_v1,
    kiro_chat_response_input_plan_v1,
    kiro_chat_response_rewrite_v1,
    kiro_external_tool_controls_v1,
    kiro_kernel_v1,
    kiro_request_validation_json_v1,
    kiro_request_validation_v1,
)
from smart_context_normalization import (
    prodex_mojo_smart_context_normalization_v1,
    prodex_mojo_smart_context_budget_tier_v1,
    prodex_mojo_smart_context_memory_capsule_budget_v1,
    prodex_mojo_smart_context_capsule_plan_v1,
)

comptime PRODEX_RICH_ABI_VERSION: Int64 = 6


@export("prodex_mojo_rich_abi_version")
def prodex_mojo_rich_abi_version() abi("C") -> Int64:
    return PRODEX_RICH_ABI_VERSION


@export("prodex_mojo_rich_abi_layout")
def prodex_mojo_rich_abi_layout(
    output: Pointer[mut=True, UInt64, _], output_count: Int64
) abi("C") -> Int64:
    if output_count != 30:
        return 1
    output[unsafe_offset=0] = UInt64(size_of[ProdexRichStringView]())
    output[unsafe_offset=1] = UInt64(align_of[ProdexRichStringView]())
    output[unsafe_offset=2] = UInt64(size_of[ProdexRichSlice]())
    output[unsafe_offset=3] = UInt64(align_of[ProdexRichSlice]())
    output[unsafe_offset=4] = UInt64(size_of[ProdexRichIssue]())
    output[unsafe_offset=5] = UInt64(align_of[ProdexRichIssue]())
    output[unsafe_offset=6] = UInt64(size_of[ProdexRichContextRecord]())
    output[unsafe_offset=7] = UInt64(align_of[ProdexRichContextRecord]())
    output[unsafe_offset=8] = UInt64(size_of[ProdexRichContextResult]())
    output[unsafe_offset=9] = UInt64(align_of[ProdexRichContextResult]())
    output[unsafe_offset=10] = UInt64(size_of[ProdexRichRouteInput]())
    output[unsafe_offset=11] = UInt64(align_of[ProdexRichRouteInput]())
    output[unsafe_offset=12] = UInt64(size_of[ProdexRichRouteRecord]())
    output[unsafe_offset=13] = UInt64(align_of[ProdexRichRouteRecord]())
    output[unsafe_offset=14] = UInt64(size_of[ProdexRichRouteResult]())
    output[unsafe_offset=15] = UInt64(align_of[ProdexRichRouteResult]())
    output[unsafe_offset=16] = UInt64(size_of[ProdexRichPlanItem]())
    output[unsafe_offset=17] = UInt64(align_of[ProdexRichPlanItem]())
    output[unsafe_offset=18] = UInt64(size_of[ProdexRichPlanAction]())
    output[unsafe_offset=19] = UInt64(align_of[ProdexRichPlanAction]())
    output[unsafe_offset=20] = UInt64(size_of[ProdexRichPlanResult]())
    output[unsafe_offset=21] = UInt64(align_of[ProdexRichPlanResult]())
    output[unsafe_offset=22] = UInt64(size_of[ProdexRichCatalogReasoningResult]())
    output[unsafe_offset=23] = UInt64(align_of[ProdexRichCatalogReasoningResult]())
    output[unsafe_offset=24] = UInt64(size_of[ProdexRichCatalogPlanModel]())
    output[unsafe_offset=25] = UInt64(align_of[ProdexRichCatalogPlanModel]())
    output[unsafe_offset=26] = UInt64(size_of[ProdexRichCatalogPlanChoice]())
    output[unsafe_offset=27] = UInt64(align_of[ProdexRichCatalogPlanChoice]())
    output[unsafe_offset=28] = UInt64(size_of[ProdexRichCatalogPlanResult]())
    output[unsafe_offset=29] = UInt64(align_of[ProdexRichCatalogPlanResult]())
    return 0


@export("prodex_mojo_gemini_grounding_v1")
def prodex_mojo_gemini_grounding_v1(
    abi_version: Int64,
    operation: Int64,
    nodes_address: UInt,
    nodes_count: Int64,
    raw_address: UInt,
    raw_length: Int64,
    response_id_address: UInt,
    response_id_length: Int64,
    output_address: UInt,
    output_capacity: Int64,
    written_address: UInt,
) abi("C") -> Int64:
    return gemini_grounding_v1(
        abi_version,
        operation,
        nodes_address,
        nodes_count,
        raw_address,
        raw_length,
        response_id_address,
        response_id_length,
        output_address,
        output_capacity,
        written_address,
    )


@export("prodex_mojo_gemini_response_kernel_v1")
def prodex_mojo_gemini_response_kernel_v1(
    abi_version: Int64,
    input_address: UInt,
    output_address: UInt,
    output_capacity: Int64,
    written_address: UInt,
) abi("C") -> Int64:
    return gemini_response_kernel_v1(
        abi_version, input_address, output_address, output_capacity, written_address
    )


@export("prodex_mojo_gemini_buffered_response_kernel_v2")
def prodex_mojo_gemini_buffered_response_kernel_v2(
    abi_version: Int64,
    input_address: UInt,
    output_address: UInt,
    output_capacity: Int64,
    written_address: UInt,
) abi("C") -> Int64:
    return gemini_buffered_response_kernel_v2(
        abi_version, input_address, output_address, output_capacity, written_address
    )


@export("prodex_mojo_deepseek_kernel_v2")
def prodex_mojo_deepseek_kernel_v2(
    abi_version: Int64,
    input_address: UInt,
    output_address: UInt,
    output_capacity: Int64,
    written_address: UInt,
) abi("C") -> Int64:
    return deepseek_kernel_v2(
        abi_version, input_address, output_address, output_capacity, written_address
    )


@export("prodex_mojo_deepseek_responses_request_v1")
def prodex_mojo_deepseek_responses_request_export_v1(
    abi: Int64,
    operation: Int64,
    flag: Int64,
    nodes_address: UInt64,
    nodes_count: Int64,
    raw_address: UInt64,
    raw_length: Int64,
    scratch_address: UInt64,
    scratch_count: Int64,
    measuring: Int64,
    output_address: UInt64,
    capacity: Int64,
    metadata_address: UInt64,
) abi("C") -> Int64:
    return deepseek_responses_request_v1(
        abi,
        operation,
        flag,
        nodes_address,
        nodes_count,
        raw_address,
        raw_length,
        scratch_address,
        scratch_count,
        measuring,
        output_address,
        capacity,
        metadata_address,
    )


@export("prodex_mojo_deepseek_request_policy_v1")
def prodex_mojo_deepseek_request_policy_export_v1(
    abi_version: Int64,
    operation: Int64,
    input_address: UInt,
    input_length: Int64,
    flag: Int64,
    scalar: Int64,
    output_address: UInt,
) abi("C") -> Int64:
    return deepseek_request_policy_v1(
        abi_version, operation, input_address, input_length, flag, scalar, output_address
    )


@export("prodex_mojo_kiro_kernel_v1")
def prodex_mojo_kiro_kernel_v1(
    abi_version: Int64,
    input_address: UInt,
    output_address: UInt,
    output_capacity: Int64,
    written_address: UInt,
) abi("C") -> Int64:
    return kiro_kernel_v1(
        abi_version, input_address, output_address, output_capacity, written_address
    )


@export("prodex_mojo_kiro_request_validation_v1")
def prodex_mojo_kiro_request_validation_v1(
    abi_version: Int64,
    input_address: UInt,
    output_address: UInt,
) abi("C") -> Int64:
    return kiro_request_validation_v1(abi_version, input_address, output_address)


@export("prodex_mojo_kiro_request_validation_json_v1")
def prodex_mojo_kiro_request_validation_json_v1(
    abi_version: Int64,
    mode: Int64,
    input_address: UInt,
    input_length: Int64,
    allow_token_limit: Int64,
    output_address: UInt,
) abi("C") -> Int64:
    return kiro_request_validation_json_v1(
        abi_version,
        mode,
        input_address,
        input_length,
        allow_token_limit,
        output_address,
    )


@export("prodex_mojo_kiro_chat_request_rewrite_v1")
def prodex_mojo_kiro_chat_request_rewrite_v1(
    abi_version: Int64,
    input_address: UInt,
    input_length: Int64,
    output_address: UInt,
    output_capacity: Int64,
    written_address: UInt,
    issue_address: UInt,
) abi("C") -> Int64:
    return kiro_chat_request_rewrite_v1(
        abi_version,
        input_address,
        input_length,
        output_address,
        output_capacity,
        written_address,
        issue_address,
    )


@export("prodex_mojo_kiro_external_tool_controls_v1")
def prodex_mojo_kiro_external_tool_controls_v1(
    abi_version: Int64,
    input_address: UInt,
    input_length: Int64,
    sub_agent: Int64,
    output_address: UInt,
    output_capacity: Int64,
    written_address: UInt,
) abi("C") -> Int64:
    return kiro_external_tool_controls_v1(
        abi_version,
        input_address,
        input_length,
        sub_agent,
        output_address,
        output_capacity,
        written_address,
    )


@export("prodex_mojo_kiro_anthropic_response_rewrite_v1")
def prodex_mojo_kiro_anthropic_response_rewrite_v1(
    abi_version: Int64,
    input_address: UInt,
    input_length: Int64,
    model_address: UInt,
    model_length: Int64,
    output_address: UInt,
    output_capacity: Int64,
    written_address: UInt,
) abi("C") -> Int64:
    return kiro_anthropic_response_rewrite_v1(
        abi_version,
        input_address,
        input_length,
        model_address,
        model_length,
        output_address,
        output_capacity,
        written_address,
    )


@export("prodex_mojo_kiro_anthropic_sse_body_v1")
def prodex_mojo_kiro_anthropic_sse_body_v1(
    abi_version: Int64,
    input_address: UInt,
    input_length: Int64,
    output_address: UInt,
    output_capacity: Int64,
    written_address: UInt,
) abi("C") -> Int64:
    return kiro_anthropic_sse_body_v1(
        abi_version,
        input_address,
        input_length,
        output_address,
        output_capacity,
        written_address,
    )


@export("prodex_mojo_kiro_chat_response_input_plan_v1")
def prodex_mojo_kiro_chat_response_input_plan_v1(
    abi_version: Int64,
    input_address: UInt,
    input_length: Int64,
    output_address: UInt,
) abi("C") -> Int64:
    return kiro_chat_response_input_plan_v1(
        abi_version,
        input_address,
        input_length,
        output_address,
    )


@export("prodex_mojo_kiro_chat_response_rewrite_v1")
def prodex_mojo_kiro_chat_response_rewrite_v1(
    abi_version: Int64,
    input_address: UInt,
    input_length: Int64,
    request_id: UInt64,
    output_address: UInt,
    output_capacity: Int64,
    written_address: UInt,
) abi("C") -> Int64:
    return kiro_chat_response_rewrite_v1(
        abi_version,
        input_address,
        input_length,
        request_id,
        output_address,
        output_capacity,
        written_address,
    )
