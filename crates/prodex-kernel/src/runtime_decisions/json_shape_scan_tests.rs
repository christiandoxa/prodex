use super::*;

#[test]
fn json_document_shape_scan_owns_depth_first_and_node_limits() {
    use SmartContextJsonShapeViolation::{DepthLimit, NodeLimit};
    assert_eq!(smart_context_json_shape_scan(&[1, 64, 1], 0), Ok(None));
    assert_eq!(
        smart_context_json_shape_scan(&[65], 0),
        Ok(Some(DepthLimit))
    );
    assert_eq!(
        smart_context_json_shape_scan(&[64], 50_000),
        Ok(Some(NodeLimit))
    );
    assert_eq!(
        smart_context_json_shape_scan(&[65], 50_000),
        Ok(Some(DepthLimit))
    );
    assert_eq!(
        smart_context_json_shape_scan(&[64, 65], 49_999),
        Ok(Some(DepthLimit))
    );
    assert_eq!(
        smart_context_json_shape_scan(&[64, 64], 49_999),
        Ok(Some(NodeLimit))
    );
    assert_eq!(
        smart_context_json_shape_scan(&[1_024; 1], 0),
        Ok(Some(DepthLimit))
    );
    assert_eq!(
        smart_context_json_shape_scan(&[1; 1_024], 48_977),
        Ok(Some(NodeLimit))
    );
    assert_eq!(smart_context_json_shape_scan(&[1; 1_024], 48_976), Ok(None));
}

#[test]
fn json_shape_scan_rejects_invalid_depths_and_batch_limits() {
    for (depths, previous_nodes) in [
        (&[64, 0][..], 0),
        (&[64][..], 50_001),
        (&[][..], 0),
        (&[1; 1_025][..], 0),
    ] {
        assert_eq!(
            smart_context_json_shape_scan(depths, previous_nodes),
            Err(crate::KernelError::InvalidInput)
        );
    }
}
