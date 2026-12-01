const MAX_FIELDS: usize = 9;
const MAX_FIELD_BYTES: usize = 1024 * 1024;

pub(in crate::app_commands) fn contains_ignore_ascii_case(haystack: &str, needle: &str) -> bool {
    needle.len() <= haystack.len() && contains_bytes(haystack.bytes(), needle.as_bytes())
}

pub(in crate::app_commands) fn log_fields_contain_ignore_ascii_case(
    fields: &[&str],
    needle: &str,
) -> bool {
    assert!(
        (1..=MAX_FIELDS).contains(&fields.len())
            && needle.len() <= MAX_FIELD_BYTES
            && fields.iter().all(|field| field.len() <= MAX_FIELD_BYTES),
        "log search exceeds virtual field bounds"
    );
    let bytes = fields
        .iter()
        .enumerate()
        .flat_map(|(index, field)| (index > 0).then_some(b' ').into_iter().chain(field.bytes()));
    contains_bytes(bytes, needle.as_bytes())
}

fn contains_bytes(mut haystack: impl Iterator<Item = u8>, needle: &[u8]) -> bool {
    if needle.is_empty() {
        return true;
    }
    // A KMP prefix table keeps repeated near-matches linear in input length.
    let mut prefixes = vec![0; needle.len()];
    let mut matched = 0;
    for (index, byte) in needle.iter().copied().enumerate().skip(1) {
        matched = advance(needle, &prefixes, matched, byte);
        prefixes[index] = matched;
    }
    matched = 0;
    haystack.any(|byte| {
        matched = advance(needle, &prefixes, matched, byte);
        matched == needle.len()
    })
}

fn advance(needle: &[u8], prefixes: &[usize], mut matched: usize, byte: u8) -> usize {
    while matched > 0 && !needle[matched].eq_ignore_ascii_case(&byte) {
        matched = prefixes[matched - 1];
    }
    matched + usize::from(needle[matched].eq_ignore_ascii_case(&byte))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn search_handles_long_repetitions_and_keeps_empty_field_separators() {
        let first = "a".repeat(32_000);
        let second = format!("{}B雪", "a".repeat(32_000));
        let query = format!("{}b雪", "A".repeat(500));
        assert!(log_fields_contain_ignore_ascii_case(
            &[&first, "", &second],
            &query
        ));
        assert!(log_fields_contain_ignore_ascii_case(
            &[&first, "", &second],
            "A  A"
        ));
        assert!(!log_fields_contain_ignore_ascii_case(
            &[&first, "", &second],
            "A A"
        ));
        assert!(contains_ignore_ascii_case(&second, &query));
        assert!(!contains_ignore_ascii_case(&second, "b雪雪"));
        assert!(contains_ignore_ascii_case("", ""));
    }

    #[test]
    #[should_panic(expected = "log search exceeds virtual field bounds")]
    fn virtual_search_rejects_an_oversized_query_even_for_empty_fields() {
        log_fields_contain_ignore_ascii_case(&[""], &"x".repeat(MAX_FIELD_BYTES + 1));
    }
}
