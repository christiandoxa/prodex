use crate::KernelError;

pub fn ascii_casefold_equal_exact(left: &str, right: &str) -> Result<bool, KernelError> {
    Ok(left.eq_ignore_ascii_case(right))
}

pub fn ascii_casefold_starts_with(value: &str, prefix: &str) -> Result<bool, KernelError> {
    Ok(value
        .as_bytes()
        .get(..prefix.len())
        .is_some_and(|start| start.eq_ignore_ascii_case(prefix.as_bytes())))
}

pub fn ascii_casefold_ends_with(value: &str, suffix: &str) -> Result<bool, KernelError> {
    Ok(value
        .len()
        .checked_sub(suffix.len())
        .is_some_and(|start| value.as_bytes()[start..].eq_ignore_ascii_case(suffix.as_bytes())))
}

pub fn ascii_casefold_contains(value: &str, needle: &str) -> Result<bool, KernelError> {
    Ok(ascii_casefold_find(value, needle)?.is_some())
}

pub fn ascii_casefold_find(value: &str, needle: &str) -> Result<Option<usize>, KernelError> {
    if needle.is_empty() {
        return Ok(Some(0));
    }
    Ok(value
        .as_bytes()
        .windows(needle.len())
        .position(|candidate| candidate.eq_ignore_ascii_case(needle.as_bytes())))
}
