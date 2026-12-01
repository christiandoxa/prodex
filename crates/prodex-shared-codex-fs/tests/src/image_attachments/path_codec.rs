use super::*;

#[test]
#[cfg(windows)]
fn windows_attachment_paths_preserve_session_escaping() {
    let plain = r"C:\test-user\image_attachments\clipboard.png";
    let escaped = r"C:\\test-user\\image_attachments\\clipboard.png";
    assert_eq!(decode_codex_session_path(escaped).as_ref(), plain);
    assert_eq!(
        render_codex_session_path(Path::new(plain), escaped),
        escaped
    );
}

#[test]
#[cfg(not(windows))]
fn unix_attachment_paths_keep_literal_backslashes() {
    let raw = r"/tmp/test-user/literal\\image.png";
    assert_eq!(decode_codex_session_path(raw).as_ref(), raw);
    assert_eq!(render_codex_session_path(Path::new(raw), r"\\"), raw);
}

#[test]
fn session_path_codec_uses_the_shortest_backslash_run() {
    let rendered = r"X:\账户\fixture.png";
    for (raw, decoded, expected) in [
        ("", "", rendered),
        (
            "plain/账户\0/fixture.png",
            "plain/账户\0/fixture.png",
            rendered,
        ),
        (
            r"C:\\test-user\fixture.png",
            r"C:\\test-user\fixture.png",
            rendered,
        ),
        (
            r"C:\\test-user\\\fixture.png",
            r"C:\test-user\\fixture.png",
            r"X:\\账户\\fixture.png",
        ),
        (
            r"\\server\\share\\\\fixture.png",
            r"\server\share\\fixture.png",
            r"X:\\账户\\fixture.png",
        ),
    ] {
        assert_eq!(path_codec::decode_session_path(raw).unwrap(), decoded);
        assert_eq!(
            path_codec::render_session_path(rendered, raw).unwrap(),
            expected
        );
    }
}

#[test]
fn session_path_codec_preserves_encoded_lengths_beyond_the_input_limit() {
    let run = "\\".repeat(8_193);
    let encoded = path_codec::render_session_path(&run, &run).unwrap();
    assert_eq!(encoded.len(), 67_125_249);
}
