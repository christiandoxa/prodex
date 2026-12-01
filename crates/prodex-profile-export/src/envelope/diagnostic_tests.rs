use super::*;
use serde_json::{Value, json};

fn encrypted_v1_envelope_json() -> Value {
    json!({
        "payload_kind": "encrypted",
        "format": PROFILE_EXPORT_FORMAT,
        "version": PROFILE_EXPORT_VERSION_V1,
        "cipher": PROFILE_EXPORT_CIPHER,
        "kdf": PROFILE_EXPORT_KDF,
        "iterations": PROFILE_EXPORT_PBKDF2_MIN_ITERATIONS,
        "salt_base64": base64::engine::general_purpose::STANDARD.encode([0_u8; PROFILE_EXPORT_SALT_BYTES]),
        "nonce_base64": base64::engine::general_purpose::STANDARD.encode([0_u8; PROFILE_EXPORT_NONCE_BYTES]),
        "ciphertext_base64": base64::engine::general_purpose::STANDARD.encode([0_u8; PROFILE_EXPORT_AUTH_TAG_BYTES]),
    })
}

#[test]
fn schema_callers_preserve_header_and_kind_error_precedence() {
    assert_eq!(
        validate_profile_export_header("invalid-format", 77)
            .unwrap_err()
            .to_string(),
        "unsupported profile export format"
    );
    assert_eq!(
        validate_profile_export_header(PROFILE_EXPORT_FORMAT, u32::MAX)
            .unwrap_err()
            .to_string(),
        "unsupported profile export version 4294967295 (supported: 1, 2)"
    );
    let plain = ProfileExportEnvelope::Plain {
        format: PROFILE_EXPORT_FORMAT.to_owned(),
        version: PROFILE_EXPORT_VERSION_V2,
        payload: (),
    };
    assert_eq!(
        validate_profile_export_envelope(&plain)
            .unwrap_err()
            .to_string(),
        "profile export envelope kind requires version 1 (received 2)"
    );

    let mut encrypted = encrypted_v1_envelope_json();
    encrypted["version"] = json!(PROFILE_EXPORT_VERSION_V2);
    encrypted["cipher"] = json!("invalid");
    assert_eq!(
        parse_profile_export_envelope::<Value>(&serde_json::to_vec(&encrypted).unwrap())
            .unwrap_err()
            .to_string(),
        "profile export envelope kind requires version 1 (received 2)"
    );
}

#[test]
fn encrypted_v1_schema_reports_exact_errors_at_the_parser_boundary() {
    for (field, value, expected) in [
        (
            "cipher",
            json!("unsupported"),
            "unsupported profile export cipher",
        ),
        (
            "kdf",
            json!("unsupported"),
            "unsupported profile export KDF",
        ),
        (
            "iterations",
            json!(23),
            "profile export PBKDF2 iteration count 23 is outside safe range 50000..=2000000",
        ),
        (
            "salt_base64",
            json!(""),
            "invalid encrypted export salt encoding",
        ),
        (
            "salt_base64",
            json!("AA=="),
            "invalid encrypted export salt length",
        ),
        (
            "nonce_base64",
            json!("é=="),
            "invalid encrypted export nonce encoding",
        ),
        (
            "nonce_base64",
            json!("AA=="),
            "invalid encrypted export nonce length",
        ),
        (
            "ciphertext_base64",
            json!("=AAA"),
            "invalid encrypted export payload encoding",
        ),
        (
            "ciphertext_base64",
            json!("AA=="),
            "invalid encrypted export payload length",
        ),
    ] {
        let mut envelope = encrypted_v1_envelope_json();
        envelope[field] = value;
        let error = parse_profile_export_envelope::<Value>(&serde_json::to_vec(&envelope).unwrap())
            .unwrap_err();
        assert_eq!(error.to_string(), expected);
    }
}

#[test]
fn encrypted_v2_schema_reports_exact_argon2_limits_before_password_lookup() {
    let mut valid = encrypted_v1_envelope_json();
    valid["payload_kind"] = json!("encrypted_v2");
    valid["version"] = json!(PROFILE_EXPORT_VERSION_V2);
    valid.as_object_mut().unwrap().remove("iterations");
    valid["kdf"] = json!({
        "algorithm": "argon2id",
        "version": PROFILE_EXPORT_ARGON2_VERSION,
        "memory_kib": PROFILE_EXPORT_ARGON2_MIN_MEMORY_KIB,
        "iterations": PROFILE_EXPORT_ARGON2_MIN_ITERATIONS,
        "parallelism": PROFILE_EXPORT_ARGON2_MIN_PARALLELISM,
    });
    let valid: ProfileExportEnvelope<Value> = serde_json::from_value(valid).unwrap();
    for (field, value, expected) in [
        (
            "version",
            json!(99),
            "unsupported profile export Argon2id version 99",
        ),
        (
            "memory_kib",
            json!(0),
            "profile export Argon2id memory cost is outside safe range",
        ),
        (
            "iterations",
            json!(0),
            "profile export Argon2id iteration count is outside safe range",
        ),
        (
            "parallelism",
            json!(0),
            "profile export Argon2id parallelism is outside safe range",
        ),
    ] {
        let mut candidate = serde_json::to_value(&valid).unwrap();
        candidate["kdf"][field] = value;
        let envelope: ProfileExportEnvelope<Value> = serde_json::from_value(candidate).unwrap();
        let error = decode_profile_export_envelope(envelope, || {
            panic!("unsafe Argon2 parameters must fail before password lookup")
        })
        .unwrap_err();
        assert_eq!(error.to_string(), expected);
    }
}

#[test]
fn noncanonical_salt_padding_fails_during_decode_before_password_lookup() {
    let mut wire = encrypted_v1_envelope_json();
    let mut salt = wire["salt_base64"].as_str().unwrap().to_owned();
    let tail = salt.len() - 3;
    salt.replace_range(tail..tail + 1, "B");
    wire["salt_base64"] = json!(salt);

    let envelope = parse_profile_export_envelope::<Value>(&serde_json::to_vec(&wire).unwrap())
        .expect("the schema checks salt shape and size");
    let error = decode_profile_export_envelope(envelope, || {
        panic!("noncanonical salt must fail before password lookup")
    })
    .unwrap_err();
    assert_eq!(error.to_string(), "failed to decode encrypted export salt");
}
