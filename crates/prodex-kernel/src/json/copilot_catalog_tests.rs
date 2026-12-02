use super::*;

fn input() -> [JsonNode<'static>; 4] {
    let root = JsonNode {
        kind: JsonKind::Object,
        parent: None,
        first_child: Some(1),
        next_sibling: None,
        key: "",
        text: "",
        raw_start: 0,
        raw_length: 0,
    };
    [
        root,
        JsonNode {
            kind: JsonKind::Array,
            parent: Some(0),
            first_child: Some(2),
            key: "models",
            ..root
        },
        JsonNode {
            parent: Some(1),
            first_child: Some(3),
            ..root
        },
        JsonNode {
            kind: JsonKind::String,
            parent: Some(2),
            first_child: None,
            key: "id",
            text: " x ",
            ..root
        },
    ]
}

#[test]
fn copilot_catalog_projects_models_and_reports_raw_limit_rejection() {
    let raw = r#"{"models":[{"id":" x "}]}"#;
    assert_eq!(
        copilot_model_catalog_json(&input(), raw, 1024).unwrap(),
        br#"{"Ok":[{"id":"x","object":"model","owned_by":"github-copilot","display_name":"x","description":"GitHub Copilot model available for this account: x.","context_window":200000,"input_cost_per_million_microusd":0,"output_cost_per_million_microusd":0}]}"#
    );
    assert_eq!(
        copilot_model_catalog_json(&input(), raw, 0).unwrap(),
        br#"{"Err":"Copilot model catalog exceeds the hard limit of 0 entries"}"#
    );
    let mut invalid_id = input();
    invalid_id[3].kind = JsonKind::Null;
    assert_eq!(
        copilot_model_catalog_json(&invalid_id, raw, 1024).unwrap(),
        br#"{"Ok":[]}"#
    );
}

#[test]
fn copilot_catalog_rejects_invalid_links_and_non_utf8_spans() {
    let raw = r#"{"models":[{"id":"é"}]}"#;
    let mut nodes = input();
    nodes[3].parent = Some(3);
    assert_eq!(
        copilot_model_catalog_json(&nodes, raw, 1024),
        Err(KernelError::InvalidInput)
    );

    nodes = input();
    nodes[3].raw_start = raw.find('é').unwrap() + 1;
    assert_eq!(
        copilot_model_catalog_json(&nodes, raw, 1024),
        Err(KernelError::InvalidInput)
    );
    assert_eq!(
        copilot_model_catalog_json(&input(), "", 1024),
        Err(KernelError::InvalidInput)
    );
}
