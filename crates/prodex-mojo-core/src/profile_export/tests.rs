use crate as prodex_mojo_core;
use prodex_mojo_core::profile_export::*;

#[test]
fn profile_export_envelope_schema_is_owned_by_mojo_and_rejects_invalid_metadata() {
    let v2 = |kdf: &'static str,
              salt_base64: &'static str,
              nonce_base64: &'static str,
              memory_kib: u32,
              version: u32| ProfileExportEnvelopeSchemaInput::EncryptedV2 {
        format: "prodex_profile_export",
        version,
        cipher: "aes_256_gcm_siv",
        kdf,
        argon2_version: 0x13,
        argon2_memory_kib: memory_kib,
        argon2_iterations: 1,
        argon2_parallelism: 1,
        salt_base64,
        nonce_base64,
        ciphertext_base64: "AAAAAAAAAAAAAAAAAAAAAA==",
    };
    let salt = "AAAAAAAAAAAAAAAAAAAAAA==";
    let nonce = "AAAAAAAAAAAAAAAA";
    assert_eq!(
        validate_profile_export_envelope_schema(v2("argon2id", salt, nonce, 8 * 1024, 2)),
        Ok(())
    );
    assert_eq!(
        validate_profile_export_envelope_schema(v2("pbkdf2_sha256", salt, nonce, 8 * 1024, 2)),
        Err(ProfileExportEnvelopeSchemaError::Kdf),
        "legacy PBKDF2 must not be accepted as an Argon2id V2 envelope"
    );
    assert_eq!(
        validate_profile_export_envelope_schema(v2("argon2id", salt, "AA==", 8 * 1024, 2)),
        Err(ProfileExportEnvelopeSchemaError::NonceLength)
    );
    assert_eq!(
        validate_profile_export_envelope_schema(v2("argon2id", "not base64!", nonce, 8 * 1024, 2)),
        Err(ProfileExportEnvelopeSchemaError::SaltEncoding)
    );
    assert_eq!(
        validate_profile_export_envelope_schema(v2("argon2id", salt, nonce, 1, 2)),
        Err(ProfileExportEnvelopeSchemaError::Argon2Memory)
    );
    assert_eq!(
        validate_profile_export_envelope_schema(v2("argon2id", salt, nonce, 8 * 1024, 1)),
        Err(ProfileExportEnvelopeSchemaError::KindVersion)
    );
}

#[test]
fn profile_export_policy_kernel_smoke() {
    assert!(validate_collection(256, 4096).is_ok());
    assert_eq!(
        validate_collection(257, 0),
        Err(ProfileExportPolicyViolation::ProfileCount)
    );
    assert_eq!(
        validate_profile_secret_files(17),
        Err(ProfileExportPolicyViolation::ProfileSecretFileCount)
    );
    assert_eq!(
        validate_password_bytes(0),
        Err(ProfileExportPolicyViolation::PasswordSize)
    );
    assert!(validate_pbkdf2_iterations(50_000).is_ok());
    assert_eq!(validate_argon2(0x13, 8 * 1024, 1, 1), Ok(()));
}
