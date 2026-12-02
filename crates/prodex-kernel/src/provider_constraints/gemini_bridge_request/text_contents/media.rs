use super::{JsonOutput, MAX_DEPTH, Result, array_spans, member, string_body};
use crate::KernelError::InvalidInput;
use crate::json_scan::{consume_legacy_codepoint, trim_legacy_whitespace};

const DEFAULT_MIME: &[u8] = b"application/octet-stream";

pub(super) fn collect(
    output: &mut JsonOutput,
    parts: usize,
    value: &[u8],
    depth: usize,
) -> Result<()> {
    if depth > MAX_DEPTH {
        return Err(InvalidInput);
    }
    match value.first() {
        Some(b'[') => {
            for item in array_spans(value, depth + 1)? {
                collect(output, parts, &value[item?], depth + 1)?;
            }
        }
        Some(b'{') => {
            write_object(output, parts, value)?;
            if let Some(content) = member(value, b"content") {
                collect(output, parts, content, depth + 1)?;
            }
        }
        _ => {}
    }
    Ok(())
}

enum MediaSource {
    Uri,
    Inline,
}

fn first_member<'a>(object: &'a [u8], keys: &[&[u8]]) -> Option<&'a [u8]> {
    keys.iter().find_map(|key| member(object, key))
}

fn image_uri(object: &[u8]) -> Option<&[u8]> {
    member(object, b"image_url")
        .and_then(|image| {
            string_body(image).or_else(|| {
                member(image, b"url")
                    .or_else(|| member(image, b"image_url"))
                    .and_then(string_body)
            })
        })
        .or_else(|| member(object, b"url").and_then(string_body))
}

fn write_object(output: &mut JsonOutput, parts: usize, object: &[u8]) -> Result<()> {
    match member(object, b"type") {
        Some(b"\"input_image\"" | b"\"image_url\"") => {
            if let Some(uri) = image_uri(object) {
                write_source(output, parts, uri, None, MediaSource::Uri)?;
            }
        }
        Some(
            b"\"input_file\"" | b"\"file\"" | b"\"media\"" | b"\"input_audio\""
            | b"\"input_video\"",
        ) => {
            let mime = first_member(
                object,
                &[b"mime_type", b"mimeType", b"media_type", b"mediaType"],
            )
            .and_then(string_body);
            let data = first_member(object, &[b"data", b"base64", b"file_data", b"fileData"])
                .and_then(string_body);
            if let Some(data) = data
                && write_source(output, parts, data, mime, MediaSource::Inline)?
            {
                return Ok(());
            }
            let uri = first_member(
                object,
                &[
                    b"file_url",
                    b"fileUrl",
                    b"file_uri",
                    b"fileUri",
                    b"url",
                    b"uri",
                ],
            )
            .and_then(string_body);
            if let Some(uri) = uri {
                write_source(output, parts, uri, mime, MediaSource::Uri)?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn write_source(
    output: &mut JsonOutput,
    parts: usize,
    raw: &[u8],
    mime: Option<&[u8]>,
    source: MediaSource,
) -> Result<bool> {
    let Some(raw) = trim_legacy_whitespace(raw) else {
        return Ok(false);
    };
    if let Some((mime, data)) = data_url(raw) {
        let mime = if trim_legacy_whitespace(mime).is_some() {
            mime
        } else {
            DEFAULT_MIME
        };
        write_inline(output, parts, mime, data)?;
    } else {
        match source {
            MediaSource::Inline => write_inline(output, parts, mime.unwrap_or(DEFAULT_MIME), raw)?,
            MediaSource::Uri => {
                output.field(parts, b"{\"fileData\":{\"fileUri\":")?;
                write_quoted(output, raw)?;
                output.append(b",\"mimeType\":")?;
                write_quoted(output, mime.unwrap_or_else(|| uri_mime(raw)))?;
                output.append(b"}}")?;
            }
        }
    }
    Ok(true)
}

fn write_inline(output: &mut JsonOutput, parts: usize, mime: &[u8], data: &[u8]) -> Result<()> {
    output.field(parts, b"{\"inlineData\":{\"mimeType\":")?;
    write_quoted(output, mime)?;
    output.append(b",\"data\":")?;
    write_quoted(output, data)?;
    output.append(b"}}")
}

fn write_quoted(output: &mut JsonOutput, bytes: &[u8]) -> Result<()> {
    output.append(b"\"")?;
    output.append(bytes)?;
    output.append(b"\"")
}

fn split_decoded_once(input: &[u8], delimiter: u8) -> Option<(&[u8], &[u8])> {
    let mut rest = input;
    while let Some((codepoint, tail)) = consume_legacy_codepoint(rest) {
        if codepoint == u32::from(delimiter) {
            return Some((&input[..input.len() - rest.len()], tail));
        }
        rest = tail;
    }
    None
}

fn equals_ascii_folded(mut input: &[u8], word: &[u8]) -> bool {
    for &byte in word {
        let Some((codepoint, tail)) = consume_legacy_codepoint(input) else {
            return false;
        };
        if codepoint > 127 || !(codepoint as u8).eq_ignore_ascii_case(&byte) {
            return false;
        }
        input = tail;
    }
    input.is_empty()
}

fn data_url(mut raw: &[u8]) -> Option<(&[u8], &[u8])> {
    for &byte in b"data:" {
        let (codepoint, tail) = consume_legacy_codepoint(raw)?;
        if codepoint != u32::from(byte) {
            return None;
        }
        raw = tail;
    }
    let (metadata, data) = split_decoded_once(raw, b',')?;
    let mut tail = metadata;
    let mut mime = None;
    let mut base64 = false;
    loop {
        let (segment, rest) = split_decoded_once(tail, b';')
            .map_or((tail, None), |(segment, rest)| (segment, Some(rest)));
        mime.get_or_insert(segment);
        base64 |= equals_ascii_folded(segment, b"base64");
        let Some(rest) = rest else {
            break;
        };
        tail = rest;
    }
    base64.then_some((mime.unwrap_or_default(), data))
}

fn uri_mime(raw: &[u8]) -> &'static [u8] {
    let mut remaining = raw;
    let mut extension_start = None;
    while !remaining.is_empty() {
        let Some((codepoint, tail)) = consume_legacy_codepoint(remaining) else {
            return DEFAULT_MIME;
        };
        match codepoint {
            35 | 63 => break, // Fragment or query delimiter.
            46 => extension_start = Some(raw.len() - tail.len()),
            _ => {}
        }
        remaining = tail;
    }
    let Some(extension_start) = extension_start else {
        return DEFAULT_MIME;
    };
    let extension = &raw[extension_start..raw.len() - remaining.len()];
    const TYPES: &[(&[u8], &[u8])] = &[
        (b"png", b"image/png"),
        (b"jpg", b"image/jpeg"),
        (b"jpeg", b"image/jpeg"),
        (b"webp", b"image/webp"),
        (b"gif", b"image/gif"),
        (b"pdf", b"application/pdf"),
        (b"mp3", b"audio/mpeg"),
        (b"mpeg", b"audio/mpeg"),
        (b"wav", b"audio/wav"),
        (b"mp4", b"video/mp4"),
        (b"mov", b"video/quicktime"),
    ];
    TYPES
        .iter()
        .find_map(|&(suffix, mime)| equals_ascii_folded(extension, suffix).then_some(mime))
        .unwrap_or(DEFAULT_MIME)
}
