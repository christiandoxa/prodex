use super::super::*;

pub(crate) fn runtime_last_chance_candidate_eligible(
    input: prodex_kernel::runtime::LastChanceCandidateInput,
) -> Result<bool> {
    prodex_kernel::runtime::last_chance_candidate_eligible(input)
        .map_err(|error| anyhow::anyhow!("invalid last-chance candidate input: {error:?}"))
}
