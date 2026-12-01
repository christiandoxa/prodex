use crate::MojoError;

const MAX_HISTOGRAM_BUCKETS: usize = 16;
const MAX_METRIC_NAME_BYTES: usize = 128;
const MAX_METRIC_LABEL_BYTES: usize = 128;
const MAX_METRIC_LABEL_PAIRS: usize = 65_536;

/// Plans bounded operational histogram bucket limits from a metric name.
pub fn histogram_bucket_bounds(metric_name: &str) -> Result<Vec<u64>, MojoError> {
    if metric_name.len() > MAX_METRIC_NAME_BYTES {
        return Err(MojoError::InvalidInput);
    }
    Ok(if metric_name.ends_with("_microseconds") {
        vec![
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
            120_000_000,
        ]
    } else {
        vec![
            1, 2, 5, 10, 25, 50, 100, 250, 500, 1_000, 2_500, 5_000, 10_000, 30_000, 120_000,
        ]
    })
}

/// Updates cumulative histogram buckets, count, and sum with saturating arithmetic.
/// Bounds and counts must have equal lengths of at most 16. Errors leave state unchanged.
pub fn observe_histogram(
    observation: u64,
    bounds: &[u64],
    counts: &mut [u64],
    count: &mut u64,
    sum: &mut u64,
) -> Result<(), MojoError> {
    if bounds.len() != counts.len() || bounds.len() > MAX_HISTOGRAM_BUCKETS {
        return Err(MojoError::InvalidInput);
    }
    *count = count.saturating_add(1);
    *sum = sum.saturating_add(observation);
    for (&bound, bucket_count) in bounds.iter().zip(counts) {
        if observation <= bound {
            *bucket_count = bucket_count.saturating_add(1);
        }
    }
    Ok(())
}

/// Returns original indices sorted by key, then value, then input order for ties.
/// Accepts at most 65,536 pairs of UTF-8 strings bounded to 128 bytes each.
pub fn operational_metric_label_order(labels: &[(&str, &str)]) -> Result<Vec<usize>, MojoError> {
    if labels.len() > MAX_METRIC_LABEL_PAIRS
        || labels.iter().any(|(key, value)| {
            key.len() > MAX_METRIC_LABEL_BYTES || value.len() > MAX_METRIC_LABEL_BYTES
        })
    {
        return Err(MojoError::InvalidInput);
    }
    let mut indices: Vec<_> = (0..labels.len()).collect();
    indices.sort_unstable_by_key(|&index| (labels[index], index));
    Ok(indices)
}
