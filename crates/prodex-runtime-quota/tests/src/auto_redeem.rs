use super::*;
use RuntimeQuotaWindowStatus::{Critical, Exhausted, Ready, Thin, Unknown};

fn weekly(status: RuntimeQuotaWindowStatus, reset_at: i64) -> RuntimeQuotaWindowSummary {
    RuntimeQuotaWindowSummary {
        status,
        remaining_percent: 0,
        reset_at,
    }
}

fn candidate(plan_type: Option<&str>) -> RuntimeAutoRedeemCandidate<'_> {
    RuntimeAutoRedeemCandidate {
        plan_type,
        available_count: 1,
        weekly: weekly(Exhausted, 1_301),
        inflight_count: 0,
        health_sort_key: 0,
        order_index: 0,
    }
}

#[test]
fn auto_redeem_requires_available_credit_and_a_weekly_reset_beyond_grace() {
    for (status, reset_at, credits, expected) in [
        (Ready, 1_301, 1, false),
        (Thin, 1_301, 1, false),
        (Critical, 1_301, 1, false),
        (Unknown, 1_301, 1, false),
        (Exhausted, 1_301, 0, false),
        (Exhausted, 1_301, -1, false),
        (Exhausted, 1_300, 1, false),
        (Exhausted, 1_301, 1, true),
        (Exhausted, i64::MAX, 1, false),
        (Exhausted, i64::MIN, 1, false),
    ] {
        let weekly = weekly(status, reset_at);
        assert_eq!(
            runtime_auto_redeem_candidate_is_eligible(weekly, credits, 1_000),
            expected
        );
        assert_eq!(
            runtime_auto_redeem_plan(
                [RuntimeAutoRedeemCandidate {
                    weekly,
                    available_count: credits,
                    ..candidate(None)
                }],
                1_000
            ),
            Ok(expected.then_some(0))
        );
    }
}

#[test]
fn auto_redeem_pool_ranks_plan_aliases_and_preserves_boundary_whitespace() {
    for (lower_priority, higher_priority) in [
        (Some("free"), Some("\u{202f}P l-U_s\u{85}")),
        (Some("pro_20_x"), None),
        (Some("未知"), Some(" B a-s_i C ")),
        (Some("\u{1c}plus"), Some("free")),
        (Some("plus\u{1f}"), Some("free")),
        (Some("p\tlus"), Some("free")),
        (Some("enterprise"), Some("entreprise")),
    ] {
        assert_eq!(
            runtime_auto_redeem_plan([candidate(lower_priority), candidate(higher_priority)], 0),
            Ok(Some(1)),
            "{lower_priority:?}, {higher_priority:?}"
        );
    }
}

#[test]
fn auto_redeem_pool_orders_by_reset_load_health_and_profile_order_after_plan() {
    let base = candidate(Some("plus"));
    for (left, right) in [
        (
            RuntimeAutoRedeemCandidate {
                plan_type: Some("free"),
                weekly: weekly(Exhausted, 86_400),
                ..base
            },
            base,
        ),
        (
            base,
            RuntimeAutoRedeemCandidate {
                weekly: weekly(Exhausted, 1_302),
                inflight_count: 1,
                ..base
            },
        ),
        (
            RuntimeAutoRedeemCandidate {
                inflight_count: 1,
                ..base
            },
            RuntimeAutoRedeemCandidate {
                health_sort_key: 1,
                ..base
            },
        ),
        (
            RuntimeAutoRedeemCandidate {
                health_sort_key: 1,
                ..base
            },
            RuntimeAutoRedeemCandidate {
                order_index: 1,
                ..base
            },
        ),
        (
            RuntimeAutoRedeemCandidate {
                order_index: 1,
                ..base
            },
            base,
        ),
    ] {
        assert_eq!(runtime_auto_redeem_plan([left, right], 1_000), Ok(Some(1)));
    }
    assert_eq!(runtime_auto_redeem_plan([base, base], 1_000), Ok(Some(0)));
}

#[test]
fn auto_redeem_checks_pool_bounds_even_for_ineligible_candidates() {
    let valid_plan = "x".repeat(4_096);
    let valid = candidate(Some(&valid_plan));
    assert_eq!(runtime_auto_redeem_plan([], 0), Ok(None));
    assert_eq!(runtime_auto_redeem_plan([valid; 256], 0), Ok(Some(0)));
    assert_eq!(
        runtime_auto_redeem_plan([valid; 257], 0),
        Err(InvalidRuntimeAutoRedeemPlanInput)
    );

    let invalid_plan = "\u{85}".repeat(2_049);
    let ineligible = RuntimeAutoRedeemCandidate {
        available_count: 0,
        ..valid
    };
    for invalid in [
        RuntimeAutoRedeemCandidate {
            plan_type: Some(&invalid_plan),
            ..ineligible
        },
        RuntimeAutoRedeemCandidate {
            inflight_count: -1,
            ..ineligible
        },
        RuntimeAutoRedeemCandidate {
            health_sort_key: -1,
            ..ineligible
        },
        RuntimeAutoRedeemCandidate {
            order_index: -1,
            ..ineligible
        },
    ] {
        assert_eq!(
            runtime_auto_redeem_plan([valid, invalid], 0),
            Err(InvalidRuntimeAutoRedeemPlanInput)
        );
    }
}
