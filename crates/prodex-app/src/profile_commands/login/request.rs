use super::LoginMethod;
use crate::validate_credential_free_http_url;
use anyhow::Result;
use std::ffi::OsString;

pub(super) fn infer_login_method(codex_args: &[OsString]) -> LoginMethod {
    if codex_args.first().is_some_and(|arg| arg == "status") {
        return LoginMethod::Status;
    }
    codex_args
        .iter()
        .filter_map(|arg| match arg.to_str() {
            Some("--with-opencode") => Some((6, LoginMethod::OpenCode)),
            Some("--with-api-key") => Some((5, LoginMethod::ApiKey)),
            Some("--with-claude" | "--claude") => Some((4, LoginMethod::Claude)),
            Some("--with-antigravity" | "--antigravity" | "--with-agy" | "--agy") => {
                Some((3, LoginMethod::Antigravity))
            }
            Some("--with-access-token") => Some((2, LoginMethod::AccessToken)),
            Some("--device-auth") => Some((1, LoginMethod::DeviceCode)),
            _ => None,
        })
        .max_by_key(|(priority, _)| *priority)
        .map_or(LoginMethod::ChatGpt, |(_, method)| method)
}

pub(super) fn gemini_oauth_login_requested(codex_args: &[OsString]) -> bool {
    !codex_args.first().is_some_and(|arg| arg == "status")
        && codex_args
            .iter()
            .any(|arg| arg == "--with-google" || arg == "--google")
}

pub(super) fn normalize_optional_base_url(value: &str) -> Result<Option<String>> {
    if value.is_empty() {
        return Ok(None);
    }
    validate_credential_free_http_url(value, "profile OpenAI-compatible base URL")?;
    Ok(Some(value.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn login_base_url_rejects_secrets_without_echoing_or_stripping() {
        for value in [
            "https://user:login-password-secret-sentinel@example.test/v1",
            "https://example.test/v1?token=login-query-secret-sentinel",
            "https://example.test/v1#login-fragment-secret-sentinel",
            " not-a-url-login-parse-secret-sentinel ",
        ] {
            let error = normalize_optional_base_url(value).unwrap_err().to_string();

            assert!(
                error.contains("no credentials, query, or fragment"),
                "{error}"
            );
            assert!(!error.contains("secret-sentinel"), "{error}");
        }

        assert_eq!(
            normalize_optional_base_url("https://example.test/v1/").unwrap(),
            Some("https://example.test/v1/".to_string())
        );
    }

    #[test]
    fn removed_gemini_oauth_flags_remain_detectable_for_migration_errors() {
        assert!(gemini_oauth_login_requested(&[OsString::from(
            "--with-google"
        )]));
        assert!(gemini_oauth_login_requested(&[OsString::from("--google")]));
        assert!(!gemini_oauth_login_requested(&[OsString::from(
            "--with-api-key"
        )]));
        assert!(!gemini_oauth_login_requested(&[
            "status".into(),
            "--google".into()
        ]));
    }

    #[test]
    fn login_methods_keep_flag_precedence_and_status_requires_first_position() {
        assert_eq!(
            infer_login_method(&[
                "--with-api-key".into(),
                "--device-auth".into(),
                "--claude".into()
            ]),
            LoginMethod::ApiKey
        );
        assert_eq!(
            infer_login_method(&[
                "--with-opencode".into(),
                "status".into(),
                "--with-api-key".into()
            ]),
            LoginMethod::OpenCode
        );
        assert_eq!(
            infer_login_method(&["status".into(), "--with-api-key".into()]),
            LoginMethod::Status
        );
    }
}
