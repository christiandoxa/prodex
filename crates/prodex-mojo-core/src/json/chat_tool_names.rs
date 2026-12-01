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
