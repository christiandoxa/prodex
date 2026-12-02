use super::{JsonKind, JsonNode, JsonTree, contains_ascii_case_insensitive, depth_first};
use crate::KernelError;

/// Maximum UTF-8 byte length accepted for a provider error body or member.
pub const PROVIDER_ERROR_REJECTION_MAX_INPUT_BYTES: usize = 65_536;
const MAX_RAW_BYTES: usize = 1_048_576;
const MAX_NODES: usize = PROVIDER_ERROR_REJECTION_MAX_INPUT_BYTES + 1;

const REJECTION_MARKERS: &[&str] = &[
    "unsupported",
    "not supported",
    "does not support",
    "unknown_parameter",
    "unknown parameter",
    "unknown_field",
    "unknown field",
    "unknown name",
    "unrecognized",
    "unexpected",
    "not allowed",
    "invalid_argument",
    "invalid argument",
    "invalid_parameter",
    "invalid parameter",
    "extra inputs are not permitted",
];

struct MemberPattern {
    needle: Vec<u8>,
    prefix: Vec<usize>,
}

impl MemberPattern {
    fn new(member: &str) -> Result<Option<Self>, KernelError> {
        let mut needle = Vec::new();
        needle
            .try_reserve_exact(member.len())
            .map_err(|_| KernelError::Capacity)?;
        needle.extend(
            member
                .bytes()
                .filter(u8::is_ascii_alphanumeric)
                .map(|byte| byte.to_ascii_lowercase()),
        );
        if needle.is_empty() {
            return Ok(None);
        }
        let mut prefix = Vec::new();
        prefix
            .try_reserve_exact(needle.len())
            .map_err(|_| KernelError::Capacity)?;
        prefix.push(0);
        let mut matched = 0;
        for &byte in &needle[1..] {
            while matched > 0 && byte != needle[matched] {
                matched = prefix[matched - 1];
            }
            if byte == needle[matched] {
                matched += 1;
            }
            prefix.push(matched);
        }
        Ok(Some(Self { needle, prefix }))
    }

    fn mentions(&self, text: &str) -> bool {
        let mut matched = 0;
        for byte in text.bytes().filter(u8::is_ascii_alphanumeric) {
            let byte = byte.to_ascii_lowercase();
            while matched > 0 && byte != self.needle[matched] {
                matched = self.prefix[matched - 1];
            }
            if byte == self.needle[matched] {
                matched += 1;
                if matched == self.needle.len() {
                    return true;
                }
            }
        }
        false
    }
}

fn rejection_marker(text: &str) -> bool {
    REJECTION_MARKERS
        .iter()
        .any(|marker| contains_ascii_case_insensitive(text, marker))
}

fn array_strings<'a>(tree: &JsonTree<'a>, root: usize) -> impl Iterator<Item = &'a str> {
    depth_first(tree, root, |kind| matches!(kind, JsonKind::Array)).filter_map(|index| {
        let node = &tree.nodes[index];
        matches!(node.kind, JsonKind::String).then_some(node.text)
    })
}

fn object_rejects_member(tree: &JsonTree<'_>, index: usize, member: &MemberPattern) -> bool {
    let mut identifies = false;
    let mut rejects = false;
    for field_index in tree.children(index) {
        let field = &tree.nodes[field_index];
        let key_is = |keys: &[&str]| keys.iter().any(|key| field.key.eq_ignore_ascii_case(key));
        identifies |= member.mentions(field.key)
            || (key_is(&[
                "param",
                "parameter",
                "field",
                "name",
                "path",
                "loc",
                "location",
            ]) && array_strings(tree, field_index).any(|text| member.mentions(text)));
        rejects |= key_is(&["code", "status", "type", "message", "detail", "reason"])
            && array_strings(tree, field_index).any(rejection_marker);
        if identifies && rejects {
            return true;
        }
    }
    false
}

/// Applies the bounded provider error request-member policy to a parsed JSON tree.
pub fn provider_error_rejects_member(
    nodes: &[JsonNode<'_>],
    raw: &str,
    member: &str,
) -> Result<bool, KernelError> {
    if nodes.len() > MAX_NODES
        || raw.len() > MAX_RAW_BYTES
        || member.len() > PROVIDER_ERROR_REJECTION_MAX_INPUT_BYTES
    {
        return Err(KernelError::InvalidInput);
    }
    let tree = JsonTree::new(nodes, raw)?;
    let Some(member) = MemberPattern::new(member)? else {
        return Ok(false);
    };
    Ok(nodes
        .iter()
        .enumerate()
        .any(|(index, node)| match node.kind {
            JsonKind::String => member.mentions(node.text) && rejection_marker(node.text),
            JsonKind::Object => object_rejects_member(&tree, index, &member),
            JsonKind::Array
            | JsonKind::Null
            | JsonKind::False
            | JsonKind::True
            | JsonKind::Number => false,
        }))
}
