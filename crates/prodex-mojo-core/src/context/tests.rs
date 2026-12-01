use super::{
    CONTEXT_TEXT_ABI_VERSION, normalize_command_output, text_abi_layout_matches, text_abi_version,
};

#[test]
fn text_abi_preserves_utf8_and_embedded_nul_in_normalized_output() {
    assert_eq!(text_abi_version(), Ok(CONTEXT_TEXT_ABI_VERSION));
    assert!(text_abi_layout_matches());

    let input = "\x1b[31m账户🙂e\u{301}\0東京 \r\n";
    assert_eq!(
        normalize_command_output(input).unwrap(),
        "账户🙂e\u{301}\0東京\n"
    );
}
