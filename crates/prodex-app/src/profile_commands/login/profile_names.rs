pub(super) fn default_api_key_profile_name(openai_base_url: Option<&str>) -> String {
    openai_base_url
        .and_then(|base_url| reqwest::Url::parse(base_url).ok())
        .and_then(|url| {
            let host = url.host_str()?.trim();
            prodex_profile_identity::profile_slug(&format!("api_key_{host}"))
        })
        .unwrap_or_else(|| "api_key".to_owned())
}

pub(super) fn unique_profile_name_for_slug(
    slug: &str,
    is_available: impl FnMut(&str) -> bool,
) -> String {
    let base = sanitize_profile_slug(slug);
    prodex_profile_identity::unique_profile_name_from_base(&base, "api_key", is_available)
}

pub(super) fn sanitize_profile_slug(value: &str) -> String {
    prodex_profile_identity::profile_slug(value).unwrap_or_else(|| "api_key".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn profile_slug_sanitizer_preserves_allowed_characters_and_fallback() {
        assert_eq!(
            sanitize_profile_slug("  API_KEY_User@EXAMPLE.com  "),
            "api_key_user_example.com"
        );
        assert_eq!(sanitize_profile_slug("雪@EXAMPLE.com"), "example.com");
        assert_eq!(sanitize_profile_slug("---"), "api_key");
        assert_eq!(sanitize_profile_slug(" A/B "), "a-b");
    }

    #[test]
    fn unique_profile_name_for_slug_checks_candidates_in_order() {
        let mut checked = Vec::new();
        let name = unique_profile_name_for_slug(" A/B ", |candidate| {
            checked.push(candidate.to_string());
            candidate == "a-b-3"
        });

        assert_eq!(name, "a-b-3");
        assert_eq!(checked, ["a-b", "a-b-2", "a-b-3"]);
    }

    #[test]
    fn default_api_key_profile_name_uses_sanitized_host_and_fallback() {
        assert_eq!(
            default_api_key_profile_name(Some("https://api.openai.com:8443/v1")),
            "api_key_api.openai.com"
        );
        assert_eq!(
            default_api_key_profile_name(Some("https://API.OPENAI.COM/v1")),
            "api_key_api.openai.com"
        );
        assert_eq!(
            default_api_key_profile_name(Some("https://[::1]/v1")),
            "api_key_---1"
        );
        assert_eq!(default_api_key_profile_name(None), "api_key");
        assert_eq!(
            default_api_key_profile_name(Some("file:///tmp/codex")),
            "api_key"
        );
        assert_eq!(default_api_key_profile_name(Some("not a URL")), "api_key");
    }
}
