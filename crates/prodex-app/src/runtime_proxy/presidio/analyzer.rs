//! Presidio analyzer language selection and result merge helpers.

use super::findings::PresidioAnalyzerResult;

pub(super) fn detect_presidio_language<'a>(
    text: &str,
    candidates: &'a [String],
) -> Option<&'a str> {
    let first = candidates.first()?;
    if candidates.len() == 1 {
        return Some(first);
    }
    let text = text.to_lowercase();
    let score = |keywords: &[&str]| {
        keywords
            .iter()
            .filter(|&&keyword| text.contains(keyword))
            .count()
    };
    let indonesian = score(&[
        "yang", "dan", "di", "ke", "dari", "saya", "kami", "anda", "nomor", "nama", "alamat",
        "tanggal", "lahir", "dengan", "untuk",
    ]);
    let english = score(&[
        "the", "and", "to", "from", "my", "name", "phone", "email", "address", "with", "for",
        "birth",
    ]);
    let preferred = match indonesian.cmp(&english) {
        std::cmp::Ordering::Greater => "id",
        std::cmp::Ordering::Less => "en",
        std::cmp::Ordering::Equal => return Some(first),
    };
    Some(
        candidates
            .iter()
            .find(|candidate| candidate.as_str() == preferred)
            .unwrap_or(first),
    )
}

pub(super) fn merge_presidio_analyzer_results(
    results: Vec<PresidioAnalyzerResult>,
) -> anyhow::Result<Vec<PresidioAnalyzerResult>> {
    let facts = results
        .iter()
        .map(|result| prodex_mojo_core::redaction::AnalyzerFinding {
            start: result.start,
            end: result.end,
            score: result.score,
            entity: &result.entity_type,
        })
        .collect::<Vec<_>>();
    let plan = prodex_mojo_core::redaction::analyzer_merge_plan(&facts).map_err(|error| {
        anyhow::anyhow!("compiled Mojo Presidio analyzer merge failed: {error:?}")
    })?;
    Ok(plan
        .into_iter()
        .map(|selected| {
            let mut result = results[selected.source as usize].clone();
            result.start = selected.start as usize;
            result.end = selected.end as usize;
            result.score = selected.score;
            result
        })
        .collect())
}

#[cfg(test)]
#[path = "analyzer_tests.rs"]
mod tests;
