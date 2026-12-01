#![cfg(feature = "mojo-runtime")]

use prodex_mojo_core::runtime::{
    ProfileCandidateSource, ProfileCandidateSourceInput, ProfileScheduleInput, ProfileScoreInput,
    profile_candidate_source_batch, profile_schedule_batch, profile_selection_order_batch,
};

fn input(
    order_index: i64,
    provider_priority: i64,
    total_inputs: (i64, i64, i64, i64, i64, bool, i64),
    state: (bool, i64, i64, i64, i64, bool, bool),
) -> ProfileScheduleInput {
    let (
        weekly_pressure,
        five_hour_pressure,
        scale_bps,
        weekly_remaining,
        five_hour_remaining,
        windows_complete,
        weekly_weight,
    ) = total_inputs;
    let (
        in_selection_cooldown,
        last_selected_at,
        weekly_reset_at,
        five_hour_reset_at,
        quota_source,
        preferred,
        affinity_preferred,
    ) = state;
    ProfileScheduleInput {
        score: ProfileScoreInput {
            weekly_pressure,
            five_hour_pressure,
            scale_bps,
            weekly_remaining,
            five_hour_remaining,
            windows_complete,
            weekly_weight,
        },
        provider_priority,
        in_selection_cooldown,
        last_selected_at,
        weekly_reset_at,
        five_hour_reset_at,
        quota_source,
        preferred,
        affinity_preferred,
        order_index,
    }
}

#[test]
fn profile_schedule_respects_provider_affinity_cooldown_and_pressure_boundaries() {
    let inputs = [
        input(
            0,
            0,
            (100, 0, 10_000, 90, 90, true, 10),
            (true, 100, 30, 40, 0, false, false),
        ),
        input(
            1,
            0,
            (105, 0, 10_000, 80, 80, true, 10),
            (false, 90, 20, 30, 1, true, true),
        ),
        input(
            2,
            0,
            (110, 0, 10_000, 70, 70, true, 10),
            (false, 80, 10, 20, 0, false, false),
        ),
        input(
            3,
            1,
            (1, 1, 20_000, 100, 100, true, 8),
            (false, i64::MIN, i64::MAX, i64::MAX, 0, false, false),
        ),
        input(
            4,
            2,
            (i64::MAX - 1, 0, 20_000, 50, 50, false, 1),
            (false, i64::MIN, i64::MAX, i64::MAX, 1, false, false),
        ),
    ];
    assert_eq!(profile_schedule_batch(&inputs).unwrap(), [1, 2, 0, 3, 4]);

    assert_eq!(profile_schedule_batch(&[]).unwrap(), Vec::<usize>::new());

    let boundary = |order_index, weekly_remaining, five_hour_remaining, windows_complete| {
        input(
            order_index,
            0,
            (
                0,
                0,
                10_000,
                weekly_remaining,
                five_hour_remaining,
                windows_complete,
                10,
            ),
            (false, i64::MIN, 10, 10, 0, false, false),
        )
    };
    let boundaries = [
        boundary(0, 90, 90, true),
        boundary(1, 20, 10, true),
        boundary(2, 10, 5, true),
        boundary(3, 0, 90, true),
        boundary(4, 90, 90, false),
    ];
    assert_eq!(
        profile_schedule_batch(&boundaries).expect("valid pressure boundaries"),
        [0, 1, 2, 4, 3]
    );
}

#[test]
fn profile_schedule_uses_both_window_tie_breaks_before_reset_times() {
    let candidates = [
        input(
            0,
            0,
            (100, 100, 10_000, 70, 60, true, 10),
            (false, 0, 1, 1, 0, false, false),
        ),
        input(
            1,
            0,
            (100, 100, 10_000, 90, 60, true, 10),
            (false, 0, 2, 2, 0, false, false),
        ),
        input(
            2,
            0,
            (100, 100, 10_000, 60, 80, true, 10),
            (false, 0, 1, 1, 0, false, false),
        ),
        input(
            3,
            0,
            (100, 100, 10_000, 60, 90, true, 10),
            (false, 0, 2, 2, 0, false, false),
        ),
    ];

    assert_eq!(profile_schedule_batch(&candidates).unwrap(), [1, 0, 3, 2]);
}

#[test]
fn profile_schedule_promotes_affinity_only_within_five_percent() {
    let selected = input(
        0,
        0,
        (1_000, 0, 10_000, 100, 100, true, 1),
        (false, 0, 0, 0, 0, false, false),
    );
    let mut preferred = input(
        1,
        0,
        (1_050, 0, 10_000, 100, 100, true, 1),
        (false, 0, 0, 0, 0, false, true),
    );
    assert_eq!(
        profile_schedule_batch(&[selected, preferred]).unwrap(),
        [1, 0]
    );
    preferred.score.weekly_pressure += 1;
    assert_eq!(
        profile_schedule_batch(&[selected, preferred]).unwrap(),
        [0, 1]
    );
}

#[test]
fn profile_schedule_prefers_preferred_candidate_on_tie() {
    let candidates = [
        input(
            0,
            0,
            (100, 100, 10_000, 90, 90, true, 10),
            (false, 0, 10, 10, 0, false, false),
        ),
        input(
            0,
            0,
            (100, 100, 10_000, 90, 90, true, 10),
            (false, 0, 10, 10, 0, true, false),
        ),
    ];

    assert_eq!(profile_schedule_batch(&candidates).unwrap(), [1, 0]);
}

#[test]
fn profile_selection_order_rotates_before_provider_ranking() {
    let priorities = [1, 0, 0];

    assert_eq!(
        profile_selection_order_batch(&priorities, Some(0), false).unwrap(),
        [1, 2]
    );
    assert_eq!(
        profile_selection_order_batch(&priorities, Some(0), true).unwrap(),
        [1, 2, 0]
    );
    assert_eq!(
        profile_selection_order_batch(&priorities, Some(1), false).unwrap(),
        [2, 0]
    );
    assert_eq!(
        profile_selection_order_batch(&priorities, Some(1), true).unwrap(),
        [1, 2, 0]
    );
    assert_eq!(
        profile_selection_order_batch(&priorities, None, false).unwrap(),
        [1, 2, 0]
    );
    assert_eq!(
        profile_selection_order_batch(&priorities, None, true).unwrap(),
        [1, 2, 0, 3]
    );
}

#[test]
fn profile_candidate_source_batch_preserves_live_precedence_and_snapshot_gates() {
    let plan = profile_candidate_source_batch(&[
        ProfileCandidateSourceInput {
            quota_compatible: true,
            live_present: true,
            snapshot_present: true,
            snapshot_usable: true,
            live_model_supported: true,
            snapshot_model_supported: true,
        },
        ProfileCandidateSourceInput {
            quota_compatible: true,
            live_present: false,
            snapshot_present: true,
            snapshot_usable: true,
            live_model_supported: false,
            snapshot_model_supported: true,
        },
        ProfileCandidateSourceInput {
            quota_compatible: true,
            live_present: false,
            snapshot_present: true,
            snapshot_usable: false,
            live_model_supported: false,
            snapshot_model_supported: true,
        },
        ProfileCandidateSourceInput {
            quota_compatible: false,
            live_present: true,
            snapshot_present: true,
            snapshot_usable: true,
            live_model_supported: true,
            snapshot_model_supported: true,
        },
    ])
    .expect("valid profile candidate source inputs");
    assert_eq!(
        plan,
        [
            ProfileCandidateSource::Live,
            ProfileCandidateSource::Snapshot,
            ProfileCandidateSource::Reject,
            ProfileCandidateSource::Reject,
        ]
    );
}

#[test]
fn profile_candidate_source_batch_rejects_over_capacity() {
    let invalid = ProfileCandidateSourceInput {
        quota_compatible: true,
        live_present: false,
        snapshot_present: true,
        snapshot_usable: true,
        live_model_supported: false,
        snapshot_model_supported: true,
    };
    assert!(profile_candidate_source_batch(&vec![invalid; 257]).is_err());
}
