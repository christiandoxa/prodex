use super::*;

#[test]
fn compiled_gemini_data_url_preserves_raw_prefix_segments_and_borrowed_spans() {
    for (input, expected) in [
        ("", None),
        ("data:", None),
        ("DATA:image/png;base64,X", None),
        (" data:image/png;base64,X", None),
        ("data:image/png; base64,X", None),
        ("data:image/png,X", None),
        ("data:image/png;base64", None),
        ("data:base64,X", Some(("base64", "X"))),
        ("data:;BASE64,", Some(("application/octet-stream", ""))),
        (
            "data: \u{2003};BaSe64,X ",
            Some(("application/octet-stream", "X ")),
        ),
        ("data: image/png ;base64,X", Some((" image/png ", "X"))),
        (
            "data:画像/png;charset=utf-8;base64;ignored,a,b\0🧭",
            Some(("画像/png", "a,b\0🧭")),
        ),
    ] {
        assert_eq!(
            gemini_media_data_url_parts(input),
            Ok(expected),
            "{input:?}"
        );
        if let Some((_, data)) = expected {
            let actual = gemini_media_data_url_parts(input).unwrap().unwrap();
            assert_eq!(
                actual.1.as_ptr(),
                input[input.len() - data.len()..].as_ptr()
            );
        }
    }
}

#[test]
fn compiled_gemini_data_url_keeps_large_payload_and_segment_counts_unbounded() {
    let payload = "🧭".repeat(1_048_577);
    let input = format!("data:image/png;base64,{payload}");
    assert_eq!(
        gemini_media_data_url_parts(&input),
        Ok(Some(("image/png", payload.as_str())))
    );
    let input = "data:".to_string() + &";".repeat(65_537) + "base64,AA==";
    assert_eq!(
        gemini_media_data_url_parts(&input),
        Ok(Some(("application/octet-stream", "AA==")))
    );
}
