#![cfg(feature = "mojo-runtime")]

use prodex_mojo_core::info_render::{
    InfoStatusRunway, InfoStatusRunwayEstimate, format_status_runway,
};

#[test]
fn status_runway_formats_half_tenths_up() {
    let runway = InfoStatusRunway {
        profiles_with_data: 3,
        current_remaining: 1,
        earliest_reset: None,
        estimate: Some(InfoStatusRunwayEstimate {
            burn_per_hour: 1.25,
            observed_profiles: 2,
            observed_span_seconds: 59,
            exhaust_at: 59,
            exhaust_text: "soon 🧭",
        }),
        now: 0,
    };
    assert_eq!(
        format_status_runway(runway).unwrap(),
        "soon 🧭 (~<1m) at 1.3 aggregated-%/h from 2 profile(s), observed over <1m, no-reset estimate"
    );
}
