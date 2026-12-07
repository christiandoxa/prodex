use prodex_domain::{
    ContentLocation, DataClassification, DetectorId, DetectorRevisionId, FindingKind,
    InspectionCoverage, InspectionFinding, InspectionLimits, InspectionModelError,
    InspectionReasonCode, InspectionResult, InspectionTag,
};

fn finding(kind: FindingKind, path: &str) -> InspectionFinding {
    InspectionFinding::new(
        kind,
        ContentLocation::new(path, 4, 20).unwrap(),
        9_900,
        DetectorId::new("local.secret-v1").unwrap(),
    )
    .unwrap()
}

fn finding_at(
    kind: FindingKind,
    path: &str,
    start_byte: usize,
    end_byte: usize,
    confidence_basis_points: u16,
    detector_id: &str,
) -> InspectionFinding {
    InspectionFinding::new(
        kind,
        ContentLocation::new(path, start_byte, end_byte).unwrap(),
        confidence_basis_points,
        DetectorId::new(detector_id).unwrap(),
    )
    .unwrap()
}

#[test]
fn inspection_result_is_bounded_deterministic_and_content_free() {
    let result = InspectionResult::new(
        InspectionCoverage::Full,
        DataClassification::Restricted,
        vec![
            finding(FindingKind::ApiKey, "$.input[1].content"),
            finding(
                FindingKind::EmailAddress,
                "$.tools[0].function.arguments.*.content",
            ),
        ],
        vec![
            InspectionTag::new("secret").unwrap(),
            InspectionTag::new("secret").unwrap(),
        ],
        vec![InspectionReasonCode::new("detector.finding").unwrap()],
        DetectorRevisionId::new("detectors-2026-07-13").unwrap(),
        InspectionLimits::default(),
    )
    .unwrap();

    assert_eq!(result.classification(), DataClassification::Restricted);
    assert_eq!(result.findings().len(), 2);
    assert_eq!(
        result.findings()[0].location().field_path(),
        "$.input[1].content"
    );
    assert_eq!(result.tags().len(), 1);
    let debug = format!("{result:?}");
    assert!(!debug.contains("$.input"));
    assert!(!debug.contains("local.secret-v1"));
}

#[test]
fn inspection_result_rejects_weak_classification_and_excess_findings() {
    let error = InspectionResult::new(
        InspectionCoverage::Full,
        DataClassification::Confidential,
        vec![finding(FindingKind::PrivateKey, "$.input")],
        Vec::new(),
        Vec::new(),
        DetectorRevisionId::new("detectors-v1").unwrap(),
        InspectionLimits::default(),
    )
    .unwrap_err();
    assert_eq!(error, InspectionModelError::ClassificationTooLow);

    let limits = InspectionLimits::new(1, 1, 1, 1).unwrap();
    let error = InspectionResult::new(
        InspectionCoverage::Partial,
        DataClassification::Restricted,
        vec![
            finding(FindingKind::ApiKey, "$.input[0]"),
            finding(FindingKind::ApiKey, "$.input[1]"),
        ],
        Vec::new(),
        Vec::new(),
        DetectorRevisionId::new("detectors-v1").unwrap(),
        limits,
    )
    .unwrap_err();
    assert_eq!(error, InspectionModelError::LimitExceeded);
}

#[test]
fn inspection_result_limits_distinct_detectors() {
    let limits = InspectionLimits::new(1, 2, 1, 1).unwrap();
    let inspect = |second_detector| {
        InspectionResult::new(
            InspectionCoverage::Partial,
            DataClassification::Restricted,
            vec![
                finding_at(FindingKind::ApiKey, "$.input[0]", 0, 1, 9_000, "detector.a"),
                finding_at(
                    FindingKind::ApiKey,
                    "$.input[1]",
                    0,
                    1,
                    9_000,
                    second_detector,
                ),
            ],
            Vec::new(),
            Vec::new(),
            DetectorRevisionId::new("detectors-v1").unwrap(),
            limits,
        )
    };

    assert_eq!(inspect("detector.a").unwrap().findings().len(), 2);
    assert_eq!(
        inspect("detector.b").unwrap_err(),
        InspectionModelError::LimitExceeded
    );
}

#[test]
fn inspection_result_ordering_uses_kernel_key_and_deduplicates() {
    let result = InspectionResult::new(
        InspectionCoverage::Full,
        DataClassification::Restricted,
        vec![
            finding_at(FindingKind::ApiKey, "$.input[1]", 1, 2, 9_000, "detector.b"),
            finding_at(FindingKind::ApiKey, "$.input[0]", 2, 5, 9_000, "detector.b"),
            finding_at(
                FindingKind::EmailAddress,
                "$.input[0]",
                2,
                5,
                8_000,
                "detector.a",
            ),
            finding_at(FindingKind::ApiKey, "$.input[0]", 2, 5, 9_000, "detector.a"),
            finding_at(FindingKind::ApiKey, "$.input[0]", 2, 5, 7_000, "detector.a"),
        ],
        vec![
            InspectionTag::new("secret").unwrap(),
            InspectionTag::new("alpha").unwrap(),
            InspectionTag::new("secret").unwrap(),
            InspectionTag::new("beta").unwrap(),
            InspectionTag::new("alpha").unwrap(),
        ],
        vec![
            InspectionReasonCode::new("zeta").unwrap(),
            InspectionReasonCode::new("alpha").unwrap(),
            InspectionReasonCode::new("zeta").unwrap(),
        ],
        DetectorRevisionId::new("detectors-v1").unwrap(),
        InspectionLimits::default(),
    )
    .unwrap();

    let findings = result
        .findings()
        .iter()
        .map(|finding| {
            (
                finding.location().field_path(),
                finding.kind(),
                finding.detector_id().as_str(),
                finding.confidence_basis_points(),
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        findings,
        vec![
            ("$.input[0]", FindingKind::EmailAddress, "detector.a", 8_000),
            ("$.input[0]", FindingKind::ApiKey, "detector.a", 7_000),
            ("$.input[0]", FindingKind::ApiKey, "detector.a", 9_000),
            ("$.input[0]", FindingKind::ApiKey, "detector.b", 9_000),
            ("$.input[1]", FindingKind::ApiKey, "detector.b", 9_000),
        ]
    );
    assert_eq!(
        result
            .tags()
            .iter()
            .map(InspectionTag::as_str)
            .collect::<Vec<_>>(),
        ["alpha", "beta", "secret"]
    );
    assert_eq!(
        result
            .reason_codes()
            .iter()
            .map(InspectionReasonCode::as_str)
            .collect::<Vec<_>>(),
        ["alpha", "zeta"]
    );
}

#[test]
fn inspection_result_enforces_absolute_bounds_before_deduplication() {
    let limits = InspectionLimits {
        max_tags: usize::MAX,
        ..InspectionLimits::default()
    };
    let tags = vec![InspectionTag::new("duplicate").unwrap(); 33];
    assert_eq!(
        InspectionResult::new(
            InspectionCoverage::Full,
            DataClassification::Public,
            Vec::new(),
            tags,
            Vec::new(),
            DetectorRevisionId::new("fixture.v1").unwrap(),
            limits,
        ),
        Err(InspectionModelError::LimitExceeded)
    );
}

#[test]
fn classification_and_coverage_only_move_conservatively() {
    assert_eq!(
        DataClassification::Internal.raised_to(DataClassification::Restricted),
        DataClassification::Restricted
    );
    assert_eq!(
        InspectionCoverage::Full.combine(InspectionCoverage::Unsupported),
        InspectionCoverage::Partial
    );
    assert_eq!(
        InspectionCoverage::Unsupported.combine(InspectionCoverage::Unsupported),
        InspectionCoverage::Unsupported
    );
}
#[test]
fn finding_minimum_classifications_preserve_the_privacy_floor() {
    let expected = [
        DataClassification::Confidential,
        DataClassification::Confidential,
        DataClassification::Confidential,
        DataClassification::Confidential,
        DataClassification::Restricted,
        DataClassification::Restricted,
        DataClassification::Restricted,
        DataClassification::Restricted,
        DataClassification::Restricted,
        DataClassification::Restricted,
        DataClassification::Restricted,
        DataClassification::Confidential,
    ];
    for (kind, expected) in FindingKind::ALL.into_iter().zip(expected) {
        assert_eq!(kind.minimum_classification(), expected, "kind={kind:?}");
    }
}

#[test]
fn governance_labels_and_validation_boundaries_stay_stable() {
    assert_eq!(DataClassification::Public.as_str(), "public");
    assert_eq!(DataClassification::Restricted.as_str(), "restricted");
    assert_eq!(InspectionCoverage::Full.as_str(), "full");
    assert_eq!(InspectionCoverage::Unsupported.as_str(), "unsupported");

    assert!(ContentLocation::new("$.input[0].content", 0, 1).is_ok());
    assert!(ContentLocation::new("$.input", u32::MAX as usize, u32::MAX as usize).is_ok());
    assert_eq!(
        ContentLocation::new("$.input", 10, 9),
        Err(InspectionModelError::InvalidLocation)
    );
    if usize::BITS > 32 {
        let out_of_range = u32::MAX as usize + 1;
        assert_eq!(
            ContentLocation::new("$.input", out_of_range, out_of_range),
            Err(InspectionModelError::InvalidLocation)
        );
    }

    assert_eq!(
        ContentLocation::new("$.bad value", 0, 1),
        Err(InspectionModelError::InvalidLocation)
    );
    assert_eq!(
        ContentLocation::new("", 0, 1),
        Err(InspectionModelError::InvalidLocation)
    );
    assert!(DetectorId::new("detector.v1:local/foo").is_ok());
    assert_eq!(
        DetectorId::new("detector secret"),
        Err(InspectionModelError::InvalidToken)
    );
    assert!(InspectionLimits::new(8, 256, 32, 32).is_ok());
    assert_eq!(
        InspectionLimits::new(9, 256, 32, 32),
        Err(InspectionModelError::InvalidLimits)
    );
}
