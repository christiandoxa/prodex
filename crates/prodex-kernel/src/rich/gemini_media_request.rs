use crate::KernelError;
use std::ops::Range;

/// Borrowed role and parts shape for the request-media append target.
#[derive(Debug, Clone, Copy)]
pub struct GeminiMediaUserRow<'a> {
    pub role: Option<&'a str>,
    pub parts_is_array: bool,
}

/// Select the latest user message only when its parts field is an array.
pub fn gemini_media_append_user_target(
    messages: &[GeminiMediaUserRow<'_>],
) -> Result<Option<usize>, KernelError> {
    if messages.len() > 1_048_576 {
        return Err(KernelError::InvalidInput);
    }
    Ok(messages
        .iter()
        .rposition(|message| message.role == Some("user"))
        .filter(|&index| messages[index].parts_is_array))
}

/// Number of borrowed request-media field slots.
pub const GEMINI_MEDIA_REQUEST_SLOTS: usize = 22;

const DIRECT: usize = 0;
const URL: usize = 1;
const IMAGE_URL: usize = 2;
const TYPE: usize = 3;
const NESTED_URL: usize = 4;
const NESTED_IMAGE_URL: usize = 5;
const MIME: Range<usize> = 6..10;
const DATA: Range<usize> = 10..14;
const FILE_URI: Range<usize> = 14..18;
const URI: usize = 18;
const PATH: Range<usize> = 19..22;

#[derive(Debug, Clone, Copy, Default)]
pub struct GeminiMediaField<'a> {
    pub present: bool,
    pub text: Option<&'a str>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum GeminiMediaRequestOperation {
    ImageUrl = 0,
    ContentObject = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GeminiMediaSelectedKind {
    Data,
    Uri,
    Path,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GeminiMediaSelected<'a> {
    pub kind: GeminiMediaSelectedKind,
    pub source: &'a str,
    pub mime: Option<&'a str>,
}

/// Select borrowed request-media fields in provider precedence order.
pub fn gemini_media_request_selection<'a>(
    fields: &[GeminiMediaField<'a>; GEMINI_MEDIA_REQUEST_SLOTS],
    operation: GeminiMediaRequestOperation,
) -> Result<Option<GeminiMediaSelected<'a>>, KernelError> {
    if fields
        .iter()
        .any(|field| !field.present && field.text.is_some())
    {
        return Err(KernelError::InvalidInput);
    }
    let to_uri = |source| GeminiMediaSelected {
        kind: GeminiMediaSelectedKind::Uri,
        source,
        mime: None,
    };
    let selected = match operation {
        GeminiMediaRequestOperation::ImageUrl => {
            let object_url = if fields[URL].present {
                fields[URL].text
            } else {
                fields[IMAGE_URL].text
            };
            fields[DIRECT].text.or(object_url).map(to_uri)
        }
        GeminiMediaRequestOperation::ContentObject => match fields[TYPE].text {
            Some("input_image" | "image_url") => {
                let nested = if fields[NESTED_URL].present {
                    fields[NESTED_URL].text
                } else {
                    fields[NESTED_IMAGE_URL].text
                };
                fields[IMAGE_URL]
                    .text
                    .or(nested)
                    .or(fields[URL].text)
                    .map(to_uri)
            }
            Some("input_file" | "file" | "media" | "input_audio" | "input_video") => {
                select_file(fields)
            }
            _ => None,
        },
    };
    Ok(selected)
}

fn first_present<'a>(fields: &[GeminiMediaField<'a>]) -> Option<GeminiMediaField<'a>> {
    fields.iter().find(|field| field.present).copied()
}

fn select_file<'a>(
    fields: &[GeminiMediaField<'a>; GEMINI_MEDIA_REQUEST_SLOTS],
) -> Option<GeminiMediaSelected<'a>> {
    let mime = first_present(&fields[MIME]).and_then(|field| field.text);
    let data = first_present(&fields[DATA])
        .and_then(|field| field.text)
        .filter(|data| !data.trim().is_empty());
    if let Some(source) = data {
        return Some(GeminiMediaSelected {
            kind: GeminiMediaSelectedKind::Data,
            source,
            mime,
        });
    }
    let uri = first_present(&fields[FILE_URI])
        .or_else(|| fields[URL].present.then_some(fields[URL]))
        .or_else(|| fields[URI].present.then_some(fields[URI]))
        .and_then(|field| field.text);
    if let Some(source) = uri {
        return Some(GeminiMediaSelected {
            kind: GeminiMediaSelectedKind::Uri,
            source,
            mime,
        });
    }
    let source = first_present(&fields[PATH])?.text?;
    Some(GeminiMediaSelected {
        kind: GeminiMediaSelectedKind::Path,
        source,
        mime,
    })
}

#[cfg(test)]
mod media_append_user_tests {
    use super::*;

    #[test]
    fn compiled_gemini_media_append_targets_only_the_latest_user() {
        let rows = [
            GeminiMediaUserRow {
                role: Some("user"),
                parts_is_array: true,
            },
            GeminiMediaUserRow {
                role: Some("assistant"),
                parts_is_array: true,
            },
            GeminiMediaUserRow {
                role: Some("user"),
                parts_is_array: true,
            },
        ];
        assert_eq!(gemini_media_append_user_target(&rows), Ok(Some(2)));
        let mut rows = rows;
        rows[2].parts_is_array = false;
        assert_eq!(gemini_media_append_user_target(&rows), Ok(None));
        rows[2].role = Some("User");
        assert_eq!(gemini_media_append_user_target(&rows), Ok(Some(0)));
        rows[0].role = None;
        assert_eq!(gemini_media_append_user_target(&rows), Ok(None));
        assert_eq!(gemini_media_append_user_target(&[]), Ok(None));
        assert_eq!(
            gemini_media_append_user_target(&[GeminiMediaUserRow {
                role: Some("user"),
                parts_is_array: true,
            }]),
            Ok(Some(0))
        );
    }
}

#[cfg(test)]
mod media_request_selection_tests {
    use super::*;

    fn slots<'a>() -> [GeminiMediaField<'a>; GEMINI_MEDIA_REQUEST_SLOTS] {
        [GeminiMediaField::default(); GEMINI_MEDIA_REQUEST_SLOTS]
    }

    #[test]
    fn request_media_rejects_text_in_an_absent_slot_before_selection() {
        let mut fields = slots();
        fields[DIRECT] = GeminiMediaField {
            present: true,
            text: Some("selected"),
        };
        fields[GEMINI_MEDIA_REQUEST_SLOTS - 1].text = Some("missing presence");
        assert_eq!(
            gemini_media_request_selection(&fields, GeminiMediaRequestOperation::ImageUrl),
            Err(KernelError::InvalidInput)
        );
    }

    #[test]
    fn compiled_gemini_request_media_image_selection_keeps_presence_barriers() {
        let mut fields = slots();
        fields[0] = GeminiMediaField {
            present: true,
            text: Some("direct"),
        };
        fields[1] = GeminiMediaField {
            present: true,
            text: Some("outer"),
        };
        fields[2] = GeminiMediaField {
            present: true,
            text: Some("image"),
        };
        assert_eq!(
            gemini_media_request_selection(&fields, GeminiMediaRequestOperation::ImageUrl),
            Ok(Some(GeminiMediaSelected {
                kind: GeminiMediaSelectedKind::Uri,
                source: "direct",
                mime: None,
            })),
        );
        fields[0] = GeminiMediaField::default();
        assert_eq!(
            gemini_media_request_selection(&fields, GeminiMediaRequestOperation::ImageUrl)
                .unwrap()
                .unwrap()
                .source,
            "outer",
        );
        fields[1] = GeminiMediaField {
            present: true,
            text: None,
        };
        assert_eq!(
            gemini_media_request_selection(&fields, GeminiMediaRequestOperation::ImageUrl),
            Ok(None),
        );
        fields[1] = GeminiMediaField::default();
        assert_eq!(
            gemini_media_request_selection(&fields, GeminiMediaRequestOperation::ImageUrl)
                .unwrap()
                .unwrap()
                .source,
            "image",
        );
    }

    #[test]
    fn compiled_gemini_request_media_selects_nonblank_data_then_uri_then_path() {
        let mut fields = slots();
        fields[3] = GeminiMediaField {
            present: true,
            text: Some("input_file"),
        };
        fields[6] = GeminiMediaField {
            present: true,
            text: None,
        };
        fields[7] = GeminiMediaField {
            present: true,
            text: Some("application/json"),
        };
        fields[10] = GeminiMediaField {
            present: true,
            text: Some(" \u{2003} "),
        };
        fields[11] = GeminiMediaField {
            present: true,
            text: Some("masked data"),
        };
        fields[14] = GeminiMediaField {
            present: true,
            text: Some(""),
        };
        fields[19] = GeminiMediaField {
            present: true,
            text: Some("local"),
        };
        assert_eq!(
            gemini_media_request_selection(&fields, GeminiMediaRequestOperation::ContentObject),
            Ok(Some(GeminiMediaSelected {
                kind: GeminiMediaSelectedKind::Uri,
                source: "",
                mime: None,
            })),
        );
        fields[14] = GeminiMediaField {
            present: true,
            text: None,
        };
        fields[15] = GeminiMediaField {
            present: true,
            text: Some("second URI"),
        };
        assert_eq!(
            gemini_media_request_selection(&fields, GeminiMediaRequestOperation::ContentObject),
            Ok(Some(GeminiMediaSelected {
                kind: GeminiMediaSelectedKind::Path,
                source: "local",
                mime: None,
            })),
        );
        fields[10] = GeminiMediaField {
            present: true,
            text: Some("nonblank 雪"),
        };
        fields[6] = GeminiMediaField {
            present: true,
            text: Some("image/png"),
        };
        assert_eq!(
            gemini_media_request_selection(&fields, GeminiMediaRequestOperation::ContentObject),
            Ok(Some(GeminiMediaSelected {
                kind: GeminiMediaSelectedKind::Data,
                source: "nonblank 雪",
                mime: Some("image/png"),
            })),
        );
    }
}
