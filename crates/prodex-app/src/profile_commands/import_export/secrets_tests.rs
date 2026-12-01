use super::*;
use prodex_profile_export::ExportedSecretFile;

fn secret_file(path: &str, text: &str) -> ExportedSecretFile {
    ExportedSecretFile {
        path: path.into(),
        text: text.into(),
    }
}

#[test]
fn imported_kiro_secret_schema_requires_auth_and_checks_duplicate_before_content() {
    let mut profile = ExportedProfile {
        name: "test-profile".into(),
        email: None,
        source_managed: true,
        provider: ProfileProvider::Kiro {
            auth_key: "synthetic-profile-key".into(),
            auth_kind: None,
            profile_arn: None,
            profile_name: None,
            start_url: None,
            region: None,
        },
        auth_json: String::new(),
        secret_files: vec![secret_file(
            KIRO_MODEL_CATALOG_FILE,
            r#"{"models":[{"id":"synthetic-model","name":"Synthetic"}]}"#,
        )],
    };
    assert_eq!(
        validate_exported_secret_files(&profile)
            .unwrap_err()
            .to_string(),
        format!(
            "profile export bundle is missing secret file '{KIRO_CREDENTIALS_FILE}' for profile 'test-profile'"
        )
    );

    profile.secret_files.push(secret_file(
        KIRO_CREDENTIALS_FILE,
        r#"{"auth_key":"synthetic-profile-key","auth_kind":"synthetic","auth_json":"{}"}"#,
    ));
    validate_exported_secret_files(&profile).unwrap();
    profile.secret_files.remove(0);
    validate_exported_secret_files(&profile).unwrap();

    profile
        .secret_files
        .push(secret_file(KIRO_CREDENTIALS_FILE, "invalid JSON"));
    assert_eq!(
        validate_exported_secret_files(&profile)
            .unwrap_err()
            .to_string(),
        format!(
            "profile export bundle contains duplicate secret file '{KIRO_CREDENTIALS_FILE}' for profile 'test-profile'"
        )
    );
}

#[test]
fn imported_secret_paths_fail_before_provider_allowlist() {
    let mut profile = ExportedProfile {
        name: "test-profile".into(),
        email: None,
        source_managed: true,
        provider: ProfileProvider::Openai,
        auth_json: String::new(),
        secret_files: Vec::new(),
    };
    for path in [
        "",
        " \u{3000} ",
        ".",
        "..",
        "../test.json",
        "sub\\test.json",
        "/test.json",
    ] {
        profile.secret_files = vec![secret_file(path, "synthetic")];
        assert_eq!(
            validate_exported_secret_files(&profile)
                .unwrap_err()
                .to_string(),
            format!(
                "profile export bundle contains unsafe secret file path '{path}' for profile 'test-profile'"
            )
        );
    }
}
