use super::*;

#[test]
fn scope_parse_preserves_strict_lowercase_normalization_policy() {
    let valid = format!("scscope1:{}", "abcdef0123456789".repeat(4));
    let uppercase = format!("scscope1:{}", "ABCDEF0123456789".repeat(4));
    assert_eq!(
        smart_context_scope_parse(&valid).unwrap().as_deref(),
        Some(valid.as_str())
    );
    assert_eq!(
        smart_context_scope_parse(&uppercase).unwrap().as_deref(),
        Some(valid.as_str())
    );
    for invalid in ["", "scscope1:", "SCSCOPE1:", "scscope1:123", "scscope1:🧭"] {
        assert_eq!(
            smart_context_scope_parse(invalid).unwrap(),
            None,
            "{invalid:?}"
        );
    }
    assert_eq!(
        smart_context_scope_parse(&format!("scscope1:{}g", "0".repeat(63))).unwrap(),
        None
    );
    assert_eq!(
        smart_context_scope_parse(&format!("SCSCOPE1:{}", "A".repeat(64))).unwrap(),
        None
    );
}

#[test]
fn scope_preimage_preserves_each_field_boundary_and_utf8_bytes() {
    let fields = ["tenant", "東京🧭", "openai", "/work/repo", ""];
    let output = smart_context_scope_preimage(fields).unwrap();
    let mut expected = b"prodex-smart-context-scope-v1\0".to_vec();
    for field in fields {
        expected.extend_from_slice(&(field.len() as u64).to_be_bytes());
        expected.extend_from_slice(field.as_bytes());
    }
    assert_eq!(output, expected);
    assert_ne!(
        smart_context_scope_preimage(["a", "bc", "", "", ""]).unwrap(),
        smart_context_scope_preimage(["ab", "c", "", "", ""]).unwrap(),
    );
}

#[test]
fn scope_digest_emits_exact_prefixed_lowercase_sha256_hex() {
    let mut digest = [0u8; 32];
    digest[0] = 0xab;
    digest[31] = 0x0f;
    assert_eq!(
        smart_context_scope_digest_text(&digest).unwrap(),
        format!("scscope1:ab{}0f", "00".repeat(30)),
    );
    assert_eq!(
        smart_context_scope_digest_text(&[0u8; 32]).unwrap(),
        format!("scscope1:{}", "00".repeat(32)),
    );
}

#[test]
fn bounded_static_text_normalizes_prefix_and_computes_digest_lazily() {
    use std::cell::Cell;
    assert_eq!(
        smart_context_static_bounded_text(
            "Generated at: 2026-10-15\nRule: Keep affinity\n",
            || {
                panic!("short text must not request a digest");
            },
        )
        .unwrap(),
        "Rule: Keep affinity",
    );
    let text = "🧭".repeat(65_537);
    let count = Cell::new(0);
    let result = smart_context_static_bounded_text(&text, || {
        count.set(count.get() + 1);
        "sc2:verified".to_string()
    })
    .unwrap();
    assert_eq!(count.get(), 1);
    assert_eq!(
        result,
        format!(
            "{}\npsc static fingerprint item truncated bytes={} hash=sc2:verified",
            "🧭".repeat(65_536),
            text.len()
        )
    );
    let exact = "é".repeat(131_072);
    assert_eq!(
        smart_context_static_bounded_text(&exact, || {
            panic!("exact 256 KiB source must not be truncated");
        })
        .unwrap(),
        exact
    );
}

#[test]
fn bounded_static_id_uses_utf8_cutoff_and_computes_hash_lazily() {
    use std::cell::Cell;
    assert_eq!(
        smart_context_static_bounded_id("  \\folder\\🧭  ", || {
            panic!("a short ID must not require SHA-256")
        })
        .unwrap(),
        "/folder/🧭"
    );
    assert_eq!(
        smart_context_static_bounded_id(&"é".repeat(128), || {
            panic!("an exactly 256-byte ID is not truncated")
        })
        .unwrap(),
        "é".repeat(128),
    );
    let input = "🧭".repeat(65);
    let hashes = Cell::new(0);
    let output = smart_context_static_bounded_id(&input, || {
        hashes.set(hashes.get() + 1);
        "sc2:verified".to_owned()
    })
    .unwrap();
    assert_eq!(hashes.get(), 1);
    assert_eq!(output, format!("{}<id-hash=sc2:verified>", "🧭".repeat(64)));
    assert_eq!(
        smart_context_static_bounded_id("  \u{2003}\t  ", || {
            panic!("whitespace-only input must not be hashed")
        })
        .unwrap(),
        "",
    );
}

#[test]
fn static_payload_serialization_is_byte_exact() {
    assert_eq!(
        smart_context_static_prompt_payload(&[]).unwrap(),
        "prodex-smart-context-static-prompt-cache-v1\n",
    );
    let entries = [
        SmartContextStaticPayloadItem {
            id: "AGENTS.md",
            canonical_text: "rules\n",
            byte_len: 6,
        },
        SmartContextStaticPayloadItem {
            id: "🧭",
            canonical_text: "東京",
            byte_len: 6,
        },
    ];
    assert_eq!(
        smart_context_static_prompt_payload(&entries).unwrap(),
        "prodex-smart-context-static-prompt-cache-v1\n\
         id-bytes:9\nAGENTS.md\ntext-bytes:6\nrules\n\n\
         id-bytes:4\n🧭\ntext-bytes:6\n東京\n",
    );
}

#[test]
fn static_digest_and_truncation_text_preserves_checksum_protocol() {
    let digest = [0_u8; 32];
    let hex = "00".repeat(32);
    assert_eq!(
        smart_context_static_digest_text(&digest, false).unwrap(),
        hex
    );
    assert_eq!(
        smart_context_static_digest_text(&digest, true).unwrap(),
        format!("scpc2:{hex}"),
    );
    let mut digest = [0_u8; 32];
    digest[0] = 0xab;
    digest[31] = 0xef;
    assert_eq!(
        smart_context_static_digest_text(&digest, false).unwrap(),
        format!("ab{}ef", "00".repeat(30)),
    );
    assert_eq!(
        smart_context_static_truncation_line(129, 9_999, &hex).unwrap(),
        format!("psc static fingerprint truncated 129 9999 {hex}\n"),
    );
    assert_eq!(
        smart_context_static_truncation_line(usize::MAX, 0, &hex).unwrap(),
        format!("psc static fingerprint truncated {} 0 {hex}\n", usize::MAX),
    );
}

#[test]
fn static_overflow_preimage_matches_legacy_binary_contract() {
    let id = "🧭/α";
    let hash = "sc2:abcdef";
    let length = usize::MAX;
    let bytes = smart_context_static_overflow_preimage(id, hash, length).unwrap();
    let mut expected = Vec::new();
    expected.extend_from_slice(id.as_bytes());
    expected.push(0);
    expected.extend_from_slice(hash.as_bytes());
    expected.push(0);
    expected.extend_from_slice(&length.to_le_bytes());
    assert_eq!(bytes, expected);
    assert_eq!(
        smart_context_static_overflow_preimage("", "", 0).unwrap(),
        [vec![0_u8, 0_u8], vec![0_u8; size_of::<usize>()]].concat(),
    );
}

#[test]
fn static_overflow_accumulator_wraps_each_digest_byte_independently() {
    let aggregate = [255_u8; 32];
    let digest = [1_u8; 32];
    assert_eq!(
        smart_context_static_overflow_accumulate(&aggregate, &digest).unwrap(),
        [0_u8; 32],
    );
    let aggregate = [200_u8; 32];
    let digest = [200_u8; 32];
    assert_eq!(
        smart_context_static_overflow_accumulate(&aggregate, &digest).unwrap(),
        [144_u8; 32],
    );
    assert_eq!(
        smart_context_static_overflow_accumulate(&[0_u8; 32], &[255_u8; 32]).unwrap(),
        [255_u8; 32],
    );
}

#[test]
fn static_pipeline_canonicalizes_newlines_noise_and_unicode() {
    let input = "\r\n \t\r\nGenerated at: 2026-10-15T11:00:00Z\r\n \
                 Rule: Keep profile affinity  \u{2003}\r\n\r\n\
                 request_id=123e4567-e89b-12d3-a456-426614174000\r\n\
                 Rule: Keep route identity\n  \n";
    assert_eq!(
        canonicalize_smart_context_static_text(input).unwrap(),
        " Rule: Keep profile affinity\n\nRule: Keep route identity",
    );
    for (source, expected) in [
        ("", ""),
        ("\n\r\n\r", ""),
        ("  \u{2003}hello  \u{00a0}\r\n", "  \u{2003}hello"),
        ("alpha\n\n\n", "alpha"),
        ("\n\nalpha\n\nbeta\n\n", "alpha\n\nbeta"),
        ("first\rsecond\r\nthird\n", "first\nsecond\nthird"),
        ("\u{1f9ed} a\u{2028}b  ", "\u{1f9ed} a\u{2028}b"),
    ] {
        assert_eq!(
            canonicalize_smart_context_static_text(source).unwrap(),
            expected,
            "{source:?}",
        );
    }
}

#[test]
fn static_pipeline_keeps_semantic_text_and_redacts_inline_volatile_ids() {
    let before = "Trace request_id=123e4567-e89b-12d3-a456-426614174000 \
                  at 2026-05-04T01:02:03Z\nRule: Keep affinity";
    let after = "Trace request_id=123e4567-e89b-12d3-a456-426614174999 \
                 at 2026-05-05T09:08:07Z\nRule: Keep affinity";
    let expected = "Trace request_id=<id> at <timestamp>\nRule: Keep affinity";
    assert_eq!(
        canonicalize_smart_context_static_text(before).unwrap(),
        expected
    );
    assert_eq!(
        canonicalize_smart_context_static_text(after).unwrap(),
        expected
    );
}

#[test]
fn volatile_normalization_preserves_unicode_after_a_bare_escape() {
    assert_eq!(
        normalize_smart_context_volatile(
            "\u{001b}🧭x",
            SmartContextNormalizationMode::CommandOutput,
        )
        .unwrap(),
        "🧭x",
    );
}

#[test]
fn volatile_normalization_matches_stable_markers_and_unicode_id_whitespace() {
    let first = "\u{001b}[32mFinished\u{001b}[0m at 2026-05-04T01:02:03Z in 1.23s /tmp/prodex-a/run-123 1/10 10% request\u{2003}id=123e4567-e89b-12d3-a456-426614174000";
    assert_eq!(
        normalize_smart_context_volatile(first, SmartContextNormalizationMode::CommandOutput)
            .unwrap(),
        "Finished at <timestamp> in <duration> <tmp-path> <progress> <progress> request\u{2003}id=<id>",
    );
}

#[test]
fn static_context_noise_classifier_keeps_unicode_whitespace_and_comment_rules() {
    for (line, expected) in [
        (
            "\u{2003}#\u{3000}generated\u{2007}:\u{2009}2026-05-04",
            true,
        ),
        ("; request_id = stable", true),
        ("<!-- prodex_current_date: 2026-05-04 -->", true),
        ("timestamp: noon", false),
        ("timestamp = 2026: stable", false),
        ("generated！: 2026", false),
    ] {
        assert_eq!(
            smart_context_static_context_noise_line(line).unwrap(),
            expected,
            "{line:?}"
        );
    }
}

#[test]
fn smart_context_budget_and_capsule_planner_keep_existing_thresholds() {
    for (available, expected_tier) in [
        (1_999, 3),
        (2_000, 2),
        (7_999, 2),
        (8_000, 1),
        (15_999, 1),
        (16_000, 0),
    ] {
        assert_eq!(smart_context_budget_tier(available).unwrap(), expected_tier);
    }
    assert_eq!(
        smart_context_memory_capsule_token_budget(Some(5_000), 1, 1, 5_000, 0, true).unwrap(),
        4_096,
    );
    assert_eq!(
        smart_context_memory_capsule_token_budget(Some(5_000), 0, 0, u64::MAX, 1 << 6, true)
            .unwrap(),
        u64::MAX,
    );
    assert_eq!(
        smart_context_memory_capsule_token_budget(Some(5_000), 1, 1, 5_000, 1 << 0, true).unwrap(),
        0,
    );
    let plan = plan_smart_context_capsules(
        &[
            SmartContextCapsuleInput {
                token_cost: 6,
                required: true,
            },
            SmartContextCapsuleInput {
                token_cost: 5,
                required: true,
            },
            SmartContextCapsuleInput {
                token_cost: 0,
                required: false,
            },
        ],
        10,
    )
    .unwrap();
    assert_eq!(plan.selected, [true, false, true]);
    assert_eq!(plan.used_tokens, 6);
}

#[test]
fn static_truncation_rejects_malformed_digest() {
    assert!(smart_context_static_truncation_line(1, 2, &"g".repeat(64)).is_err());
}
