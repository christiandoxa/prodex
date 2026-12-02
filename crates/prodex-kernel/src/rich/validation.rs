use super::{
    KIRO_KERNEL_MAX_BYTES, KernelError, KiroRequestValidationMode, KiroRequestValidationPlan,
};
use crate::json_scan::{raw, root_value_span, skip_whitespace};

type Plan = KiroRequestValidationPlan;

pub fn kiro_validate_request_json(
    mode: KiroRequestValidationMode,
    input: &str,
    allow_token_limit: bool,
) -> Result<KiroRequestValidationPlan, KernelError> {
    if input.len() > KIRO_KERNEL_MAX_BYTES {
        return Err(KernelError::InvalidInput);
    }
    let root = &input[root_value_span(input.as_bytes()).ok_or(KernelError::InvalidInput)?];
    if !root.starts_with('{') {
        return Err(KernelError::InvalidInput);
    }

    let token_limit = || {
        raw::last_members(
            root,
            ["max_output_tokens", "max_tokens", "max_completion_tokens"],
        )
        .into_iter()
        .enumerate()
        .find_map(|(index, token)| {
            let token = non_null(token)?;
            Some(Plan {
                reason: Plan::REASON_TOKEN_LIMIT,
                detail: index as i64,
                detail_is_invalid: !raw::unsigned_integer(token).is_some_and(|limit| limit > 0),
            })
        })
    };
    let simple = |reason| Plan {
        reason,
        detail: -1,
        detail_is_invalid: false,
    };
    match mode {
        KiroRequestValidationMode::ChatCompletions => {
            let [
                format,
                count,
                stop,
                temperature,
                top_p,
                presence,
                frequency,
                seed,
                parallel,
            ] = raw::last_members(
                root,
                [
                    "response_format",
                    "n",
                    "stop",
                    "temperature",
                    "top_p",
                    "presence_penalty",
                    "frequency_penalty",
                    "seed",
                    "parallel_tool_calls",
                ],
            );
            let reason = if !response_format_supported(format) {
                Plan::REASON_CHAT_RESPONSE_FORMAT
            } else if non_null(count).is_some_and(|value| value != "1") {
                Plan::REASON_CHAT_CHOICE_COUNT
            } else if stop_requested(stop) {
                Plan::REASON_CHAT_STOP
            } else if non_null(temperature).is_some_and(|value| !number_is_default(value, 1)) {
                Plan::REASON_CHAT_TEMPERATURE
            } else if non_null(top_p).is_some_and(|value| !number_is_default(value, 1)) {
                Plan::REASON_CHAT_TOP_P
            } else if non_null(presence).is_some_and(|value| !number_is_default(value, 0)) {
                Plan::REASON_CHAT_PRESENCE_PENALTY
            } else if non_null(frequency).is_some_and(|value| !number_is_default(value, 0)) {
                Plan::REASON_CHAT_FREQUENCY_PENALTY
            } else if non_null(seed).is_some() {
                Plan::REASON_CHAT_SEED
            } else if non_null(parallel).is_some_and(|value| literal(value) != "true") {
                Plan::REASON_CHAT_PARALLEL_TOOL_CALLS
            } else {
                return Ok(token_limit().unwrap_or_else(|| simple(Plan::REASON_NONE)));
            };
            Ok(simple(reason))
        }
        KiroRequestValidationMode::Responses => {
            let [
                temperature,
                top_p,
                seed,
                stop,
                stop_sequences,
                alias_stop_sequences,
                logprobs,
                top_logprobs,
                format,
                text,
                choice,
                tools,
                web_search,
                reasoning,
                effort,
            ] = raw::last_members(
                root,
                [
                    "temperature",
                    "top_p",
                    "seed",
                    "stop",
                    "stop_sequences",
                    "stopSequences",
                    "logprobs",
                    "top_logprobs",
                    "response_format",
                    "text",
                    "tool_choice",
                    "tools",
                    "web_search_options",
                    "reasoning",
                    "reasoning_effort",
                ],
            );
            if let Some(detail) = [temperature, top_p, seed]
                .into_iter()
                .position(|value| non_null(value).is_some())
            {
                return Ok(Plan {
                    detail: detail as i64,
                    ..simple(Plan::REASON_GENERATION_CONTROL)
                });
            }
            if !allow_token_limit && let Some(plan) = token_limit() {
                return Ok(plan);
            }
            if [stop, stop_sequences, alias_stop_sequences]
                .into_iter()
                .any(stop_requested)
            {
                return Ok(simple(Plan::REASON_RESPONSE_STOP));
            }
            if let Some(logprobs) = non_null(logprobs)
                .map(literal)
                .filter(|value| *value != "false")
            {
                return Ok(Plan {
                    detail_is_invalid: logprobs != "true",
                    ..simple(Plan::REASON_LOGPROBS)
                });
            }
            let reason = if non_null(top_logprobs).is_some() {
                Plan::REASON_TOP_LOGPROBS
            } else if !response_format_supported(format)
                || !response_format_supported(
                    text.and_then(|text| raw::last_member(text, "format")),
                )
            {
                Plan::REASON_RESPONSE_FORMAT
            } else if non_null(choice).is_some_and(|value| literal(value) != "auto") {
                Plan::REASON_TOOL_CHOICE
            } else if non_null(tools).is_some_and(|value| {
                !value
                    .strip_prefix('[')
                    .and_then(|value| value.strip_suffix(']'))
                    .is_some_and(|value| skip_whitespace(value.as_bytes()).is_empty())
            }) {
                Plan::REASON_TOOLS
            } else if web_search.is_some() {
                Plan::REASON_WEB_SEARCH
            } else if reasoning
                .and_then(|object| raw::last_member(object, "effort"))
                .or(effort)
                .and_then(raw::string_body)
                .is_some_and(|effort| {
                    !matches!(effort, "none" | "low" | "medium" | "high" | "xhigh" | "max")
                })
            {
                Plan::REASON_REASONING_EFFORT
            } else {
                Plan::REASON_NONE
            };
            Ok(simple(reason))
        }
    }
}

fn literal(token: &str) -> &str {
    raw::string_body(token).unwrap_or(token)
}

fn non_null(token: Option<&str>) -> Option<&str> {
    token.filter(|token| literal(token) != "null")
}

fn response_format_supported(token: Option<&str>) -> bool {
    non_null(token).is_none_or(|value| raw::last_member(value, "type").map(literal) == Some("text"))
}

fn stop_requested(token: Option<&str>) -> bool {
    let Some(value) = non_null(token) else {
        return false;
    };
    if let Some(text) = raw::string_body(value) {
        return !text.is_empty();
    }
    raw::array_entries(value, 0).map_or(true, |mut entries| {
        entries.any(|entry| !matches!(entry, Ok("\"\"")))
    })
}

fn number_is_default(token: &str, default: u8) -> bool {
    let (mantissa, exponent) = token
        .split_once(['e', 'E'])
        .map_or((token, None), |(mantissa, exponent)| {
            (mantissa, Some(exponent))
        });
    let (negative, mantissa) = mantissa
        .strip_prefix('-')
        .map_or((false, mantissa), |value| (true, value));
    let (integer, fraction) = match mantissa.split_once('.') {
        Some((_, "")) => return false,
        Some(parts) => parts,
        None => (mantissa, ""),
    };
    if (integer.is_empty() && fraction.is_empty())
        || !integer
            .bytes()
            .chain(fraction.bytes())
            .all(|byte| byte.is_ascii_digit())
    {
        return false;
    }
    let mut power = 0_i64;
    if let Some(exponent) = exponent {
        let exponent_negative = exponent.starts_with('-');
        let digits = exponent.strip_prefix(['-', '+']).unwrap_or(exponent);
        if digits.is_empty() {
            return false;
        }
        for byte in digits.bytes() {
            if !byte.is_ascii_digit() {
                return false;
            }
            if power < 1_000_000 {
                power = 10 * power + i64::from(byte - b'0');
            }
        }
        if exponent_negative {
            power = -power;
        }
    }

    let mut nonzero = integer
        .bytes()
        .chain(fraction.bytes())
        .enumerate()
        .filter(|(_, byte)| *byte != b'0');
    match nonzero.next() {
        None => default == 0,
        Some((index, b'1')) if default == 1 && !negative => {
            nonzero.next().is_none() && integer.len() as i64 - 1 - index as i64 + power == 0
        }
        Some(_) => false,
    }
}
