use std::fmt::{self, Write};

use crate::KernelError;
use crate::json::tree::{JsonOutput, JsonTree};
use crate::json::{JsonKind, JsonNode};

const MAX_INPUT_BYTES: usize = 64 * 1024 * 1024;
const DEFAULT_MIME: &str = "application/octet-stream";

/// Deterministic Gemini response-part projections.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub enum GeminiResponseMediaOperation {
    Content = 0,
    SpecialText = 1,
    ImageGeneration = 2,
}

/// Apply one bounded Gemini response-part projection.
pub fn gemini_response_media(
    nodes: &[JsonNode<'_>],
    raw: &str,
    operation: GeminiResponseMediaOperation,
) -> Result<Option<Vec<u8>>, KernelError> {
    if raw.is_empty() || raw.len() > MAX_INPUT_BYTES || nodes.len() > MAX_INPUT_BYTES {
        return Err(KernelError::InvalidInput);
    }
    let tree = JsonTree::new(nodes, raw)?;
    let part = tree
        .field(0, &["part"])
        .filter(|&index| matches!(tree.nodes[index].kind, JsonKind::Object))
        .ok_or(KernelError::InvalidInput)?;
    let mut output = JsonOutput::default();
    let written = match operation {
        GeminiResponseMediaOperation::Content => {
            let Some(media) = Content::read(&tree, part) else {
                return Ok(None);
            };
            media.write(&mut output)
        }
        GeminiResponseMediaOperation::SpecialText => {
            let Some(text) = SpecialText::read(&tree, part) else {
                return Ok(None);
            };
            text.write(&mut output)
        }
        GeminiResponseMediaOperation::ImageGeneration => {
            let response_id =
                field_text(&tree, 0, &["response_id"]).ok_or(KernelError::InvalidInput)?;
            let index = field_text(&tree, 0, &["index"]).ok_or(KernelError::InvalidInput)?;
            let index = if index.is_empty() {
                0
            } else {
                if !index.bytes().all(|byte| byte.is_ascii_digit()) {
                    return Err(KernelError::InvalidInput);
                }
                index
                    .parse::<u64>()
                    .map_err(|_| KernelError::InvalidInput)?
            };
            let Some((_, data)) = tree
                .field(part, &["inlineData", "inline_data"])
                .and_then(|inline| inline_fields(&tree, inline))
                .filter(|(mime, _)| mime.is_some_and(|mime| mime.starts_with("image/")))
            else {
                return Ok(None);
            };
            write_image_generation(&mut output, response_id, index, data)
        }
    };
    written.map_err(|_| KernelError::Capacity)?;
    Ok(Some(output.into_bytes()))
}

pub(crate) fn part_has_media_or_special_text(tree: &JsonTree<'_>, part: usize) -> bool {
    Content::read(tree, part).is_some() || SpecialText::read(tree, part).is_some()
}

fn field_text<'a>(tree: &JsonTree<'a>, parent: usize, keys: &[&str]) -> Option<&'a str> {
    let node = &tree.nodes[tree.field(parent, keys)?];
    matches!(node.kind, JsonKind::String).then_some(node.text)
}

fn inline_fields<'a>(tree: &JsonTree<'a>, inline: usize) -> Option<(Option<&'a str>, &'a str)> {
    let mime = field_text(tree, inline, &["mimeType", "mime_type"]);
    let data = field_text(tree, inline, &["data"])?;
    Some((mime, data))
}

enum Content<'a> {
    Inline { mime: &'a str, data: &'a str },
    File { mime: &'a str, uri: &'a str },
}

impl<'a> Content<'a> {
    fn read(tree: &JsonTree<'a>, part: usize) -> Option<Self> {
        if let Some(inline) = tree.field(part, &["inlineData", "inline_data"]) {
            let (mime, data) = inline_fields(tree, inline)?;
            return Some(Self::Inline {
                mime: mime.unwrap_or(DEFAULT_MIME),
                data,
            });
        }
        if let Some(file) = tree.field(part, &["fileData", "file_data"]) {
            let uri = field_text(tree, file, &["fileUri", "file_uri"])?;
            let mime = field_text(tree, file, &["mimeType", "mime_type"])
                .unwrap_or_else(|| mime_for_uri(uri));
            return Some(Self::File { mime, uri });
        }
        let text = field_text(tree, part, &["text"])?;
        let (header, data) = split_data_url(text)?;
        let mime = header.strip_suffix(";base64")?;
        Some(Self::Inline { mime, data })
    }

    fn write(self, sink: &mut JsonOutput) -> fmt::Result {
        match self {
            Self::Inline { mime, data } if mime.starts_with("image/") => {
                sink.write_str(r#"{"type":"input_image","image_url":"data:"#)?;
                sink.escaped(mime)?;
                sink.write_str(";base64,")?;
                sink.escaped(data)?;
                sink.write_str(r#""}"#)
            }
            Self::Inline { mime, data } => {
                sink.write_str(r#"{"type":"output_text","text":"Gemini returned inline "#)?;
                sink.escaped(mime)?;
                write!(sink, " media ({} base64 characters).\"}}", data.len())
            }
            Self::File { mime, uri } if mime.starts_with("image/") => {
                sink.write_str(r#"{"type":"input_image","image_url":"#)?;
                sink.quoted(uri)?;
                sink.write_char('}')
            }
            Self::File { mime, uri } => {
                sink.write_str(r#"{"type":"output_text","text":"Gemini returned "#)?;
                sink.escaped(mime)?;
                sink.write_str(" media: ")?;
                sink.escaped(uri)?;
                sink.write_str(r#""}"#)
            }
        }
    }
}

enum SpecialText<'a> {
    Code { language: &'a str, code: &'a str },
    Execution { outcome: &'a str, output: &'a str },
    VideoMetadata(&'a str),
}

impl<'a> SpecialText<'a> {
    fn read(tree: &JsonTree<'a>, part: usize) -> Option<Self> {
        if let Some(executable) = tree.field(part, &["executableCode"]) {
            let code =
                field_text(tree, executable, &["code"]).filter(|code| !code.trim().is_empty())?;
            let language = field_text(tree, executable, &["language"]).unwrap_or("text");
            return Some(Self::Code { language, code });
        }
        if let Some(execution) = tree.field(part, &["codeExecutionResult"]) {
            let outcome =
                field_text(tree, execution, &["outcome"]).unwrap_or("OUTCOME_UNSPECIFIED");
            let output = field_text(tree, execution, &["output"]).unwrap_or_default();
            return Some(Self::Execution { outcome, output });
        }
        tree.field(part, &["videoMetadata"])
            .map(|index| Self::VideoMetadata(tree.raw_value(index)))
    }

    fn write(self, output: &mut JsonOutput) -> fmt::Result {
        output.write_char('"')?;
        match self {
            Self::Code { language, code } => {
                output.write_str("Gemini executable code (")?;
                output.escaped(language)?;
                output.write_str(r"):\n```")?;
                output.escaped(language)?;
                output.write_str(r"\n")?;
                output.escaped(code)?;
                output.write_str(r"\n```")?;
            }
            Self::Execution {
                outcome,
                output: text,
            } => {
                output.write_str("Gemini code execution result (")?;
                output.escaped(outcome)?;
                output.write_str(r"):\n```text\n")?;
                output.escaped(text)?;
                output.write_str(r"\n```")?;
            }
            Self::VideoMetadata(raw) => {
                output.write_str("Gemini video metadata: ")?;
                output.escaped(raw)?;
            }
        }
        output.write_char('"')
    }
}

fn write_image_generation(
    output: &mut JsonOutput,
    response_id: &str,
    index: u64,
    data: &str,
) -> fmt::Result {
    output.write_str(r#"{"type":"image_generation_call","id":"ig_"#)?;
    output.escaped(response_id)?;
    write!(output, "_{index}\",\"status\":\"completed\",\"result\":")?;
    output.quoted(data)?;
    output.write_char('}')
}

fn split_data_url(text: &str) -> Option<(&str, &str)> {
    text.strip_prefix("data:")?.split_once(',')
}

/// Borrow original MIME/data spans from a base64 data URL.
pub fn gemini_media_data_url_parts(text: &str) -> Result<Option<(&str, &str)>, KernelError> {
    let Some((header, data)) = split_data_url(text) else {
        return Ok(None);
    };
    let mut segments = header.split(';');
    let mime = segments.next().unwrap_or_default();
    if !mime.eq_ignore_ascii_case("base64")
        && !segments.any(|segment| segment.eq_ignore_ascii_case("base64"))
    {
        return Ok(None);
    }
    Ok(Some((
        if mime.trim().is_empty() {
            DEFAULT_MIME
        } else {
            mime
        },
        data,
    )))
}

fn mime_for_uri(uri: &str) -> &'static str {
    let resource = uri.split(['?', '#']).next().unwrap_or_default();
    let ext = resource.rsplit_once('.').map_or("", |(_, ext)| ext);
    const LABELS: [(&str, &str); 11] = [
        ("png", "image/png"),
        ("jpg", "image/jpeg"),
        ("jpeg", "image/jpeg"),
        ("webp", "image/webp"),
        ("gif", "image/gif"),
        ("pdf", "application/pdf"),
        ("mp3", "audio/mpeg"),
        ("mpeg", "audio/mpeg"),
        ("wav", "audio/wav"),
        ("mp4", "video/mp4"),
        ("mov", "video/quicktime"),
    ];
    LABELS
        .into_iter()
        .find(|(suffix, _)| ext.eq_ignore_ascii_case(suffix))
        .map_or(DEFAULT_MIME, |(_, mime)| mime)
}

pub fn gemini_response_media_mime_for_uri(uri: &str) -> Result<&'static str, KernelError> {
    Ok(mime_for_uri(uri))
}

pub fn gemini_response_media_mime_is_text(mime: &str) -> Result<bool, KernelError> {
    Ok(mime.starts_with("text/")
        || matches!(
            mime,
            "application/json"
                | "application/xml"
                | "application/javascript"
                | "application/typescript"
                | "application/x-sh"
                | DEFAULT_MIME
        ))
}
