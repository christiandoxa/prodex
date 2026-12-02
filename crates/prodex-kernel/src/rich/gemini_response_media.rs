#[path = "gemini_media_projection.rs"]
mod projection;
pub(super) use projection::part_has_media_or_special_text;
pub use projection::{
    GeminiResponseMediaOperation, gemini_media_data_url_parts, gemini_response_media,
    gemini_response_media_mime_for_uri, gemini_response_media_mime_is_text,
};

#[path = "gemini_media_request.rs"]
mod request;
pub use request::{
    GEMINI_MEDIA_REQUEST_SLOTS, GeminiMediaField, GeminiMediaRequestOperation, GeminiMediaSelected,
    GeminiMediaSelectedKind, GeminiMediaUserRow, gemini_media_append_user_target,
    gemini_media_request_selection,
};

#[cfg(test)]
#[path = "gemini_media_data_url_tests.rs"]
mod data_url_tests;

#[cfg(test)]
mod media_classification_tests {
    use super::*;

    #[test]
    fn required_kernel_mime_classification_preserves_uri_and_content_boundaries() {
        for (uri, expected) in [
            ("https://example.com/picture.PNG?x=.jpg", "image/png"),
            (
                "https://example.com/path/video.MOV#fragment.mpeg",
                "video/quicktime",
            ),
            ("https://example.com/picture.JpEg", "image/jpeg"),
            ("https://example.com/file.MPEG", "audio/mpeg"),
            (
                "https://example.com/file.unknown",
                "application/octet-stream",
            ),
            (
                "https://example.com/path?asset=photo.png",
                "application/octet-stream",
            ),
            ("https://example.com/.png", "image/png"),
            ("", "application/octet-stream"),
        ] {
            assert_eq!(
                gemini_response_media_mime_for_uri(uri),
                Ok(expected),
                "{uri:?}"
            );
        }
        for (mime, expected) in [
            ("text/plain", true),
            ("text/", true),
            ("application/json", true),
            ("application/xml", true),
            ("application/javascript", true),
            ("application/typescript", true),
            ("application/x-sh", true),
            ("application/octet-stream", true),
            ("application/JSON", false),
            ("image/png", false),
            ("text", false),
            ("", false),
        ] {
            assert_eq!(
                gemini_response_media_mime_is_text(mime),
                Ok(expected),
                "{mime:?}"
            );
        }
    }
}
