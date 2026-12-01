use super::*;

#[test]
fn status_runway_formats_half_tenths_up() {
    let estimate = Some(InfoRunwayEstimateDisplay {
        burn_per_hour: 1.25,
        observed_profiles: 2,
        observed_span_seconds: 59,
        exhaust_at: 59,
        exhaust_text: "soon 🧭",
    });
    assert_eq!(
        format_status_runway_display(3, 1, None, estimate, 0),
        "soon 🧭 (~<1m) at 1.3 aggregated-%/h from 2 profile(s), observed over <1m, no-reset estimate"
    );
}

#[test]
fn info_runway_display_preserves_exact_decimal_and_reset_policy() {
    let estimate = Some(InfoRunwayEstimateDisplay {
        burn_per_hour: 1.25,
        observed_profiles: 2,
        observed_span_seconds: 59,
        exhaust_at: 59,
        exhaust_text: "soon 🧭",
    });
    assert_eq!(
        format_info_runway_display(3, 1, None, estimate, 0),
        "soon 🧭 (~<1m) at 1.2 aggregated-%/h from 2 profile(s), observed over <1m, no-reset estimate"
    );
    assert_eq!(
        format_info_runway_display(
            3,
            1,
            Some(InfoRunwayResetDisplay {
                reset_at: 59,
                reset_text: "now 🧭"
            }),
            estimate,
            0
        ),
        "Earliest reset now 🧭 arrives before the no-reset runway (~<1m at 1.2 aggregated-%/h, 2 profile(s), observed over <1m)"
    );
    assert_eq!(
        format_info_runway_display(0, 0, None, estimate, 0),
        "Unavailable"
    );
    assert_eq!(
        format_info_runway_display(3, 0, None, estimate, 0),
        "Exhausted"
    );
    assert_eq!(
        format_info_runway_display(3, 1, None, None, 0),
        "Unavailable (no recent quota decay observed in active runtime logs)"
    );
}

#[test]
fn info_runway_display_keeps_one_decimal_for_finite_and_nonfinite_rates() {
    for (burn_per_hour, expected) in [
        (-1.25, "-1.2"),
        (1.15, "1.1"),
        (f64::from_bits(1), "0.0"),
        (f64::INFINITY, "inf"),
        (f64::NEG_INFINITY, "-inf"),
        (f64::from_bits(0xfff8_0000_0000_0001), "NaN"),
    ] {
        let estimate = Some(InfoRunwayEstimateDisplay {
            burn_per_hour,
            observed_profiles: 1,
            observed_span_seconds: 0,
            exhaust_at: 0,
            exhaust_text: "now",
        });
        assert_eq!(
            format_info_runway_display(1, 1, None, estimate, 0),
            format!(
                "now (~now) at {expected} aggregated-%/h from 1 profile(s), observed over now, no-reset estimate"
            )
        );
    }
}

#[test]
fn info_runway_display_preserves_large_source_labels_without_a_new_text_cap() {
    let label = "x".repeat(65_537) + "🧭\0";
    let estimate = Some(InfoRunwayEstimateDisplay {
        burn_per_hour: -0.0,
        observed_profiles: 1,
        observed_span_seconds: 0,
        exhaust_at: 0,
        exhaust_text: &label,
    });
    assert_eq!(
        format_info_runway_display(1, 1, None, estimate, 0),
        format!(
            "{label} (~now) at -0.0 aggregated-%/h from 1 profile(s), observed over now, no-reset estimate"
        )
    );
}

#[test]
fn info_runway_display_preserves_empty_labels_and_saturating_duration() {
    let mut estimate = InfoRunwayEstimateDisplay {
        burn_per_hour: f64::MAX,
        observed_profiles: usize::MAX,
        observed_span_seconds: 59,
        exhaust_at: i64::MAX,
        exhaust_text: "",
    };
    let reset = InfoRunwayResetDisplay {
        reset_at: i64::MAX,
        reset_text: "",
    };
    assert_eq!(
        format_info_runway_display(1, 1, Some(reset), Some(estimate), i64::MIN),
        format!(
            "Earliest reset  arrives before the no-reset runway (~{} at {:.1} aggregated-%/h, {} profile(s), observed over <1m)",
            format_relative_duration(i64::MAX),
            f64::MAX,
            usize::MAX,
        )
    );

    estimate.burn_per_hour = 1.25;
    estimate.observed_profiles = 2;
    estimate.exhaust_at = 59;
    let later_reset = InfoRunwayResetDisplay {
        reset_at: 60,
        reset_text: "later",
    };
    assert_eq!(
        format_info_runway_display(1, 1, Some(later_reset), Some(estimate), 0),
        " (~<1m) at 1.2 aggregated-%/h from 2 profile(s), observed over <1m, no-reset estimate"
    );
}
