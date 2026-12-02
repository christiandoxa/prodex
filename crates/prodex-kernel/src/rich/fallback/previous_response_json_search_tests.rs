use super::*;
use crate::json::{JsonKind, JsonNode};

fn node<'a>(
    kind: JsonKind,
    key: &'a str,
    parent: Option<usize>,
    first_child: Option<usize>,
    next_sibling: Option<usize>,
) -> JsonNode<'a> {
    JsonNode {
        kind,
        key,
        text: "",
        parent,
        first_child,
        next_sibling,
        raw_start: 0,
        raw_length: 0,
    }
}

#[test]
fn compiled_previous_response_json_selects_first_matching_object_and_alias() {
    let nodes = [
        node(JsonKind::Array, "", None, Some(1), None),
        node(JsonKind::Object, "", Some(0), None, Some(2)),
        node(JsonKind::Object, "", Some(0), None, None),
    ];
    let rows = [
        PreviousResponseJsonObjectFields::default(),
        PreviousResponseJsonObjectFields {
            code: Some("previous_response_not_found"),
            detail: Some("selected-雪"),
            ..Default::default()
        },
        PreviousResponseJsonObjectFields {
            code: Some("previous_response_not_found"),
            message: Some("later"),
            ..Default::default()
        },
    ];
    assert_eq!(
        previous_response_json_search(&nodes, &rows, PreviousResponseJsonOperation::Message),
        Ok(PreviousResponseJsonSelection::Message {
            object_index: 1,
            field: PreviousResponseJsonTextField::Detail,
        }),
    );
    let mut rows = rows;
    rows[1].detail = None;
    assert_eq!(
        previous_response_json_search(&nodes, &rows, PreviousResponseJsonOperation::Message),
        Ok(PreviousResponseJsonSelection::DefaultNotFound),
    );
    rows[1].code = None;
    assert_eq!(
        previous_response_json_search(&nodes, &rows, PreviousResponseJsonOperation::Message),
        Ok(PreviousResponseJsonSelection::Message {
            object_index: 2,
            field: PreviousResponseJsonTextField::Message,
        }),
    );
}

#[test]
fn compiled_previous_response_json_preserves_invalid_id_and_no_match() {
    let nodes = [node(JsonKind::Object, "", None, None, None)];
    let invalid = format!(
        "invalid {}previous_response_id{}.",
        char::from(96),
        char::from(96)
    );
    let rows = [PreviousResponseJsonObjectFields {
        error_type: Some("invalid_request_error"),
        message: Some(&invalid),
        ..Default::default()
    }];
    assert_eq!(
        previous_response_json_search(&nodes, &rows, PreviousResponseJsonOperation::InvalidId),
        Ok(PreviousResponseJsonSelection::InvalidId(0)),
    );
    assert_eq!(
        previous_response_json_search(&nodes, &rows, PreviousResponseJsonOperation::Message),
        Ok(PreviousResponseJsonSelection::Message {
            object_index: 0,
            field: PreviousResponseJsonTextField::Message,
        }),
    );
    let rows = [PreviousResponseJsonObjectFields::default()];
    assert_eq!(
        previous_response_json_search(&nodes, &rows, PreviousResponseJsonOperation::InvalidId),
        Ok(PreviousResponseJsonSelection::None),
    );
    assert_eq!(
        previous_response_json_search(&nodes, &[], PreviousResponseJsonOperation::Message),
        Err(KernelError::InvalidInput),
    );
}

#[test]
fn previous_response_search_rejects_invalid_tree() {
    let nodes = [node(JsonKind::Object, "", Some(0), None, None)];
    assert_eq!(
        previous_response_json_search(
            &nodes,
            &[Default::default()],
            PreviousResponseJsonOperation::Message
        ),
        Err(KernelError::InvalidInput),
    );
}
