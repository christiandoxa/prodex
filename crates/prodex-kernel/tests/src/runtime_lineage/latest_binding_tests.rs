use super::*;

fn fact<'a>(
    response: Option<&'a str>,
    profile: &'a str,
    timestamp: i64,
) -> RuntimeLineageLatestBindingFact<'a> {
    RuntimeLineageLatestBindingFact {
        response_id: response,
        profile_name: profile,
        bound_at: timestamp,
    }
}

#[test]
fn latest_binding_selects_last_newest_matching_identity_and_profile() {
    let candidates = [
        fact(Some("resp:雪"), "雪", i64::MIN),
        fact(Some("resp:雪"), "other", i64::MAX),
        fact(None, "雪", i64::MAX),
        fact(Some("resp"), "雪", i64::MAX),
        fact(Some("resp:雪"), "雪", -1),
        fact(Some("resp:雪"), "雪", 8),
        fact(Some("resp:雪"), "雪", 8),
        fact(Some("resp:雪"), "other", i64::MIN),
    ];
    assert_eq!(
        runtime_lineage_latest_binding_index(&candidates, "resp:雪", Some("雪")),
        Ok(Some(6)),
    );
    assert_eq!(
        runtime_lineage_latest_binding_index(&candidates, "resp:雪", None),
        Ok(Some(1)),
    );
    assert_eq!(
        runtime_lineage_latest_binding_index(&candidates, "resp:雪", Some("missing")),
        Ok(None),
    );
    assert_eq!(
        runtime_lineage_latest_binding_index(&candidates, "resp", Some("雪")),
        Ok(Some(3)),
    );
    assert_eq!(
        runtime_lineage_latest_binding_index(&[], "resp", None),
        Ok(None)
    );
    let empty = [fact(Some(""), "", -1), fact(None, "", i64::MAX)];
    assert_eq!(
        runtime_lineage_latest_binding_index(&empty, "", Some("")),
        Ok(Some(0)),
    );
}

#[test]
fn latest_binding_preserves_batch_limit_and_last_row_ties() {
    let candidate = fact(Some("resp"), "main", 1);
    let mut candidates = vec![candidate; 65_536];
    assert_eq!(
        runtime_lineage_latest_binding_index(&candidates, "resp", Some("main")),
        Ok(Some(65_535)),
    );
    candidates.push(candidate);
    assert_eq!(
        runtime_lineage_latest_binding_index(&candidates, "resp", Some("main")),
        Err(KernelError::InvalidInput),
    );
}
