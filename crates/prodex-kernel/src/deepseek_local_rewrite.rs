//! Bounded DeepSeek route choice before an upstream response is committed.

use crate::{
    KernelError,
    json_scan::raw::{exact_object, last_member},
    rich::DEEPSEEK_KERNEL_MAX_BYTES,
};

/// The provider translation result supplied to the route planner.
#[repr(i64)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeepSeekTranslationStatus {
    Lossless = 0,
    Degraded = 1,
    Rejected = 2,
    Unsupported = 3,
}

/// The pre-commit upstream route selected for the request.
#[repr(i64)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeepSeekLocalRewriteRoute {
    Chat = 0,
    NativeMessages = 1,
    AutoChatFallback = 2,
    Incompatible = 3,
}

/// Select the DeepSeek route before the request is sent upstream.
pub fn route(
    mode: i64,
    body: &[u8],
    translation_status: DeepSeekTranslationStatus,
    rejection_reason: Option<&str>,
) -> Result<DeepSeekLocalRewriteRoute, KernelError> {
    let reason = rejection_reason.unwrap_or_default();
    if body.len() > DEEPSEEK_KERNEL_MAX_BYTES || reason.len() > DEEPSEEK_KERNEL_MAX_BYTES {
        return Err(KernelError::InvalidInput);
    }
    let body = std::str::from_utf8(body).map_err(|_| KernelError::InvalidInput)?;
    if !uses_native_web_search(mode, body)? {
        return Ok(DeepSeekLocalRewriteRoute::Chat);
    }
    if matches!(
        translation_status,
        DeepSeekTranslationStatus::Lossless | DeepSeekTranslationStatus::Degraded
    ) {
        return Ok(DeepSeekLocalRewriteRoute::NativeMessages);
    }
    if mode == 0 && native_fallback_safe(reason) {
        Ok(DeepSeekLocalRewriteRoute::AutoChatFallback)
    } else {
        Ok(DeepSeekLocalRewriteRoute::Incompatible)
    }
}

pub(crate) fn uses_native_web_search(mode: i64, body: &str) -> Result<bool, KernelError> {
    match mode {
        0 | 3 => {
            let object = exact_object(body).ok_or(KernelError::InvalidInput)?;
            Ok(last_member(object, "web_search_options").is_some())
        }
        1 | 2 => Ok(false),
        _ => Err(KernelError::InvalidInput),
    }
}

pub(crate) fn native_fallback_safe(reason: &str) -> bool {
    [
        "Anthropic Messages does not translate chat field ",
        "Anthropic Messages does not translate web_search_options field ",
        "Anthropic web search ",
    ]
    .into_iter()
    .any(|prefix| reason.starts_with(prefix))
}

pub(crate) fn auto_chat_fallback_allowed(mode: i64) -> Result<bool, KernelError> {
    match mode {
        0 => Ok(true),
        1..=3 => Ok(false),
        _ => Err(KernelError::InvalidInput),
    }
}

pub fn self_test() -> bool {
    route(
        0,
        br#"{"web_search_options":{}}"#,
        DeepSeekTranslationStatus::Lossless,
        None,
    ) == Ok(DeepSeekLocalRewriteRoute::NativeMessages)
        && route(
            0,
            br#"{"web_search_options":{}}"#,
            DeepSeekTranslationStatus::Rejected,
            Some("Anthropic Messages does not translate chat field `tools`"),
        ) == Ok(DeepSeekLocalRewriteRoute::AutoChatFallback)
        && route(
            3,
            br#"{"web_search_options":{}}"#,
            DeepSeekTranslationStatus::Rejected,
            Some("Anthropic Messages does not translate chat field `tools`"),
        ) == Ok(DeepSeekLocalRewriteRoute::Incompatible)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_route_requires_a_translatable_body() {
        assert_eq!(
            route(
                0,
                br#"{"web_search_options":{}}"#,
                DeepSeekTranslationStatus::Degraded,
                None,
            )
            .unwrap(),
            DeepSeekLocalRewriteRoute::NativeMessages
        );
        assert_eq!(
            route(
                0,
                br#"{"web_search_options":{}}"#,
                DeepSeekTranslationStatus::Unsupported,
                Some("provider does not support this request"),
            )
            .unwrap(),
            DeepSeekLocalRewriteRoute::Incompatible
        );
    }

    #[test]
    fn auto_mode_is_the_only_safe_chat_fallback() {
        let reason =
            "Anthropic Messages does not translate web_search_options field `web_search_options`";
        assert_eq!(
            route(
                3,
                br#"{"web_search_options":{}}"#,
                DeepSeekTranslationStatus::Rejected,
                Some(reason),
            )
            .unwrap(),
            DeepSeekLocalRewriteRoute::Incompatible
        );
        for mode in [1, 2] {
            assert_eq!(
                route(
                    mode,
                    br#"{"web_search_options":{}}"#,
                    DeepSeekTranslationStatus::Rejected,
                    Some(reason),
                )
                .unwrap(),
                DeepSeekLocalRewriteRoute::Chat,
                "mode={mode}"
            );
        }
        assert_eq!(
            route(
                0,
                br#"{"web_search_options":{}}"#,
                DeepSeekTranslationStatus::Rejected,
                Some(reason),
            )
            .unwrap(),
            DeepSeekLocalRewriteRoute::AutoChatFallback
        );
    }

    #[test]
    fn non_native_requests_stay_on_chat_route() {
        assert_eq!(
            route(
                1,
                br#"{"messages":[{"role":"user","content":"hi"}]}"#,
                DeepSeekTranslationStatus::Rejected,
                Some("translated message must be an object"),
            )
            .unwrap(),
            DeepSeekLocalRewriteRoute::Chat
        );
    }

    #[test]
    fn malformed_and_oversized_inputs_fail_closed() {
        assert_eq!(
            route(0, b"{", DeepSeekTranslationStatus::Lossless, None,),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(
            route(1, &[0xff], DeepSeekTranslationStatus::Lossless, None),
            Err(KernelError::InvalidInput),
        );
        assert_eq!(
            route(0, b"{} ", DeepSeekTranslationStatus::Lossless, None),
            Err(KernelError::InvalidInput),
        );
        assert_eq!(
            route(
                0,
                &vec![b'x'; DEEPSEEK_KERNEL_MAX_BYTES + 1],
                DeepSeekTranslationStatus::Lossless,
                None,
            ),
            Err(KernelError::InvalidInput)
        );
        assert_eq!(
            route(
                4,
                br#"{"messages":[]}"#,
                DeepSeekTranslationStatus::Lossless,
                None,
            ),
            Err(KernelError::InvalidInput)
        );
    }
}
