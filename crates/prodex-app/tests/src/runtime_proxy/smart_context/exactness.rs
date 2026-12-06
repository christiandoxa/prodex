use super::*;

#[test]
fn smart_context_state_snapshots_share_artifact_content() {
    let shared = smart_context_test_shared("snapshot-artifact-arc");
    register_runtime_smart_context_proxy_state(&shared, true, None, None);

    let (_, first) = runtime_smart_context_proxy_state_snapshot(&shared).unwrap();
    let (_, second) = runtime_smart_context_proxy_state_snapshot(&shared).unwrap();

    assert!(Arc::ptr_eq(&first.artifacts, &second.artifacts));
}

#[test]
fn smart_context_prepare_exact_returns_original_bytes_without_state_mutation() {
    let shared = smart_context_test_shared("prepare-minify-exact");
    register_runtime_smart_context_proxy_state(&shared, true, None, None);
    let request = RuntimeProxyRequest {
        method: "POST".to_string(),
        path_and_query: "/backend-api/codex/v1/responses".to_string(),
        headers: vec![("x-prodex-smart-context".to_string(), "exact".to_string())],
        body: br#"{
          "input": [
            {
              "type": "message",
              "role": "developer",
              "content": "keep  spaces\ninside string"
            }
          ]
        }"#
        .to_vec(),
    };
    let before_state = smart_context_test_state_snapshot(&shared);

    let prepared =
        prepare_runtime_smart_context_http_body(77, &request, &shared, RuntimeRouteKind::Responses)
            .expect("smart context prepare");

    assert!(matches!(prepared, Cow::Borrowed(_)));
    assert_eq!(prepared.as_ref(), request.body.as_slice());
    assert_eq!(smart_context_test_state_snapshot(&shared), before_state);
}

#[test]
fn smart_context_prepare_noop_returns_original_bytes() {
    let shared = smart_context_test_shared("prepare-noop-exact-bytes");
    register_runtime_smart_context_proxy_state(&shared, true, None, None);
    let request = RuntimeProxyRequest {
        method: "POST".to_string(),
        path_and_query: "/backend-api/codex/v1/responses".to_string(),
        headers: Vec::new(),
        body: br#"{
          "model": "gpt-5.5",
          "input": [{"type":"message","role":"user","content":"short request"}]
        }"#
        .to_vec(),
    };
    let before_state = smart_context_test_state_snapshot(&shared);

    let prepared = prepare_runtime_smart_context_http_body(
        770,
        &request,
        &shared,
        RuntimeRouteKind::Responses,
    )
    .expect("smart context prepare");

    assert!(matches!(prepared, Cow::Borrowed(_)));
    assert_eq!(prepared.as_ref(), request.body.as_slice());
    assert_eq!(smart_context_test_state_snapshot(&shared), before_state);
}

#[test]
fn smart_context_subthreshold_rewrite_discards_planned_state() {
    let shared = smart_context_test_shared("subthreshold-plan-discard");
    register_runtime_smart_context_proxy_state(&shared, true, None, None);
    smart_context_observe_minimal_budget(&shared);
    let repeated = "x".repeat(SMART_CONTEXT_DUPLICATE_TEXT_MIN_BYTES + 476);
    let request = smart_context_test_request(serde_json::json!({
        "instructions": "Keep this static instruction.",
        "input": [
            {"type":"function_call_output", "call_id":"audit", "output": repeated},
            {"type":"function_call_output", "call_id":"audit", "output": repeated}
        ]
    }));

    let before = smart_context_test_state_snapshot(&shared);
    let prepared =
        prepare_runtime_smart_context_http_body(81, &request, &shared, RuntimeRouteKind::Responses)
            .expect("smart context prepare");

    assert!(matches!(prepared, Cow::Borrowed(_)));
    assert_eq!(prepared.as_ref(), request.body.as_slice());
    assert_eq!(smart_context_test_state_snapshot(&shared), before);
    let log = read_runtime_proxy_test_log(&shared.log_path);
    assert!(log.contains("self_check=token_savings_below_safety_margin"));
}

#[test]
fn smart_context_prepare_passes_invalid_json_unchanged() {
    let shared = smart_context_test_shared("prepare-invalid-json");
    register_runtime_smart_context_proxy_state(&shared, true, None, None);
    let request = RuntimeProxyRequest {
        method: "POST".to_string(),
        path_and_query: "/backend-api/codex/v1/responses".to_string(),
        headers: Vec::new(),
        body: b"{ invalid\n".to_vec(),
    };

    let prepared =
        prepare_runtime_smart_context_http_body(78, &request, &shared, RuntimeRouteKind::Responses)
            .expect("smart context prepare");

    assert!(matches!(&prepared, Cow::Borrowed(_)));
    assert_eq!(prepared.as_ref(), request.body.as_slice());
}

#[test]
fn smart_context_prepare_passes_too_deep_json_unchanged_without_panic_fallback() {
    let shared = smart_context_test_shared("prepare-too-deep-json");
    register_runtime_smart_context_proxy_state(&shared, true, Some(32_000), None);
    let mut nested = serde_json::Value::String("leaf".to_string());
    for _ in 0..runtime_proxy_crate::SMART_CONTEXT_MAX_JSON_DEPTH {
        nested = serde_json::json!({ "nested": nested });
    }
    let body = serde_json::json!({
        "model": "gpt-5.5",
        "input": [{
            "type": "message",
            "role": "user",
            "content": "keep exact"
        }],
        "metadata": nested
    })
    .to_string();
    let request = RuntimeProxyRequest {
        method: "POST".to_string(),
        path_and_query: "/backend-api/codex/v1/responses".to_string(),
        headers: Vec::new(),
        body: body.into_bytes(),
    };

    let prepared =
        prepare_runtime_smart_context_http_body(79, &request, &shared, RuntimeRouteKind::Responses)
            .expect("smart context prepare");

    assert!(matches!(&prepared, Cow::Borrowed(_)));
    assert_eq!(prepared.as_ref(), request.body.as_slice());
    let log = read_runtime_proxy_test_log(&shared.log_path);
    assert!(log.contains("smart_context_prepare_fallback"));
    assert!(log.contains("reason=json_depth_limit"));
    assert!(log.contains("decision=pass_through"));
    assert!(!log.contains("smart_context_panic"));
}

#[test]
fn smart_context_json_shape_guard_rejects_excessive_node_count_iteratively() {
    let value = serde_json::Value::Array(vec![
        serde_json::Value::Null;
        runtime_proxy_crate::SMART_CONTEXT_MAX_JSON_NODES + 1
    ]);

    assert_eq!(
        runtime_proxy_crate::smart_context_unsupported_json_shape_reason(&value),
        Some("json_node_limit")
    );
}

#[test]
fn smart_context_self_check_passes_through_growth_without_rehydrate() {
    let stats = RuntimeSmartContextTransformStats {
        artifacts_stored: 1,
        tool_outputs_condensed: 1,
        tool_call_args_condensed: 0,
        duplicate_texts: 0,
        cross_turn_duplicate_texts: 0,
        repeat_tool_output_refs: 0,
        blob_outputs_condensed: 0,
        rehydrated_refs: 0,
        static_context_deltas: 0,
        repo_state_facts: 0,
        ..RuntimeSmartContextTransformStats::default()
    };

    assert_eq!(
        runtime_smart_context_rewrite_self_check(100, 101, &stats),
        "growth"
    );
}

#[test]
fn smart_context_prepare_preserves_deferred_tool_catalog_during_rewrite() {
    let shared = smart_context_test_shared("rewrite-valid-json");
    register_runtime_smart_context_proxy_state(&shared, true, None, None);
    smart_context_observe_minimal_budget(&shared);
    let output = std::iter::once("error[E0425]: missing symbol at src/lib.rs:42:13".to_string())
        .chain((0..650).map(|index| format!("line {index}: noisy build output")))
        .collect::<Vec<_>>()
        .join("\n");
    let original = serde_json::json!({
        "model": "gpt-4o",
        "tools": [{"type": "tool_search", "execution": "client",
            "parameters": {"type": "object", "properties": {"query": {"type": "string"}}}}],
        "input": [
            {"type": "message", "role": "developer", "content": [
                {"type": "input_text", "text": "Use tools within their documented scope."},
                {"type": "input_text", "text": "<tools>\nDeferred tool namespaces:\n- mcp__notes: Tools for working with notes.\n</tools>"}
            ]},
            {"type": "function_call_output", "call_id": "call_json_valid_1", "output": output},
            {"type": "function_call_output", "call_id": "call_json_valid_2", "output": output}
        ]
    });
    let request = smart_context_test_request(original.clone());

    let rewritten = prepare_runtime_smart_context_http_body(
        142,
        &request,
        &shared,
        RuntimeRouteKind::Responses,
    )
    .expect("smart context prepare");

    let Cow::Owned(body) = rewritten else {
        panic!("expected smart-context rewrite");
    };
    let value = serde_json::from_slice::<serde_json::Value>(&body)
        .expect("rewritten prepare body must remain valid JSON");
    assert_eq!(value["tools"], original["tools"]);
    assert_eq!(value["input"][0], original["input"][0]);
    assert_eq!(value["input"][3]["role"].as_str(), Some("developer"));
    assert!(
        value["input"][1]["output"]
            .as_str()
            .unwrap()
            .contains("error[E0425]: missing symbol at src/lib.rs:42:13")
    );
    assert!(
        value["input"][2]["output"]
            .as_str()
            .unwrap()
            .contains("prodex-context-ref v=1")
    );
    let mut expanded = runtime_smart_context_expand_inline_references(&original, &value).unwrap();
    assert!(runtime_smart_context_inline_reference_round_trip_is_exact(
        &original,
        &mut expanded
    ));
}

#[test]
fn smart_context_prepare_rewrite_preserves_static_prompt_prefix_text() {
    let shared = smart_context_test_shared("rewrite-static-prefix");
    register_runtime_smart_context_proxy_state(&shared, true, None, None);
    smart_context_observe_minimal_budget(&shared);
    let instructions = "Generated at: 2026-05-04T01:02:03Z\nKeep exact static prefix.  ";
    let system = "System prefix line one.\n\nSystem prefix line two.  ";
    let developer = "Developer prefix stays exact.\nUse repo rules.  ";
    let input_system = "Input system prefix\nwith blank lines.\n\nDo not rewrite.  ";
    let output = std::iter::once("error: failed at src/main.rs:10:5".to_string())
        .chain((0..500).map(|index| format!("line {index}: noisy build output")))
        .collect::<Vec<_>>()
        .join("\n");
    let request = smart_context_test_request(serde_json::json!({
        "instructions": instructions,
        "system": system,
        "developer": developer,
        "input": [
            {
                "role": "system",
                "content": input_system,
            },
            {
                "type": "function_call_output",
                "call_id": "call_1",
                "output": output,
            },
            {
                "type": "function_call_output",
                "call_id": "call_2",
                "output": output,
            }
        ]
    }));

    let rewritten =
        prepare_runtime_smart_context_http_body(42, &request, &shared, RuntimeRouteKind::Responses)
            .expect("smart context prepare");

    let Cow::Owned(body) = rewritten else {
        panic!("expected rewritten body");
    };
    let value = serde_json::from_slice::<serde_json::Value>(&body).unwrap();
    assert_eq!(value["instructions"].as_str(), Some(instructions));
    assert_eq!(value["system"].as_str(), Some(system));
    assert_eq!(value["developer"].as_str(), Some(developer));
    assert_eq!(value["input"][3]["role"].as_str(), Some("developer"));
    assert_eq!(value["input"][0]["content"].as_str(), Some(input_system));
    assert!(
        value["input"][1]["output"]
            .as_str()
            .unwrap()
            .contains("error: failed")
    );
    assert!(
        value["input"][2]["output"]
            .as_str()
            .unwrap()
            .contains("prodex-context-ref v=1")
    );
}

#[test]
fn smart_context_preserves_incremental_tools_and_hosted_search() {
    for (compaction, hosted_search) in [(false, false), (false, true), (true, false), (true, true)]
    {
        let shared = smart_context_test_shared("codex-incremental-tools");
        register_runtime_smart_context_proxy_state(&shared, true, None, None);
        smart_context_observe_minimal_budget(&shared);
        let repeated = (0..650)
            .map(|index| format!("line {index}: repeated build diagnostics"))
            .collect::<Vec<_>>()
            .join("\n");
        let mut original = serde_json::json!({
            "model": "gpt-4o",
            "instructions": "",
            "stream": true,
            "tools": [{"type": "web_search", "search_context_size": "medium"}],
            "input": [
                {"type": "additional_tools", "role": "developer", "tools": [
                    {"type": "namespace", "name": "mcp__fixture", "description": "Fixture tools",
                        "tools": [{"type": "function", "name": "read", "parameters": {
                            "type": "object", "properties": {"path": {"type": "string"}}
                        }}]}
                ]},
                {"type": "message", "role": "developer", "content": [{
                    "type": "input_text", "text": "The following tools are no longer available. Do not call them:\n- mcp__fixture.read"
                }]},
                {"type": "additional_tools", "role": "developer", "tools": [
                    {"type": "namespace", "name": "mcp__fixture", "description": "Updated fixture tools",
                        "tools": [{"type": "function", "name": "read", "parameters": {
                            "type": "object", "properties": {"path": {"type": "string"}, "limit": {"type": "integer"}}
                        }}]}
                ]},
                {"type": "function_call_output", "call_id": "call_first", "output": repeated},
                {"type": "function_call_output", "call_id": "call_second", "output": repeated}
            ]
        });
        // Vertex has no hosted search; Lite/Bedrock may retain it at top level.
        if !hosted_search {
            original["tools"] = serde_json::json!([]);
        }
        if compaction {
            original["input"]
                .as_array_mut()
                .unwrap()
                .push(serde_json::json!({"type": "compaction_trigger"}));
        }
        let request = smart_context_test_request(original.clone());
        let prepared = prepare_runtime_smart_context_http_body(
            1671,
            &request,
            &shared,
            RuntimeRouteKind::Responses,
        )
        .unwrap();
        let Cow::Owned(body) = prepared else {
            panic!("expected a real duplicate-output rewrite, not a no-op");
        };
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(value["tools"], original["tools"]);
        assert_eq!(value["instructions"], original["instructions"]);
        for index in 0..3 {
            assert_eq!(value["input"][index], original["input"][index]);
        }
        if compaction {
            assert_eq!(value["input"][5], original["input"][5]);
        }
        assert!(
            value["input"][4]["output"]
                .as_str()
                .unwrap()
                .contains("prodex-context-ref v=1")
        );
        let mut expanded =
            runtime_smart_context_expand_inline_references(&original, &value).unwrap();
        assert!(runtime_smart_context_inline_reference_round_trip_is_exact(
            &original,
            &mut expanded
        ));
    }
}

#[test]
fn smart_context_codex_01690_preserves_cache_options_and_exec_updates() {
    for ttl in ["30m", "12h"] {
        let shared = smart_context_test_shared("native-exec-catalog");
        register_runtime_smart_context_proxy_state(&shared, true, None, None);
        smart_context_observe_minimal_budget(&shared);
        let repeated = (0..650)
            .map(|i| format!("line {i}: repeated compiler diagnostic"))
            .collect::<Vec<_>>()
            .join("\n");
        let original = serde_json::json!({
            "model": "gpt-4o",
            "prompt_cache_key": "synthetic-native-cache",
            "prompt_cache_options": {"ttl": ttl},
            "tools": [{"type": "web_search"}],
            "input": [
                {"type": "additional_tools", "role": "developer", "tools": [
                    {"type": "namespace", "name": "functions", "tools": [
                        {"type": "custom", "name": "exec", "description": "Initial catalog"}
                    ]}
                ]},
                {"type": "message", "role": "developer", "content": [
                    {"type": "input_text", "text": "## Namespace: functions\nUpdated tool definition."}
                ], "internal_chat_message_metadata_passthrough": {
                    "content_item_kinds": ["tools.incremental_update"]
                }},
                {"type": "message", "role": "developer", "content": [
                    {"type": "input_text", "text": "The following definitions are no longer available: functions.old_tool"}
                ]},
                {"type": "function_call_output", "call_id": "call_native_1", "output": repeated},
                {"type": "function_call_output", "call_id": "call_native_2", "output": repeated}
            ]
        });
        let request = smart_context_test_request(original.clone());
        let prepared = prepare_runtime_smart_context_http_body(
            1690,
            &request,
            &shared,
            RuntimeRouteKind::Responses,
        )
        .unwrap();
        let Cow::Owned(body) = prepared else {
            panic!("expected measured duplicate-output savings");
        };
        let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
        assert_eq!(
            value["prompt_cache_options"],
            original["prompt_cache_options"]
        );
        assert_eq!(value["tools"], original["tools"]);
        assert_eq!(
            &value["input"].as_array().unwrap()[..3],
            &original["input"].as_array().unwrap()[..3]
        );
        let mut expanded =
            runtime_smart_context_expand_inline_references(&original, &value).unwrap();
        assert!(runtime_smart_context_inline_reference_round_trip_is_exact(
            &original,
            &mut expanded
        ));
    }
}

#[test]
fn smart_context_large_exact_inline_round_trip_does_not_panic() {
    let shared = smart_context_test_shared("large-exact-inline-round-trip");
    register_runtime_smart_context_proxy_state(&shared, true, None, None);
    smart_context_observe_minimal_budget(&shared);
    let repeated = (0..500)
        .map(|index| format!("line {index}: repeated compiler diagnostic"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut request = smart_context_test_request(serde_json::json!({
        "metadata": "psc:",
        "input": [
            {"type": "function_call_output", "call_id": "call_large_1", "output": repeated},
            {"type": "function_call_output", "call_id": "call_large_2", "output": repeated}
        ]
    }));
    let mut body = vec![b' '; 1_048_577 - request.body.len()];
    body.extend_from_slice(&request.body);
    request.body = body;
    let original: serde_json::Value = serde_json::from_slice(&request.body).unwrap();

    let prepared = prepare_runtime_smart_context_http_body(
        1691,
        &request,
        &shared,
        RuntimeRouteKind::Responses,
    )
    .expect("large smart-context prepare should pass through exact content");
    assert!(
        !read_runtime_proxy_test_log(&shared.log_path).contains("smart_context_panic"),
        "exact large round-trip must not disable Smart Context"
    );

    let Cow::Owned(body) = prepared else {
        panic!("expected duplicate-output rewrite");
    };
    let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
    let mut expanded = runtime_smart_context_expand_inline_references(&original, &value).unwrap();
    assert!(runtime_smart_context_inline_reference_round_trip_is_exact(
        &original,
        &mut expanded
    ));
}

#[test]
fn smart_context_oversized_unexpandable_duplicate_passes_through_without_disabling() {
    let shared = smart_context_test_shared("oversized-unexpandable-duplicate");
    register_runtime_smart_context_proxy_state(&shared, true, None, None);
    smart_context_observe_minimal_budget(&shared);
    let output = format!(
        "[prodex-context-ref v=1 invalid] psc:z\n{}",
        "line: duplicate diagnostic\n".repeat(200)
    );
    let mut request = smart_context_test_request(serde_json::json!({
        "input": [
            {"type": "function_call_output", "call_id": "call_large_1", "output": output},
            {"type": "function_call_output", "call_id": "call_large_2", "output": output}
        ]
    }));
    let mut padded =
        vec![b' '; prodex_context::MAX_CRITICAL_SIGNAL_INPUT_BYTES + 1 - request.body.len()];
    padded.extend_from_slice(&request.body);
    request.body = padded;
    assert!(request.body.len() > prodex_context::MAX_CRITICAL_SIGNAL_INPUT_BYTES);

    let prepared = prepare_runtime_smart_context_http_body(
        1694,
        &request,
        &shared,
        RuntimeRouteKind::Responses,
    )
    .expect("oversized candidate should pass through");

    assert!(matches!(prepared, Cow::Borrowed(_)));
    assert_eq!(prepared.as_ref(), request.body.as_slice());
    let log = read_runtime_proxy_test_log(&shared.log_path);
    assert!(!log.contains("smart_context_panic"), "{log}");
    assert!(!log.contains("smart_context_disabled"), "{log}");
    assert!(log.contains("self_check=critical_signal_limit"), "{log}");
}

#[test]
fn smart_context_large_artifact_reference_still_rehydrates() {
    let shared = smart_context_test_shared("large-artifact-rehydration");
    register_runtime_smart_context_proxy_state(&shared, true, Some(32_000), None);
    let artifact_text = "setup line\nerror: exact stored diagnostic\nlast line";
    let artifact =
        with_runtime_smart_context_artifacts(&shared, |store| store.insert_text(artifact_text))
            .unwrap()
            .unwrap();
    let marker = runtime_smart_context_artifact_ref(&artifact.id);
    let repeated = (0..500)
        .map(|index| format!("line {index}: repeated compiler diagnostic"))
        .collect::<Vec<_>>()
        .join("\n");
    let mut request = smart_context_test_request(serde_json::json!({
        "input": [
            {
                "type": "message",
                "role": "user",
                "content": format!("inspect {marker}")
            },
            {"type": "function_call_output", "call_id": "call_large_1", "output": repeated},
            {"type": "function_call_output", "call_id": "call_large_2", "output": repeated}
        ]
    }));
    let mut body = vec![b' '; 1_048_577 - request.body.len()];
    body.extend_from_slice(&request.body);
    request.body = body;
    assert!(request.body.len() > prodex_context::MAX_CRITICAL_SIGNAL_INPUT_BYTES);

    let prepared = prepare_runtime_smart_context_http_body(
        1692,
        &request,
        &shared,
        RuntimeRouteKind::Responses,
    )
    .expect("large artifact reference should rehydrate");

    let Cow::Owned(body) = prepared else {
        panic!("large artifact reference must not be passed through unresolved");
    };
    let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        value["input"][0]["content"],
        format!("inspect {artifact_text}")
    );
    assert_eq!(value["input"][1]["output"], repeated);
    assert_eq!(value["input"][2]["output"], repeated);
    assert!(
        !read_runtime_proxy_test_log(&shared.log_path).contains("smart_context_panic"),
        "rehydration must not be suppressed by Smart Context panic recovery"
    );
}

#[test]
fn smart_context_small_reference_rehydrates_large_stored_text_without_scanning_it() {
    let shared = smart_context_test_shared("small-reference-large-artifact-rehydration");
    register_runtime_smart_context_proxy_state(&shared, true, Some(10_000_000), None);
    let artifact_text = "ordinary stored artifact text ".repeat(45_000);
    assert!(artifact_text.len() > prodex_context::MAX_CRITICAL_SIGNAL_INPUT_BYTES);
    let artifact =
        with_runtime_smart_context_artifacts(&shared, |store| store.insert_text(&artifact_text))
            .unwrap()
            .unwrap();
    let marker = runtime_smart_context_artifact_ref(&artifact.id);
    let request = smart_context_test_request(serde_json::json!({
        "input": [{
            "type": "message",
            "role": "user",
            "content": format!("inspect {marker}")
        }]
    }));
    assert!(request.body.len() < prodex_context::MAX_CRITICAL_SIGNAL_INPUT_BYTES);

    let prepared = prepare_runtime_smart_context_http_body(
        1693,
        &request,
        &shared,
        RuntimeRouteKind::Responses,
    )
    .expect("small reference to large artifact should rehydrate");

    let Cow::Owned(body) = prepared else {
        panic!("large stored artifact must be restored from its reference");
    };
    let value: serde_json::Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        value["input"][0]["content"],
        format!("inspect {artifact_text}")
    );
    assert!(
        !read_runtime_proxy_test_log(&shared.log_path).contains("smart_context_panic"),
        "rehydration must not be suppressed by Smart Context panic recovery"
    );
}
