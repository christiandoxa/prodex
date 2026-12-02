const SMART_CONTEXT_CALIBRATION_MAX_COUNT: usize = 256;
const SMART_CONTEXT_CALIBRATION_MAX_BYTES: usize = 4_096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmartContextCalibrationBucket<'a> {
    pub route: Option<&'a str>,
    pub model: Option<&'a str>,
    pub profile: Option<&'a str>,
    pub transport: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmartContextCalibrationSample<'a> {
    pub bucket: Option<SmartContextCalibrationBucket<'a>>,
    pub input_tokens: u64,
    pub cached_input_tokens: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmartContextCalibrationUsage {
    pub input_tokens: u64,
    pub cached_input_tokens: u64,
}

pub fn smart_context_calibration_models_match(
    target: &str,
    sample: &str,
) -> Result<bool, crate::KernelError> {
    Ok(normalized_model(target)? == normalized_model(sample)?)
}

fn normalized_model(model: &str) -> Result<String, crate::KernelError> {
    if model.len() > SMART_CONTEXT_CALIBRATION_MAX_BYTES || model.bytes().any(|byte| byte < 32) {
        return Err(crate::KernelError::InvalidInput);
    }
    Ok(model
        .split(['-', '_', ' '])
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("-")
        .to_ascii_lowercase())
}

fn model_family(model: &str) -> &str {
    let stem = model
        .strip_suffix("-latest")
        .or_else(|| model.strip_suffix("-preview"))
        .unwrap_or(model);
    for suffix in ["-mini", "-nano", "-codex"] {
        if let Some(family) = stem.strip_suffix(suffix) {
            return if family.is_empty() { model } else { family };
        }
    }
    if let Some(cut) = stem.len().checked_sub(11)
        && let Some((family, date)) = stem.split_at_checked(cut)
        && !family.is_empty()
        && date.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 0 | 5 | 8) {
                byte == b'-'
            } else {
                byte.is_ascii_digit()
            }
        })
    {
        return family;
    }
    if stem.is_empty() { model } else { stem }
}

fn matching_models(target: Option<&str>, sample: Option<&str>) -> bool {
    let Some((target, sample)) = target.zip(sample) else {
        return false;
    };
    let (Ok(target), Ok(sample)) = (normalized_model(target), normalized_model(sample)) else {
        return false;
    };
    !target.is_empty()
        && !sample.is_empty()
        && (target == sample || model_family(&target) == model_family(&sample))
}

pub fn smart_context_calibration_observed_input(
    target: Option<SmartContextCalibrationBucket<'_>>,
    samples: &[SmartContextCalibrationSample<'_>],
    observed_usage: &[SmartContextCalibrationUsage],
) -> Result<Option<u64>, crate::KernelError> {
    if samples.len() > SMART_CONTEXT_CALIBRATION_MAX_COUNT
        || observed_usage.len() > SMART_CONTEXT_CALIBRATION_MAX_COUNT
        || target
            .into_iter()
            .chain(samples.iter().filter_map(|sample| sample.bucket))
            .flat_map(|bucket| [bucket.route, bucket.model, bucket.profile, bucket.transport])
            .flatten()
            .any(|field| field.len() > SMART_CONTEXT_CALIBRATION_MAX_BYTES)
    {
        return Err(crate::KernelError::InvalidInput);
    }
    if samples.is_empty() {
        return Ok(observed_usage
            .iter()
            .rev()
            .filter_map(|usage| accounted(usage.input_tokens, usage.cached_input_tokens))
            .take(4)
            .max());
    }
    let select = |compatible: &dyn Fn(Option<SmartContextCalibrationBucket<'_>>) -> bool| {
        samples
            .iter()
            .rev()
            .filter(|sample| compatible(sample.bucket))
            .filter_map(|sample| accounted(sample.input_tokens, sample.cached_input_tokens))
            .take(4)
            .max()
    };
    let exact = select(&|sample| target == sample);
    let Some(target) = target else {
        return Ok(exact);
    };
    Ok(exact
        .or_else(|| {
            select(&|sample| {
                sample.is_some_and(|sample| matching_models(target.model, sample.model))
            })
        })
        .or_else(|| {
            select(&|sample| {
                sample.is_some_and(|sample| {
                    matched(target.profile, sample.profile) && matched(target.route, sample.route)
                })
            })
        })
        .or_else(|| {
            select(&|sample| {
                sample.is_none_or(|sample| {
                    matched(target.route, sample.route)
                        && matched(target.transport, sample.transport)
                        || sample.route.is_none_or(|route| target.route == Some(route))
                            && sample
                                .profile
                                .is_none_or(|profile| target.profile == Some(profile))
                            && sample
                                .transport
                                .is_none_or(|transport| target.transport == Some(transport))
                            && (sample.model.is_none()
                                || matching_models(target.model, sample.model))
                })
            })
        }))
}

fn accounted(input: u64, cached: u64) -> Option<u64> {
    if input > 0 {
        Some(input)
    } else {
        (cached > 0).then_some(cached)
    }
}

fn matched(target: Option<&str>, sample: Option<&str>) -> bool {
    target.is_some_and(|target| !target.is_empty() && sample == Some(target))
}
