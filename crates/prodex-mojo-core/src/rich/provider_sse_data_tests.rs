use super::*;

#[test]
fn buffered_provider_sse_preserves_unicode_whitespace_empty_payloads_and_wire_boundaries() {
    let input = "event: error\r\n\u{2003}data:\u{3000}{\"code\":1} \r\n data: [DONE]\ndata:\nDATA: ignored\ndata\ndata: a\0東京\ndata: x\rdata:y\ndata: \u{200b}\n";
    assert_eq!(
        provider_sse_data_lines(input),
        Ok(vec![
            "{\"code\":1}",
            "[DONE]",
            "",
            "a\0東京",
            "x\rdata:y",
            "\u{200b}"
        ])
    );
    for input in [
        "",
        "\r\n\n",
        ":comment\nevent: ping",
        "\u{feff}data: ignored",
    ] {
        assert_eq!(provider_sse_data_lines(input), Ok(vec![]));
    }
    let long = format!("data: {}", "x".repeat(65_537));
    assert_eq!(provider_sse_data_lines(&long), Ok(vec![&long[6..]]));
}
