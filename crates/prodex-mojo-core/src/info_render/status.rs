use super::{MojoError, render};

const STATUS_RUNTIME_PROFILE: i64 = 22;
pub(super) const STATUS_PROFILE_FILTER: i64 = 20;
pub(super) const STATUS_TOKEN_PLAN: i64 = 21;
pub(super) const STATUS_HISTORY_LIMIT: usize = 64;
/// One parsed status token event passed to Mojo for ordering and history selection.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InfoStatusTokenEvent<'a> {
    pub timestamp: &'a str,
    pub request: Option<u64>,
    pub profile: &'a str,
    pub input_tokens: u64,
    pub output_tokens: u64,
}

/// Mojo-selected first/latest status events and bounded chronological token history.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InfoStatusTokenPlan {
    pub first_index: Option<usize>,
    pub latest_index: Option<usize>,
    pub history: Vec<u64>,
}

/// Runtime profile candidate used by the status precedence policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InfoStatusRuntimeCandidate<'a> {
    pub timestamp: i64,
    pub profile: &'a str,
}

/// Selected source for the profile shown by `prodex status`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InfoStatusProfileChoice {
    Active,
    Token,
    Runtime(usize),
}

/// Return eligible status profile positions in their input order.
pub fn status_profile_indices(eligible: &[bool]) -> Result<Vec<usize>, MojoError> {
    let output = render(
        STATUS_PROFILE_FILTER,
        &[],
        &eligible
            .iter()
            .map(|value| u64::from(*value))
            .collect::<Vec<_>>(),
        &[],
        0,
    )?;
    if output.is_empty() {
        return Ok(Vec::new());
    }
    let mut previous = None;
    output
        .split(',')
        .map(|value| {
            let index = value
                .parse::<usize>()
                .map_err(|_| MojoError::InvalidOutput)?;
            if index >= eligible.len()
                || !eligible[index]
                || previous.is_some_and(|previous| index <= previous)
            {
                return Err(MojoError::InvalidOutput);
            }
            previous = Some(index);
            Ok(index)
        })
        .collect()
}

/// Select the chronological token history and first/latest event in Mojo.
pub fn status_token_plan(
    events: &[InfoStatusTokenEvent<'_>],
) -> Result<InfoStatusTokenPlan, MojoError> {
    let mut unsigned = Vec::with_capacity(events.len().saturating_mul(4));
    let mut texts = Vec::with_capacity(events.len().saturating_mul(2));
    for event in events {
        unsigned.extend([
            u64::from(event.request.is_some()),
            event.request.unwrap_or_default(),
            event.input_tokens,
            event.output_tokens,
        ]);
        texts.extend([event.timestamp, event.profile]);
    }
    let output = render(STATUS_TOKEN_PLAN, &[], &unsigned, &texts, 0)?;
    parse_status_token_plan(&output, events.len())
}

/// Resolve the profile precedence used by status from active, token, and runtime inputs.
pub fn status_profile_choice(
    runtime_process_count: usize,
    active_profile: &str,
    token_profile: Option<&str>,
    runtime_candidates: &[InfoStatusRuntimeCandidate<'_>],
) -> Result<InfoStatusProfileChoice, MojoError> {
    let mut texts = Vec::with_capacity(runtime_candidates.len().saturating_add(2));
    texts.extend([active_profile, token_profile.unwrap_or_default()]);
    texts.extend(runtime_candidates.iter().map(|candidate| candidate.profile));
    let signed = runtime_candidates
        .iter()
        .map(|candidate| candidate.timestamp)
        .collect::<Vec<_>>();
    let output = render(
        STATUS_RUNTIME_PROFILE,
        &signed,
        &[u64::from(runtime_process_count > 0)],
        &texts,
        u64::from(token_profile.is_some()),
    )?;
    let selected = output
        .parse::<usize>()
        .map_err(|_| MojoError::InvalidOutput)?;
    match selected {
        0 => Ok(InfoStatusProfileChoice::Active),
        1 if token_profile.is_some() => Ok(InfoStatusProfileChoice::Token),
        index if index >= 2 && index - 2 < runtime_candidates.len() => {
            Ok(InfoStatusProfileChoice::Runtime(index - 2))
        }
        _ => Err(MojoError::InvalidOutput),
    }
}

fn parse_status_token_plan(
    output: &str,
    event_count: usize,
) -> Result<InfoStatusTokenPlan, MojoError> {
    let mut parts = output.splitn(4, ';');
    let first_index = parse_status_index(parts.next().ok_or(MojoError::InvalidOutput)?)?;
    let latest_index = parse_status_index(parts.next().ok_or(MojoError::InvalidOutput)?)?;
    let history_count = parts
        .next()
        .ok_or(MojoError::InvalidOutput)?
        .parse::<usize>()
        .map_err(|_| MojoError::InvalidOutput)?;
    let history_text = parts.next().ok_or(MojoError::InvalidOutput)?;
    if first_index.is_some_and(|index| index >= event_count)
        || latest_index.is_some_and(|index| index >= event_count)
        || first_index.is_some_and(|first| latest_index.is_some_and(|last| first > last))
        || history_count > event_count.min(STATUS_HISTORY_LIMIT)
        || (event_count == 0) != first_index.is_none()
        || first_index.is_none() != latest_index.is_none()
    {
        return Err(MojoError::InvalidOutput);
    }
    let history = if history_count == 0 {
        if !history_text.is_empty() {
            return Err(MojoError::InvalidOutput);
        }
        Vec::new()
    } else {
        let values = history_text
            .split(',')
            .map(|value| value.parse::<u64>().map_err(|_| MojoError::InvalidOutput))
            .collect::<Result<Vec<_>, _>>()?;
        if values.len() != history_count {
            return Err(MojoError::InvalidOutput);
        }
        values
    };
    Ok(InfoStatusTokenPlan {
        first_index,
        latest_index,
        history,
    })
}

fn parse_status_index(value: &str) -> Result<Option<usize>, MojoError> {
    if value == "-" {
        Ok(None)
    } else {
        value
            .parse::<usize>()
            .map(Some)
            .map_err(|_| MojoError::InvalidOutput)
    }
}
