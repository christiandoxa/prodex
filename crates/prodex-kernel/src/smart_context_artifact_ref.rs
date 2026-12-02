use crate::KernelError;

const MAX_TOKEN_BYTES: usize = 1_048_576;
const MAX_BODY_MARKER_SCAN_BYTES: usize = 4 * 1024 * 1024;
const MARKER_PUNCTUATION: [char; 17] = [
    '"', '\'', '`', ':', ';', '.', ',', '!', '?', '(', '[', '{', '<', ')', ']', '}', '>',
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ArtifactLineRange {
    pub start: usize,
    pub end: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactReferencePlan {
    pub id: String,
    pub marker_start: usize,
    pub marker_end: usize,
    pub line_ranges: Vec<ArtifactLineRange>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactAliasReferencePlan {
    pub alias_start: usize,
    pub alias_end: usize,
    pub marker_start: usize,
    pub marker_end: usize,
    pub line_ranges: Vec<ArtifactLineRange>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactAliasDeclarationPlan {
    pub alias_start: usize,
    pub alias_end: usize,
    pub id: String,
}

pub fn artifact_alias_valid(alias: &str) -> Result<bool, KernelError> {
    validate_token(alias)?;
    Ok(alias_end(alias) == Some(alias.len()))
}

pub fn artifact_id_valid(id: &str) -> Result<bool, KernelError> {
    validate_token(id)?;
    Ok(parse_id(id).is_some_and(|reference| reference.canonical && reference.end == id.len()))
}

/// Detect known Smart Context artifact markers in a bounded request body.
pub fn body_may_contain_artifact_ref(body: &[u8]) -> Result<bool, KernelError> {
    Ok(contains_artifact_marker(
        &body[..body.len().min(MAX_BODY_MARKER_SCAN_BYTES)],
    ))
}

/// Checks decoded request text for artifact references and alias markers.
pub fn text_may_contain_artifact_ref(text: &str) -> bool {
    contains_artifact_marker(text.as_bytes())
        || text.contains('@')
        || text.contains("prodex smart context artifact")
        || text.contains("prodex-sc ")
}

fn contains_artifact_marker(bytes: &[u8]) -> bool {
    bytes.split(|&byte| byte == b'p').skip(1).any(|suffix| {
        suffix.starts_with(b"sc:")
            || suffix.starts_with(b"sc2:")
            || suffix.starts_with(b"rodex-artifact:")
    })
}

pub fn parse_alias_declaration(
    token: &str,
) -> Result<Option<ArtifactAliasDeclarationPlan>, KernelError> {
    validate_token(token)?;
    let (marker_start, marker) = trim_marker(token);
    let Some((alias, reference)) = marker.split_once('=') else {
        return Ok(None);
    };
    if alias_end(alias) != Some(alias.len()) {
        return Ok(None);
    }
    let Some(reference) = parse_id(reference.trim_matches(MARKER_PUNCTUATION)) else {
        return Ok(None);
    };
    Ok(Some(ArtifactAliasDeclarationPlan {
        alias_start: marker_start,
        alias_end: marker_start + alias.len(),
        id: reference.canonical_id(),
    }))
}

pub fn parse_alias_reference(
    token: &str,
) -> Result<Option<ArtifactAliasReferencePlan>, KernelError> {
    validate_token(token)?;
    let (marker_start, marker) = trim_marker(token);
    let Some(alias_len) = alias_end(marker) else {
        return Ok(None);
    };
    Ok(Some(ArtifactAliasReferencePlan {
        alias_start: marker_start,
        alias_end: marker_start + alias_len,
        marker_start,
        marker_end: marker_start + marker.len(),
        line_ranges: parse_ranges(&marker[alias_len..]),
    }))
}

pub fn parse_reference(token: &str) -> Result<Option<ArtifactReferencePlan>, KernelError> {
    validate_token(token)?;
    let (marker_start, marker) = trim_marker(token);
    let Some(reference) = parse_id(marker) else {
        return Ok(None);
    };
    Ok(Some(ArtifactReferencePlan {
        id: reference.canonical_id(),
        marker_start,
        marker_end: marker_start + marker.len(),
        line_ranges: parse_ranges(&marker[reference.end..]),
    }))
}

fn validate_token(token: &str) -> Result<(), KernelError> {
    if token.len() > MAX_TOKEN_BYTES {
        return Err(KernelError::InvalidInput);
    }
    Ok(())
}

fn trim_marker(token: &str) -> (usize, &str) {
    let leading_trimmed = token.trim_start_matches(MARKER_PUNCTUATION);
    let marker_start = token.len() - leading_trimmed.len();
    (
        marker_start,
        leading_trimmed.trim_end_matches(MARKER_PUNCTUATION),
    )
}

fn alias_end(token: &str) -> Option<usize> {
    let digits = token
        .strip_prefix('@')?
        .bytes()
        .take_while(u8::is_ascii_digit)
        .count();
    (digits > 0).then_some(digits + 1)
}

struct ReferenceId<'a> {
    digest: &'a str,
    end: usize,
    canonical: bool,
}

impl ReferenceId<'_> {
    fn canonical_id(&self) -> String {
        let prefix = if self.digest.len() == 64 {
            "sc2:"
        } else {
            "sc:"
        };
        format!("{prefix}{}", self.digest)
    }
}

fn parse_id(token: &str) -> Option<ReferenceId<'_>> {
    let (marker, wrapped) = token
        .strip_prefix("prodex-artifact:")
        .map_or((token, false), |id| (id, true));
    let (digest, width, canonical) = if let Some(digest) = marker.strip_prefix("sc2:") {
        (digest, 64, true)
    } else if let Some(digest) = marker.strip_prefix("sc:") {
        (digest, 16, true)
    } else if wrapped {
        return None;
    } else if let Some(digest) = marker.strip_prefix("psc2:") {
        (digest, 64, false)
    } else if let Some(digest) = marker.strip_prefix("psc:sc:") {
        (digest, 16, true)
    } else {
        (marker.strip_prefix("psc:")?, 16, false)
    };
    if digest.bytes().take_while(u8::is_ascii_hexdigit).count() != width {
        return None;
    }
    let end = token.len() - digest.len() + width;
    Some(ReferenceId {
        digest: &digest[..width],
        end,
        canonical,
    })
}

fn parse_ranges(suffix: &str) -> Vec<ArtifactLineRange> {
    let Some(ranges) = suffix.strip_prefix(['#', ':', '?']) else {
        return Vec::new();
    };
    ranges
        .strip_prefix("lines=")
        .unwrap_or(ranges)
        .split(',')
        .filter_map(|range| {
            let (start, end) = range.split_once('-').unwrap_or((range, range));
            let start = parse_line_number(start)?;
            let end = parse_line_number(end)?;
            (start > 0 && end >= start).then_some(ArtifactLineRange { start, end })
        })
        .collect()
}

fn parse_line_number(text: &str) -> Option<usize> {
    let digits = text.strip_prefix(['L', 'l']).unwrap_or(text);
    if !digits.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    usize::try_from(digits.parse::<i64>().ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn artifact_reference_parses_marks_and_line_ranges() {
        assert!(artifact_alias_valid("@12").unwrap());
        assert!(!artifact_alias_valid("@12.").unwrap());
        assert!(artifact_id_valid("sc:0123456789abcdef").unwrap());
        assert!(!artifact_id_valid("psc:0123456789abcdef").unwrap());
        assert!(body_may_contain_artifact_ref(b"prefix psc:0123456789abcdef suffix").unwrap());
        assert!(!body_may_contain_artifact_ref("Unicode café".as_bytes()).unwrap());

        let short = parse_reference("psc:0123456789abcdef#L2-L4")
            .unwrap()
            .unwrap();
        assert_eq!(short.id, "sc:0123456789abcdef");
        assert_eq!(
            short.line_ranges,
            vec![ArtifactLineRange { start: 2, end: 4 }]
        );

        let long = parse_reference(
            "psc2:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef?lines=7,9-11",
        )
        .unwrap()
        .unwrap();
        assert_eq!(
            long.id,
            "sc2:0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef"
        );
        assert_eq!(long.line_ranges.len(), 2);

        let declaration = parse_alias_declaration("@3=psc:0123456789abcdef")
            .unwrap()
            .unwrap();
        assert_eq!(
            &"@3=psc:0123456789abcdef"[declaration.alias_start..declaration.alias_end],
            "@3"
        );
        let quoted_declaration = parse_alias_declaration(r#"@4="psc:0123456789abcdef""#)
            .unwrap()
            .unwrap();
        assert_eq!(quoted_declaration.id, "sc:0123456789abcdef");

        let alias = parse_alias_reference("(@3#L5-L6),").unwrap().unwrap();
        assert_eq!(&"(@3#L5-L6),"[alias.alias_start..alias.alias_end], "@3");
        assert_eq!(
            alias.line_ranges,
            vec![ArtifactLineRange { start: 5, end: 6 }]
        );
        let punctuated = parse_reference("(psc:0123456789abcdef?lines=L2,4-L6),")
            .unwrap()
            .unwrap();
        assert_eq!(punctuated.id, "sc:0123456789abcdef");
        assert_eq!(
            punctuated.line_ranges,
            vec![
                ArtifactLineRange { start: 2, end: 2 },
                ArtifactLineRange { start: 4, end: 6 },
            ]
        );
        assert_eq!(
            &"(psc:0123456789abcdef?lines=L2,4-L6),"
                [punctuated.marker_start..punctuated.marker_end],
            "psc:0123456789abcdef?lines=L2,4-L6"
        );

        assert!(parse_reference("psc:0123456789abcdeg").unwrap().is_none());
        assert!(
            parse_alias_declaration("@x=psc:0123456789abcdef")
                .unwrap()
                .is_none()
        );
    }

    #[test]
    fn artifact_reference_preserves_legacy_prefixes_and_checked_line_numbers() {
        let canonical = "sc:0123456789ABCDEF";
        assert_eq!(
            artifact_id_valid(&format!("prodex-artifact:{canonical}")),
            Ok(true)
        );
        assert_eq!(artifact_id_valid(&format!("psc:{canonical}")), Ok(true));
        let token = format!("({canonical}#lines=l2-L4,0,8-7,1-9223372036854775808,+5,6)");
        let parsed = parse_reference(&token).unwrap().unwrap();
        assert_eq!(parsed.id, canonical);
        assert_eq!(
            parsed.line_ranges,
            [
                ArtifactLineRange { start: 2, end: 4 },
                ArtifactLineRange { start: 6, end: 6 }
            ],
        );
        assert_eq!(
            &token[parsed.marker_start..parsed.marker_end],
            &token[1..token.len() - 1]
        );
    }

    #[test]
    fn artifact_marker_scan_respects_the_raw_body_byte_limit() {
        let mut body = vec![b'\xff'; MAX_BODY_MARKER_SCAN_BYTES - 3];
        body.extend_from_slice(b"psc:");
        assert_eq!(body_may_contain_artifact_ref(&body), Ok(false));
        body[MAX_BODY_MARKER_SCAN_BYTES - 4..MAX_BODY_MARKER_SCAN_BYTES].copy_from_slice(b"psc:");
        assert_eq!(body_may_contain_artifact_ref(&body), Ok(true));
    }
}
