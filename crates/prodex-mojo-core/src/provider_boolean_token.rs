pub(crate) fn classify_boolean_token(value: &str) -> Option<bool> {
    let value = value.trim();
    if ["1", "true", "yes", "on"]
        .iter()
        .any(|token| value.eq_ignore_ascii_case(token))
    {
        Some(true)
    } else if ["0", "false", "no", "off"]
        .iter()
        .any(|token| value.eq_ignore_ascii_case(token))
    {
        Some(false)
    } else {
        None
    }
}
