#![cfg(feature = "mojo-observability")]

use prodex_mojo_core::MojoError;
use prodex_mojo_core::operational_metrics::{
    histogram_bucket_bounds, observe_histogram, operational_metric_label_order,
};

#[test]
fn operational_histogram_bucket_plan_preserves_metric_name_suffixes() {
    assert_eq!(
        histogram_bucket_bounds("prodex_api_request_duration_ms").unwrap(),
        [
            1, 2, 5, 10, 25, 50, 100, 250, 500, 1_000, 2_500, 5_000, 10_000, 30_000, 120_000
        ]
    );
    assert_eq!(
        histogram_bucket_bounds("prodex_inspection_duration_microseconds").unwrap(),
        [
            100,
            250,
            500,
            1_000,
            2_500,
            5_000,
            10_000,
            25_000,
            50_000,
            100_000,
            250_000,
            500_000,
            1_000_000,
            5_000_000,
            30_000_000,
            120_000_000
        ]
    );
    assert_eq!(
        histogram_bucket_bounds("duration_microseconds_suffix").unwrap(),
        [
            1, 2, 5, 10, 25, 50, 100, 250, 500, 1_000, 2_500, 5_000, 10_000, 30_000, 120_000
        ]
    );
}

#[test]
fn operational_histogram_bucket_plan_rejects_unbounded_names() {
    let long_name = "a".repeat(129);
    assert_eq!(
        histogram_bucket_bounds(&long_name),
        Err(MojoError::InvalidInput)
    );
}

#[test]
fn operational_histogram_observation_updates_cumulative_buckets() {
    let bounds = [5_u64, 10, 25];
    let mut counts = [0_u64; 3];
    let mut count = 0_u64;
    let mut sum = 0_u64;

    observe_histogram(5, &bounds, &mut counts, &mut count, &mut sum).unwrap();
    observe_histogram(11, &bounds, &mut counts, &mut count, &mut sum).unwrap();

    assert_eq!(counts, [1, 1, 2]);
    assert_eq!(count, 2);
    assert_eq!(sum, 16);
}

#[test]
fn operational_histogram_observation_saturates_and_rejects_shape_mismatch() {
    let bounds = [5_u64, 10];
    let mut counts = [u64::MAX, 0];
    let mut count = u64::MAX;
    let mut sum = u64::MAX - 2;

    observe_histogram(5, &bounds, &mut counts, &mut count, &mut sum).unwrap();
    assert_eq!(counts, [u64::MAX, 1]);
    assert_eq!(count, u64::MAX);
    assert_eq!(sum, u64::MAX);

    let before_counts = counts;
    let before_count = count;
    let before_sum = sum;
    assert_eq!(
        observe_histogram(1, &bounds, &mut counts[..1], &mut count, &mut sum),
        Err(MojoError::InvalidInput)
    );
    assert_eq!(counts, before_counts);
    assert_eq!(count, before_count);
    assert_eq!(sum, before_sum);
}

#[test]
fn operational_histogram_observation_handles_empty_and_oversized_bucket_sets() {
    let mut count = 0;
    let mut sum = 0;
    observe_histogram(1, &[], &mut [], &mut count, &mut sum).unwrap();
    assert_eq!((count, sum), (1, 1));

    let mut counts = [5; 17];
    assert_eq!(
        observe_histogram(1, &[5; 17], &mut counts, &mut count, &mut sum),
        Err(MojoError::InvalidInput)
    );
    assert_eq!(counts, [5; 17]);
    assert_eq!((count, sum), (1, 1));
}

#[test]
fn metric_label_order_preserves_secondary_values_unicode_and_stable_duplicates() {
    let labels = [
        ("b", "x"),
        ("a", "z"),
        ("a", "a"),
        ("a", "a"),
        ("é", "x"),
        ("a", ""),
        ("A", "x"),
    ];
    assert_eq!(
        operational_metric_label_order(&labels),
        Ok(vec![6, 5, 2, 3, 1, 0, 4])
    );
    assert_eq!(operational_metric_label_order(&[]), Ok(vec![]));
    assert_eq!(operational_metric_label_order(&[("", "")]), Ok(vec![0]));
}

#[test]
fn metric_label_order_is_bounded_and_stable_at_capacity() {
    let mut labels = vec![("key", "value"); 65_536];
    assert_eq!(
        operational_metric_label_order(&labels),
        Ok((0..65_536).collect())
    );
    labels.push(("key", "value"));
    assert_eq!(
        operational_metric_label_order(&labels),
        Err(MojoError::InvalidInput)
    );

    let max_byte_label = "é".repeat(64);
    assert_eq!(
        operational_metric_label_order(&[(&max_byte_label, &max_byte_label)]),
        Ok(vec![0])
    );
    let too_long_label = "é".repeat(65);
    assert_eq!(
        operational_metric_label_order(&[("key", &too_long_label)]),
        Err(MojoError::InvalidInput)
    );
    assert_eq!(
        operational_metric_label_order(&[(&too_long_label, "value")]),
        Err(MojoError::InvalidInput)
    );
}
