use super::*;

#[test]
fn profile_identity_kernel_smoke() {
    assert_eq!(
        profile_name_from_email(" User+Work@example.com ").unwrap(),
        "user-work_example.com"
    );
    assert_eq!(
        profile_name_candidate("", "fallback", 0).unwrap(),
        "fallback"
    );
    assert_eq!(
        profile_name_candidate("  base  ", "fallback", 1).unwrap(),
        "  base  -2"
    );
    assert_eq!(
        profile_name_candidate("base", "fallback", 10).unwrap(),
        "base-11"
    );
    assert_eq!(
        sanitize_profile_slug("  API_KEY_User@EXAMPLE.com  ").unwrap(),
        "api_key_user_example.com"
    );
    assert_eq!(
        sanitize_profile_slug("雪@EXAMPLE.com").unwrap(),
        "example.com"
    );
    assert_eq!(sanitize_profile_slug("...").unwrap(), "api_key");
    assert_eq!(sanitize_profile_slug(" A/B ").unwrap(), "a-b");
    assert_eq!(
        validate_profile_name("bad/name").unwrap(),
        ProfileNameValidation::PathSeparator
    );
}
