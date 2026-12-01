use super::*;

#[test]
fn image_tag_scan_preserves_quoted_unicode_and_malformed_tags() {
    let text = r#"before <image none> <image path="/tmp/猫.png"> <image path=\"/tmp/second.png\"> <image path=""> trailing <image path="unfinished"#;
    let rows = image_tag_path_ranges(text, ImageTagScan::WholeTags).unwrap();
    assert_eq!(
        rows.iter()
            .map(|row| &text[row.start..row.end])
            .collect::<Vec<_>>(),
        ["/tmp/猫.png", "/tmp/second.png", ""]
    );
    assert_eq!(
        image_tag_path_ranges("plain <image unfinished", ImageTagScan::WholeTags),
        Ok(vec![])
    );
    assert_eq!(
        image_tag_path_ranges("", ImageTagScan::RewritePaths),
        Ok(vec![])
    );
    let escaped_priority = r#"<image path="ignored" extra path=\"chosen\">"#;
    let rows = image_tag_path_ranges(escaped_priority, ImageTagScan::WholeTags).unwrap();
    assert_eq!(&escaped_priority[rows[0].start..rows[0].end], "chosen");
    assert_eq!(
        image_tag_path_ranges(
            r#"<image path="ignored" extra path=\"unfinished>"#,
            ImageTagScan::WholeTags
        ),
        Ok(vec![])
    );
}

#[test]
fn image_tag_scan_retains_distinct_observation_and_rewrite_cursors() {
    let nested = r#"<image path="outer" <image path="inner">>"#;
    let observe = image_tag_path_ranges(nested, ImageTagScan::WholeTags).unwrap();
    let rewrite = image_tag_path_ranges(nested, ImageTagScan::RewritePaths).unwrap();
    assert_eq!(
        observe
            .iter()
            .map(|row| &nested[row.start..row.end])
            .collect::<Vec<_>>(),
        ["outer"]
    );
    assert_eq!(
        rewrite
            .iter()
            .map(|row| &nested[row.start..row.end])
            .collect::<Vec<_>>(),
        ["outer", "inner"]
    );
    let many = "<image path=\"x\">".repeat(2_000);
    let rows = image_tag_path_ranges(&many, ImageTagScan::WholeTags).unwrap();
    assert_eq!(rows.len(), 2_000);
    assert!(rows.iter().all(|row| &many[row.start..row.end] == "x"));
}
