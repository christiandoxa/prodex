use super::tree::JsonOutput;
use std::fmt::{self, Write};

#[derive(Clone, Copy)]
pub(super) enum NamespaceFormat {
    AsProvided,
    AddMcpPrefix,
}

pub(super) fn write_qualified_name(
    output: &mut JsonOutput,
    namespace: &str,
    name: &str,
    format: NamespaceFormat,
) -> fmt::Result {
    let add_mcp = matches!(format, NamespaceFormat::AddMcpPrefix);
    // The prefixed choice keeps leading whitespace from the original namespace.
    let namespace = if add_mcp && !namespace.trim().is_empty() {
        namespace.trim_end()
    } else {
        namespace.trim()
    };
    let name = name.trim();
    let pair = (add_mcp || namespace.starts_with("mcp__"))
        && !namespace.ends_with('_')
        && !name.starts_with('_')
        && !name.contains("__");
    output.write_char('"')?;
    if add_mcp {
        output.write_str("mcp__")?;
    }
    output.escaped(namespace)?;
    output.write_str(if pair { "__" } else { "--" })?;
    output.escaped(name)?;
    output.write_char('"')
}

pub(crate) fn split_flat_namespace(name: &str) -> Option<(&str, &str)> {
    if let Some((namespace, local)) = name.rsplit_once("--")
        && !namespace.trim().is_empty()
        && !local.trim().is_empty()
    {
        return Some((namespace, local));
    }

    let prefix = "mcp__";
    let (namespace, local) = name.strip_prefix(prefix)?.rsplit_once("__")?;
    if local.trim().is_empty() {
        return None;
    }
    let namespace_end = prefix.len() + namespace.len();
    Some((&name[..namespace_end], local))
}

/// Gemini response names accept overlapping separators and search earlier pairs
/// when the final pair has a blank side. Chat request names use their own rule.
#[cfg(feature = "mojo-rich")]
pub(crate) fn split_gemini_namespace(name: &str) -> Option<(&str, &str)> {
    for (index, pair) in name.as_bytes().windows(2).enumerate().rev() {
        if pair == b"--" {
            let (namespace, local) = (&name[..index], &name[index + 2..]);
            if !namespace.trim().is_empty() && !local.trim().is_empty() {
                return Some((namespace, local));
            }
        }
    }

    let prefix = "mcp__";
    let suffix = name.strip_prefix(prefix)?;
    for (index, pair) in suffix.as_bytes().windows(2).enumerate().rev() {
        if pair == b"__" {
            let local = &suffix[index + 2..];
            if !local.trim().is_empty() {
                return Some((&name[..prefix.len() + index], local));
            }
        }
    }
    None
}
