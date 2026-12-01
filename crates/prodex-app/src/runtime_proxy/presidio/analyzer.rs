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
    mut results: Vec<PresidioAnalyzerResult>,
) -> anyhow::Result<Vec<PresidioAnalyzerResult>> {
    if results
        .iter()
        .any(|result| result.start > result.end || !result.score.is_finite())
    {
        anyhow::bail!("Presidio Analyzer returned invalid finding metadata");
    }
    // Stable ties retain the original language, including equal signed-zero scores.
    results.sort_by(|left, right| {
        left.start
            .cmp(&right.start)
            .then_with(|| left.end.cmp(&right.end))
            .then_with(|| {
                right
                    .score
                    .partial_cmp(&left.score)
                    .unwrap_or(std::cmp::Ordering::Equal)
            })
            .then_with(|| right.entity_type.cmp(&left.entity_type))
    });

    // `candidate` is removed when merged into the previous retained finding.
    results.dedup_by(|candidate, previous| {
        let duplicate = previous.start == candidate.start
            && previous.end == candidate.end
            && previous.entity_type == candidate.entity_type;
        let overlaps = candidate.start < previous.end && candidate.end > previous.start;
        let stronger = candidate.score > previous.score;
        let longer = candidate.score == previous.score
            && candidate.end - candidate.start > previous.end - previous.start;
        if !(duplicate || overlaps && (stronger || longer)) {
            return false;
        }

        let contained = (candidate.start >= previous.start && candidate.end <= previous.end)
            || (previous.start >= candidate.start && previous.end <= candidate.end);
        if stronger {
            if !contained {
                candidate.start = candidate.start.min(previous.start);
                candidate.end = candidate.end.max(previous.end);
            }
            std::mem::swap(candidate, previous);
        }
        duplicate || contained || stronger
    });
    Ok(results)
}

#[cfg(test)]
#[path = "analyzer_tests.rs"]
mod tests;
