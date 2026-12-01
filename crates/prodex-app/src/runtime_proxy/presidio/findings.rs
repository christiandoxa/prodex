//! Presidio finding normalization and domain inspection conversion.

use anyhow::{Context, Result};
use prodex_domain::{
    ContentLocation, DataClassification, DetectorId, DetectorRevisionId, FindingKind,
    InspectionCoverage, InspectionFinding, InspectionLimits, InspectionModelError,
    InspectionReasonCode, InspectionResult, InspectionTag,
};
use std::ops::RangeInclusive;

use super::json_body::PresidioJsonString;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct ApplicationInspectionSource {
    pub(super) coverage: InspectionCoverage,
    pub(super) findings: Vec<InspectionFinding>,
    pub(super) masked_findings: Vec<FindingKind>,
    pub(super) tags: Vec<InspectionTag>,
    pub(super) reason_codes: Vec<InspectionReasonCode>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ApplicationInspectionPlan {
    pub(super) result: InspectionResult,
    pub(super) masked_findings: Vec<FindingKind>,
}

#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub(super) struct PresidioAnalyzerResult {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) score: f64,
    pub(super) entity_type: String,
    #[serde(default)]
    pub(super) language: String,
}

pub(super) fn runtime_presidio_inspection_source(
    coverage: InspectionCoverage,
    findings: Vec<InspectionFinding>,
    masked: bool,
) -> Result<ApplicationInspectionSource> {
    runtime_inspection_source(coverage, findings, masked, "presidio.finding")
}

pub(super) fn runtime_local_inspection_source(
    coverage: InspectionCoverage,
    findings: Vec<InspectionFinding>,
    masked: bool,
) -> Result<ApplicationInspectionSource> {
    runtime_inspection_source(coverage, findings, masked, "local.finding")
}

fn runtime_inspection_source(
    coverage: InspectionCoverage,
    findings: Vec<InspectionFinding>,
    masked: bool,
    finding_reason: &'static str,
) -> Result<ApplicationInspectionSource> {
    let has_findings = !findings.is_empty();
    let masked_findings = if masked {
        let mut kinds = findings
            .iter()
            .map(|finding| finding.kind())
            .collect::<Vec<_>>();
        kinds.sort();
        kinds.dedup();
        kinds
    } else {
        Vec::new()
    };
    Ok(ApplicationInspectionSource {
        coverage,
        findings,
        masked_findings,
        tags: has_findings
            .then(|| InspectionTag::new("sensitive-data"))
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .context("invalid inspection tag")?,
        reason_codes: has_findings
            .then(|| InspectionReasonCode::new(finding_reason))
            .into_iter()
            .collect::<Result<Vec<_>, _>>()
            .context("invalid inspection reason code")?,
    })
}

pub(super) fn runtime_presidio_unavailable_source(
    reason: &'static str,
) -> Result<ApplicationInspectionSource> {
    Ok(ApplicationInspectionSource {
        coverage: InspectionCoverage::Unsupported,
        findings: Vec::new(),
        masked_findings: Vec::new(),
        tags: Vec::new(),
        reason_codes: vec![
            InspectionReasonCode::new(reason).context("invalid inspection reason code")?,
        ],
    })
}

pub(super) fn runtime_presidio_inspection_plan(
    sources: Vec<ApplicationInspectionSource>,
    default_classification: DataClassification,
    detector_revision: &DetectorRevisionId,
) -> Result<ApplicationInspectionPlan> {
    let limits = InspectionLimits::default();
    if sources.len() > limits.max_detectors {
        anyhow::bail!("too many inspection sources");
    }
    for source in &sources {
        if source.masked_findings.len() > FindingKind::ALL.len() {
            anyhow::bail!("too many masked finding kinds");
        }
    }
    let mut finding_count = 0_usize;
    let mut tag_count = 0_usize;
    let mut reason_count = 0_usize;
    for source in &sources {
        finding_count = finding_count.saturating_add(source.findings.len());
        tag_count = tag_count.saturating_add(source.tags.len());
        reason_count = reason_count.saturating_add(source.reason_codes.len());
    }
    if finding_count > limits.max_findings
        || tag_count > limits.max_tags
        || reason_count > limits.max_reason_codes
    {
        return Err(InspectionModelError::LimitExceeded)
            .context("failed to build inspection result");
    }

    let coverage = sources
        .iter()
        .map(|source| source.coverage)
        .reduce(InspectionCoverage::combine)
        .unwrap_or(InspectionCoverage::Unsupported);
    let mut classification = default_classification;
    let mut masked = [false; FindingKind::ALL.len()];
    let mut findings = Vec::with_capacity(finding_count);
    let mut tags = Vec::with_capacity(tag_count);
    let mut reason_codes = Vec::with_capacity(reason_count);
    for source in sources {
        let mut available = [false; FindingKind::ALL.len()];
        for finding in &source.findings {
            let kind = finding.kind();
            classification = classification.raised_to(kind.minimum_classification());
            available[kind as usize] = true;
        }
        for kind in source.masked_findings {
            masked[kind as usize] |= available[kind as usize];
        }
        findings.extend(source.findings);
        tags.extend(source.tags);
        reason_codes.extend(source.reason_codes);
    }
    let masked_findings = FindingKind::ALL
        .into_iter()
        .filter(|kind| masked[*kind as usize])
        .collect();

    let result = InspectionResult::new(
        coverage,
        classification,
        findings,
        tags,
        reason_codes,
        detector_revision.clone(),
        limits,
    )
    .context("failed to build inspection result")?;
    Ok(ApplicationInspectionPlan {
        result,
        masked_findings,
    })
}

pub(super) fn runtime_presidio_findings(
    values: &[PresidioJsonString],
    separator: &str,
    findings: &[PresidioAnalyzerResult],
) -> Result<Vec<InspectionFinding>> {
    let ranges = presidio_value_ranges(values, separator, findings)?;
    // Validate all analyzer findings before building domain locations from JSON paths.
    let localized = findings
        .iter()
        .map(|finding| {
            let (value_index, value_start) = containing_value(&ranges, finding)
                .context("Presidio finding crossed a content-field boundary")?;
            let score = finding.score;
            if !score.is_finite() || !(0.0..=1.0).contains(&score) {
                anyhow::bail!("Presidio returned an invalid confidence score");
            }
            let value = &values[value_index];
            let mut offsets = value.text.char_indices();
            let start_byte = offsets
                .nth(finding.start - value_start)
                .map_or(value.text.len(), |(index, _)| index);
            let end_byte = match finding.end - finding.start {
                0 => start_byte,
                width => offsets
                    .nth(width - 1)
                    .map_or(value.text.len(), |(index, _)| index),
            };
            Ok((
                &value.path,
                start_byte..end_byte,
                (score * 10_000.0).round() as u16,
                presidio_finding_kind(&finding.entity_type),
            ))
        })
        .collect::<Result<Vec<_>>>()?;

    localized
        .into_iter()
        .map(|(path, bytes, confidence, kind)| {
            Ok(InspectionFinding::new(
                kind,
                ContentLocation::new(path, bytes.start, bytes.end)?,
                confidence,
                DetectorId::new("presidio")?,
            )?)
        })
        .collect()
}

pub(super) fn retain_findings_within_json_values(
    findings: &mut Vec<PresidioAnalyzerResult>,
    values: &[PresidioJsonString],
    separator: &str,
) -> Result<()> {
    let ranges = presidio_value_ranges(values, separator, findings)?;
    findings.retain(|finding| containing_value(&ranges, finding).is_some());
    Ok(())
}

fn presidio_value_ranges(
    values: &[PresidioJsonString],
    separator: &str,
    findings: &[PresidioAnalyzerResult],
) -> Result<Vec<RangeInclusive<usize>>> {
    if findings.iter().any(|finding| finding.start > finding.end) {
        anyhow::bail!("Presidio returned an inverted finding range");
    }
    let separator_chars = separator.chars().count();
    let mut cursor = 0_usize;
    let mut ranges = Vec::with_capacity(values.len());
    for value in values {
        let end = cursor
            .checked_add(value.text.chars().count())
            .context("Presidio content offset overflow")?;
        ranges.push(cursor..=end);
        cursor = end
            .checked_add(separator_chars)
            .context("Presidio content offset overflow")?;
    }
    Ok(ranges)
}

fn containing_value(
    ranges: &[RangeInclusive<usize>],
    finding: &PresidioAnalyzerResult,
) -> Option<(usize, usize)> {
    // Offsets at shared field boundaries belong to the first field that contains the span.
    let index = ranges.partition_point(|range| *range.end() < finding.end);
    let start = *ranges.get(index)?.start();
    (start <= finding.start).then_some((index, start))
}

fn presidio_finding_kind(entity_type: &str) -> FindingKind {
    match entity_type {
        "EMAIL_ADDRESS" => FindingKind::EmailAddress,
        "PHONE_NUMBER" => FindingKind::PhoneNumber,
        "PERSON" => FindingKind::PersonName,
        "LOCATION" => FindingKind::PhysicalAddress,
        "CREDIT_CARD" => FindingKind::PaymentCard,
        "IBAN_CODE" | "CRYPTO" => FindingKind::FinancialAccount,
        "API_KEY" => FindingKind::ApiKey,
        "ACCESS_TOKEN" => FindingKind::AccessToken,
        "PRIVATE_KEY" => FindingKind::PrivateKey,
        "PASSWORD" => FindingKind::Password,
        value if value.ends_with("_ID") || value.ends_with("_SSN") => FindingKind::GovernmentId,
        _ => FindingKind::TenantSensitive,
    }
}

#[cfg(test)]
#[path = "findings/aggregation_tests.rs"]
mod aggregation_tests;

#[cfg(test)]
mod tests {
    use super::super::json_body::PresidioJsonString;
    use super::*;

    #[test]
    fn presidio_finding_localization_preserves_all_entity_kinds_and_rounding() {
        let value = PresidioJsonString {
            path: "$.input".to_string(),
            text: "🧭".to_string(),
            sensitive_kind: None,
        };
        for (entity, kind) in [
            ("EMAIL_ADDRESS", FindingKind::EmailAddress),
            ("PHONE_NUMBER", FindingKind::PhoneNumber),
            ("PERSON", FindingKind::PersonName),
            ("LOCATION", FindingKind::PhysicalAddress),
            ("CREDIT_CARD", FindingKind::PaymentCard),
            ("IBAN_CODE", FindingKind::FinancialAccount),
            ("CRYPTO", FindingKind::FinancialAccount),
            ("API_KEY", FindingKind::ApiKey),
            ("ACCESS_TOKEN", FindingKind::AccessToken),
            ("PRIVATE_KEY", FindingKind::PrivateKey),
            ("PASSWORD", FindingKind::Password),
            ("NATIONAL_ID", FindingKind::GovernmentId),
            ("CUSTOM_SSN", FindingKind::GovernmentId),
            ("custom_ssn", FindingKind::TenantSensitive),
        ] {
            for (score, confidence) in [
                (-0.0, 0),
                (0.00005_f64.next_down(), 0),
                (0.00005, 1),
                (0.00005_f64.next_up(), 1),
                (1.0, 10_000),
            ] {
                let finding = PresidioAnalyzerResult {
                    start: 0,
                    end: 1,
                    score,
                    entity_type: entity.to_string(),
                    language: "en".to_string(),
                };
                let result =
                    runtime_presidio_findings(std::slice::from_ref(&value), "", &[finding])
                        .unwrap();
                assert_eq!(result[0].kind(), kind, "{entity}");
                assert_eq!(result[0].location().byte_range(), 0..4);
                assert_eq!(result[0].confidence_basis_points(), confidence);
            }
        }
    }

    #[test]
    fn presidio_localizes_unicode_separators_and_shared_boundaries() {
        let values = [
            PresidioJsonString {
                path: "$.input[0]".to_string(),
                text: "é".to_string(),
                sensitive_kind: None,
            },
            PresidioJsonString {
                path: "$.input[1]".to_string(),
                text: "🧭東".to_string(),
                sensitive_kind: None,
            },
        ];
        let finding = |start, end| PresidioAnalyzerResult {
            start,
            end,
            score: 0.99,
            entity_type: "PERSON".to_string(),
            language: "en".to_string(),
        };

        let separated = runtime_presidio_findings(&values, "\0🔐", &[finding(4, 5)]).unwrap();
        assert_eq!(separated[0].location().field_path(), "$.input[1]");
        assert_eq!(separated[0].location().byte_range(), 4..7);
        let shared = runtime_presidio_findings(&values, "", &[finding(1, 1)]).unwrap();
        assert_eq!(shared[0].location().field_path(), "$.input[0]");
        assert_eq!(shared[0].location().byte_range(), 2..2);
    }

    #[test]
    fn presidio_validates_spans_before_building_locations_or_mutating_filter_input() {
        let values = [PresidioJsonString {
            path: "invalid path".to_string(),
            text: "a".to_string(),
            sensitive_kind: None,
        }];
        let finding = |start, end| PresidioAnalyzerResult {
            start,
            end,
            score: 0.99,
            entity_type: "PERSON".to_string(),
            language: "en".to_string(),
        };
        let mut findings = vec![finding(0, 1), finding(0, 2)];
        let error = runtime_presidio_findings(&values, "", &findings).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Presidio finding crossed a content-field boundary"
        );

        findings.push(finding(1, 0));
        let error = retain_findings_within_json_values(&mut findings, &values, "").unwrap_err();
        assert_eq!(
            error.to_string(),
            "Presidio returned an inverted finding range"
        );
        assert_eq!(
            findings
                .iter()
                .map(|finding| (finding.start, finding.end))
                .collect::<Vec<_>>(),
            [(0, 1), (0, 2), (1, 0)]
        );
    }

    #[test]
    fn presidio_rejects_malformed_finding_metadata() {
        let error = runtime_presidio_findings(
            &[PresidioJsonString {
                path: "$.input".to_string(),
                text: "safe".to_string(),
                sensitive_kind: None,
            }],
            "",
            &[PresidioAnalyzerResult {
                start: 0,
                end: 4,
                score: f64::NAN,
                entity_type: "PERSON".to_string(),
                language: "en".to_string(),
            }],
        )
        .unwrap_err();

        assert!(error.to_string().contains("invalid confidence score"));
    }
}
