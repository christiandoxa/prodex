use super::*;

#[test]
fn message_policy_adds_empty_key_suppression_without_changing_existing_facade() {
    assert!(
        !super::super::structured_log_field_policy("", "value")
            .unwrap()
            .skip
    );
    assert!(
        structured_log_message_field_policy("", "value")
            .unwrap()
            .skip
    );
    for (key, value) in [
        ("request", "7"),
        ("bad key", "value"),
        ("a=b", "value"),
        ("ERROR", "upstream_timeout"),
        ("error", "arbitrary prose"),
        ("upstream_url", "https://example.com/v1?key=fixture"),
        ("clé", "a\u{a0}b"),
    ] {
        assert_eq!(
            structured_log_message_field_policy(key, value),
            super::super::structured_log_field_policy(key, value)
        );
    }
}

#[test]
fn message_field_policy_rejects_invalid_wire_inputs_without_touching_flags() {
    let mut flags = [83_i64; 5];
    let mut call = |version, key, key_len, value, value_len| unsafe {
        prodex_mojo_structured_log_message_field_policy_v1(
            version,
            key,
            key_len,
            value,
            value_len,
            flags.as_mut_ptr() as u64,
        )
    };
    assert_eq!(call(2, 0, 0, 0, 0), 4);
    assert_eq!(call(1, 0, 1, 0, 0), 1);
    assert_eq!(call(1, 0, -1, 0, 0), 1);
    assert_eq!(call(1, 0, 0, 0, 1), 1);
    assert_eq!(call(1, 0, 0, 0, -1), 1);
    assert_eq!(call(1, 0, 67_108_865, 0, 0), 1);
    assert_eq!(call(1, "é".as_ptr() as u64, 1, 0, 0), 1);
    assert_eq!(flags, [83; 5]);
}
