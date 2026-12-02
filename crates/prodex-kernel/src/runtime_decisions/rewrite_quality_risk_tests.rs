use super::*;

#[test]
fn kernel_rewrite_quality_risk_covers_each_negative_signal() {
    let clean = SmartContextRewriteQualityInput::default();
    assert_eq!(
        smart_context_rewrite_telemetry_quality_risk(clean),
        Ok(false)
    );
    assert_eq!(
        smart_context_rewrite_telemetry_quality_risk(SmartContextRewriteQualityInput {
            task_completed: Some(true),
            ..clean
        }),
        Ok(false),
    );
    let risks = [
        SmartContextRewriteQualityInput {
            upstream_context_errors: u16::MAX,
            ..clean
        },
        SmartContextRewriteQualityInput {
            previous_response_not_found: true,
            ..clean
        },
        SmartContextRewriteQualityInput {
            invalid_tool_call_continuation: true,
            ..clean
        },
        SmartContextRewriteQualityInput {
            missing_artifact_requests: 1,
            ..clean
        },
        SmartContextRewriteQualityInput {
            repeated_tool_call_count: 1,
            ..clean
        },
        SmartContextRewriteQualityInput {
            model_reread_requests: 1,
            ..clean
        },
        SmartContextRewriteQualityInput {
            corrective_user_messages: 1,
            ..clean
        },
        SmartContextRewriteQualityInput {
            test_or_build_failed_after_rewrite: true,
            ..clean
        },
        SmartContextRewriteQualityInput {
            task_completed: Some(false),
            ..clean
        },
    ];
    for risk in risks {
        assert_eq!(
            smart_context_rewrite_telemetry_quality_risk(risk),
            Ok(true),
            "{risk:?}"
        );
    }
}

#[test]
fn compiled_rewrite_sample_policy_owns_inclusion_safety_and_quality() {
    let clean = SmartContextRewriteQualityInput::default();
    let input = |rewrite_kind, status, fallback, tokens_before, tokens_after, quality| {
        SmartContextRewriteSamplePolicyInput {
            rewrite_kind,
            status,
            fallback,
            tokens_before,
            tokens_after,
            quality,
        }
    };
    for (kind, status, fallback, before, after, expected) in [
        ("untouched", "unknown", false, 100, 50, None),
        ("untouched", "unknown", true, 100, 50, Some(false)),
        ("rewritten", "ok_saved", false, 100, 50, Some(true)),
        ("minified", "ok_minified", false, 100, 50, Some(true)),
        (
            "rewritten",
            "ok_surgical_rehydrate",
            false,
            100,
            50,
            Some(true),
        ),
        ("rewritten", "failed", false, 100, 50, Some(false)),
        ("untouched", "ok_saved", false, 100, 50, Some(false)),
        ("rewritten", "ok_saved", false, 100, 100, Some(false)),
        ("rewritten", "ok_saved", false, 100, 120, Some(false)),
        ("rewritten", "ok_saved", true, 100, 50, Some(false)),
        ("rewritten ", "ok_saved", false, 100, 50, Some(false)),
        ("rewritten", " ok_saved", false, 100, 50, Some(false)),
        ("rewrite-🧭", "fail", false, 100, 50, None),
    ] {
        assert_eq!(
            smart_context_rewrite_sample_policy(input(
                kind, status, fallback, before, after, clean
            )),
            Ok(expected),
            "{kind:?}/{status:?}/{fallback}/{before}/{after}",
        );
    }
    for quality in [
        SmartContextRewriteQualityInput {
            upstream_context_errors: 1,
            ..clean
        },
        SmartContextRewriteQualityInput {
            invalid_tool_call_continuation: true,
            ..clean
        },
        SmartContextRewriteQualityInput {
            model_reread_requests: 1,
            ..clean
        },
        SmartContextRewriteQualityInput {
            task_completed: Some(false),
            ..clean
        },
    ] {
        assert_eq!(
            smart_context_rewrite_sample_policy(input(
                "rewritten",
                "ok_saved",
                false,
                100,
                50,
                quality
            )),
            Ok(Some(false)),
            "{quality:?}",
        );
    }
}
