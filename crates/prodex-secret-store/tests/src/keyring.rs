use crate::{
    FileSecretBackend, KeyringSecretBackend, SecretBackend, SecretBackendKind,
    SecretBackendSelection, SecretError, SecretLocation, SecretManager,
};

#[test]
fn file_backend_rejects_keyring_locations() {
    let store = SecretManager::new(FileSecretBackend::new());
    let location = SecretLocation::keyring("prodex", "auth");
    let err = store.write_text(&location, "value").unwrap_err();
    assert!(matches!(err, SecretError::UnsupportedLocation { .. }));
}

#[test]
fn keyring_backend_validates_service_name() {
    let backend = KeyringSecretBackend::new("prodex").unwrap();
    assert_eq!(backend.service(), "prodex");

    let err = KeyringSecretBackend::new("   ").unwrap_err();
    assert!(matches!(err, SecretError::InvalidLocation { .. }));

    let err = KeyringSecretBackend::new(" prodex ").unwrap_err();
    assert!(matches!(err, SecretError::InvalidLocation { .. }));
}

#[test]
fn keyring_backend_rejects_empty_location_account() {
    let backend = KeyringSecretBackend::new("prodex").unwrap();
    let location = SecretLocation::keyring("prodex", "");

    let err = backend.read(&location).unwrap_err();

    assert!(matches!(err, SecretError::InvalidLocation { .. }));
}

#[test]
fn keyring_backend_rejects_mismatched_service_without_accessing_the_os_store() {
    let backend = KeyringSecretBackend::new("prodex").unwrap();
    let location = SecretLocation::keyring("another-service", "account");

    let err = backend.read(&location).unwrap_err();

    assert!(matches!(err, SecretError::InvalidLocation { .. }));
}

#[test]
fn selectable_backend_from_kind_requires_keyring_service() {
    assert_eq!(
        SecretBackendSelection::from_kind(SecretBackendKind::File, None)
            .unwrap()
            .kind(),
        SecretBackendKind::File
    );

    let err = SecretBackendSelection::from_kind(SecretBackendKind::Keyring, None).unwrap_err();
    assert!(matches!(err, SecretError::InvalidLocation { .. }));

    let selection =
        SecretBackendSelection::from_kind(SecretBackendKind::Keyring, Some("prodex".to_string()))
            .unwrap();
    let SecretBackendSelection::Keyring(backend) = selection else {
        panic!("expected keyring selection marker");
    };
    assert_eq!(backend.service(), "prodex");
}

#[test]
fn secret_backend_kind_accepts_mixed_ascii_case() {
    assert_eq!(
        "FiLe".parse::<SecretBackendKind>().unwrap(),
        SecretBackendKind::File
    );
    assert_eq!(
        "KeYrInG".parse::<SecretBackendKind>().unwrap(),
        SecretBackendKind::Keyring
    );
}

#[test]
fn secret_backend_kind_rejects_padding_and_non_ascii_names() {
    for value in [" keyring ", "\u{a0}file", "\u{212a}eyring"] {
        let err = value.parse::<SecretBackendKind>().unwrap_err();
        assert!(matches!(err, SecretError::InvalidLocation { .. }));
    }
}
