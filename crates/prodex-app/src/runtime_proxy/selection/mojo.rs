use super::super::*;

pub(crate) fn runtime_last_chance_candidate_eligible(
    input: prodex_mojo_core::runtime::LastChanceCandidateInput,
) -> Result<bool> {
    prodex_mojo_core::runtime::last_chance_candidate_eligible(input)
        .map_err(|error| anyhow::anyhow!("invalid last-chance candidate input: {error:?}"))
}

pub(crate) fn runtime_profile_selection_backoff_active(
    retry_until: Option<i64>,
    transport_until: Option<i64>,
    circuit_until: Option<i64>,
    now: i64,
) -> Result<bool> {
    prodex_mojo_core::runtime::profile_selection_backoff_active(
        retry_until,
        transport_until,
        circuit_until,
        now,
    )
    .map_err(|error| anyhow::anyhow!("Mojo selection-backoff planning failed: {error:?}"))
}
