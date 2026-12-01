use std::collections::{BTreeMap, BTreeSet};

use anyhow::{Result, bail};

pub fn resolve_requested_profile_names(
    available_names: &BTreeSet<String>,
    requested_names: &[String],
) -> Result<Vec<String>> {
    if available_names
        .iter()
        .chain(requested_names)
        .any(String::is_empty)
    {
        bail!("profile export selection requires nonempty profile names");
    }
    if available_names.is_empty() {
        bail!("no profiles configured");
    }
    if requested_names.is_empty() {
        return Ok(available_names.iter().cloned().collect());
    }

    let mut names = Vec::new();
    let mut seen = BTreeSet::new();
    for name in requested_names {
        if !available_names.contains(name) {
            bail!("profile '{name}' does not exist");
        }
        if seen.insert(name.as_str()) {
            names.push(name.clone());
        }
    }
    Ok(names)
}

pub fn resolve_profile_export_active_profile<'a>(
    active_profile: Option<&str>,
    selected_profile_names: impl IntoIterator<Item = &'a str>,
) -> Option<String> {
    let active = active_profile.filter(|name| !name.is_empty())?;
    let mut selected = false;
    for name in selected_profile_names {
        if name.is_empty() {
            return None;
        }
        selected |= name == active;
    }
    selected.then(|| active.to_owned())
}

pub fn resolve_imported_active_profile(
    existing_active_profile: Option<&str>,
    source_active_profile: Option<&str>,
    resolved_profile_names: &BTreeMap<String, String>,
) -> Option<String> {
    if existing_active_profile == Some("")
        || source_active_profile == Some("")
        || resolved_profile_names
            .iter()
            .any(|(source, target)| source.is_empty() || target.is_empty())
    {
        return None;
    }
    existing_active_profile.map(ToOwned::to_owned).or_else(|| {
        source_active_profile.and_then(|active| resolved_profile_names.get(active).cloned())
    })
}
