use super::report::session_value_metadata;
use super::session_file::session_metadata_file_stem;
use std::path::Path;

pub(super) fn session_lines_start_resume_metadata<'a>(
    lines: impl IntoIterator<Item = &'a str>,
) -> bool {
    lines
        .into_iter()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .is_some_and(session_line_starts_resume_metadata)
}

pub(super) fn session_line_starts_resume_metadata(line: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(line)
        .ok()
        .is_some_and(|value| session_value_starts_resume_metadata(&value))
}

pub(super) fn session_value_starts_resume_metadata(value: &serde_json::Value) -> bool {
    let metadata = session_value_metadata(value);
    metadata.resume_id.is_some() && matches!(metadata.type_class, 0 | 1)
}

pub(super) fn session_line_resume_id_matches(line: &str, selector: &str) -> bool {
    session_line_resume_id_matches_mode(line, selector, false)
}

pub(super) fn session_line_is_valid_json(line: &str) -> bool {
    serde_json::from_str::<serde_json::Value>(line).is_ok()
}

pub(super) fn session_line_resume_id_matches_mode(line: &str, selector: &str, exact: bool) -> bool {
    session_line_resume_id_matching_mode(line, selector, exact).is_some()
}

pub(super) fn session_line_resume_id_matching_mode(
    line: &str,
    selector: &str,
    exact: bool,
) -> Option<String> {
    serde_json::from_str::<serde_json::Value>(line)
        .ok()
        .and_then(|value| session_value_resume_id(&value))
        .filter(|id| session_id_matches_selector(id, selector, exact))
}

pub(super) fn session_value_resume_id(value: &serde_json::Value) -> Option<String> {
    session_value_metadata(value).resume_id
}

pub(super) fn session_path_id_matches_selector(path: &Path, selector: &str, exact: bool) -> bool {
    session_path_id_matching_selector(path, selector, exact).is_some()
}

pub(super) fn session_path_id_matching_selector(
    path: &Path,
    selector: &str,
    exact: bool,
) -> Option<String> {
    session_path_id(path, |candidate| {
        session_id_matches_selector(candidate, selector, exact)
    })
}

pub(super) fn session_id_matches_selector(id: &str, selector: &str, exact: bool) -> bool {
    (!exact || id.len() == selector.len())
        && id
            .as_bytes()
            .get(..selector.len())
            .is_some_and(|prefix| prefix.eq_ignore_ascii_case(selector.as_bytes()))
}

pub(super) fn full_codex_session_id(selector: &str) -> Option<&str> {
    (selector.len() == 36
        && selector.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        }))
    .then_some(selector)
}

pub(super) fn codex_session_id_from_path(path: &Path) -> Option<String> {
    session_path_id(path, |candidate| full_codex_session_id(candidate).is_some())
}

fn session_path_id(path: &Path, matches: impl FnMut(&str) -> bool) -> Option<String> {
    let name = path.file_name().and_then(|name| name.to_str())?;
    let stem = session_metadata_file_stem(name)
        .or_else(|| path.file_stem().and_then(|stem| stem.to_str()))?;
    find_session_id_in_stem(stem, matches).map(str::to_owned)
}

pub(super) fn find_session_id_in_stem(
    stem: &str,
    mut matches: impl FnMut(&str) -> bool,
) -> Option<&str> {
    if matches(stem) {
        return Some(stem);
    }
    session_id_candidates(stem).find(|candidate| matches(candidate))
}

pub(super) fn session_id_candidates(stem: &str) -> impl Iterator<Item = &str> {
    // Search consecutive five-component windows, including empty components.
    let separators = || stem.match_indices('-').map(|(index, _)| index);
    let starts = std::iter::once(0).chain(separators().map(|index| index + 1));
    let ends = separators().chain(std::iter::once(stem.len())).skip(4);
    starts.zip(ends).map(move |(start, end)| &stem[start..end])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn selector_keeps_uuid_shape_and_casefold_prefix_contract() {
        let id = "01900000-0000-7000-8000-000000000301";
        assert_eq!(full_codex_session_id(id), Some(id));
        assert_eq!(
            full_codex_session_id(&id.to_uppercase()),
            Some(id.to_uppercase().as_str())
        );
        assert_eq!(
            full_codex_session_id("01900000-0000-7000-8000-00000000030"),
            None
        );
        assert!(session_id_matches_selector(
            id,
            "01900000-0000-7000-8000-0000000003",
            false
        ));
        assert!(!session_id_matches_selector(
            id,
            "01900000-0000-7000-8000-0000000003",
            true
        ));
        assert!(!session_id_matches_selector(
            id,
            "01900000-0000-7000-8000-0000000004",
            false
        ));
        let stem = format!("prefix-{id}-suffix");
        assert_eq!(
            find_session_id_in_stem(&stem, |candidate| full_codex_session_id(candidate)
                .is_some()),
            Some(id)
        );
        assert_eq!(
            find_session_id_in_stem("é--prefix-a-b-c-d", |candidate| {
                session_id_matches_selector(candidate, "-prefix-a-b", false)
            }),
            Some("-prefix-a-b-c")
        );
    }
}
