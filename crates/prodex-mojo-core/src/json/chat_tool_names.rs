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
