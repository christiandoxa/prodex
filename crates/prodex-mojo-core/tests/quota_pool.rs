#![cfg(feature = "mojo-quota")]

use prodex_mojo_core::{
    MojoError,
    quota::{
        MainQuotaAggregation, MainQuotaAggregationInput, QUOTA_MAIN_AGGREGATION_MAX_COUNT,
        main_quota_aggregate_batch,
    },
};

#[test]
fn main_pool_aggregate_matches_fixed_expected_values_and_keeps_its_bound() {
    let inputs = [
        MainQuotaAggregationInput {
            remaining_percent: Some(30),
            reset_at: Some(90),
        },
        MainQuotaAggregationInput {
            remaining_percent: None,
            reset_at: Some(1),
        },
        MainQuotaAggregationInput {
            remaining_percent: Some(70),
            reset_at: Some(40),
        },
        MainQuotaAggregationInput {
            remaining_percent: None,
            reset_at: None,
        },
    ];
    assert_eq!(
        main_quota_aggregate_batch(&inputs),
        Ok(MainQuotaAggregation {
            profiles_with_data: 2,
            pool_remaining: 100,
            earliest_reset_at: Some(40),
        })
    );

    let input = MainQuotaAggregationInput {
        remaining_percent: Some(1),
        reset_at: None,
    };
    let max_rows = vec![input; QUOTA_MAIN_AGGREGATION_MAX_COUNT];
    assert_eq!(
        main_quota_aggregate_batch(&max_rows),
        Ok(MainQuotaAggregation {
            profiles_with_data: 1_024,
            pool_remaining: 1_024,
            earliest_reset_at: None,
        })
    );
    assert_eq!(
        main_quota_aggregate_batch(&[input; QUOTA_MAIN_AGGREGATION_MAX_COUNT + 1]),
        Err(MojoError::InvalidInput)
    );
}
