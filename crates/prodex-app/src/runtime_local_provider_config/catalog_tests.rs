#[test]
fn local_catalog_preserves_original_complete_file_bytes() {
    use serde_json::{Value, json};
    use sha2::{Digest as _, Sha256};

    let home = temp_codex_home("schema-capture");
    let path = home.join(LOCAL_MODEL_CATALOG_FILE);
    let long_model = "x".repeat(4097);
    let cases = [
        ("ordinary", "synthetic-model", 128_000, 120_000),
        ("raw-unicode", " \tcustom\"\\\n雪 ", 0, u64::MAX),
        ("empty-slug", "", 1, 0),
        ("zero-budget", "zero-model", 0, 0),
        ("max-unsigned", "max-model", u64::MAX, u64::MAX),
        ("compact-above-context", "compact-model", 8, u64::MAX),
        ("long-slug", long_model.as_str(), 1, u64::MAX),
    ];
    let mut summary = Vec::new();
    for (name, model, context, compact) in cases {
        write_local_model_catalog(
            &path,
            model,
            context,
            compact,
            LocalModelMetadata::default(),
        )
        .unwrap();
        let contents = fs::read_to_string(&path).unwrap();
        let value: Value = serde_json::from_str(&contents).unwrap();
        let digest = Sha256::digest(contents.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        summary.push(json!({"name":name,"bytes":contents.len(),"sha256":digest,
            "context_window":value["models"][0]["context_window"],
            "auto_compact_token_limit":value["models"][0]["auto_compact_token_limit"]}));
    }
    fs::remove_dir_all(&home).unwrap();
    let expected: Value = serde_json::from_str(include_str!("catalog_baseline.json")).unwrap();
    assert_eq!(Value::Array(summary), expected);
}

#[test]
fn local_ninfer_qwen4_catalog_uses_function_tools() {
    for model in [
        "qwen4-35b-a3b",
        "qwen4-heretic-ud-iq3-s-v2",
        "qwen4-unbound-encode-2bit",
    ] {
        let home = temp_codex_home("ninfer-qwen4");
        let args = vec![
            "-c".into(),
            "model_provider=\"prodex-local\"".into(),
            "-c".into(),
            format!("model=\"{model}\"").into(),
            "-c".into(),
            "model_context_window=524288".into(),
            "-c".into(),
            "model_auto_compact_token_limit=450000".into(),
        ];
        let args = prepare_local_provider_catalog_codex_args(&home, &args, None).unwrap();
        let catalog: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(catalog_path_from_args(&args)).unwrap())
                .unwrap();
        let entry = &catalog["models"][0];
        assert_eq!(entry["slug"], model);
        assert_eq!(
            entry.get("apply_patch_tool_type"),
            Some(&serde_json::Value::Null)
        );
        assert_eq!(entry["shell_type"], "shell_command");
        assert_eq!(entry["supports_search_tool"], false);
        assert_eq!(entry["context_window"], 524288);
        assert_eq!(entry["auto_compact_token_limit"], 450000);
        fs::remove_dir_all(home).unwrap();
    }
}

#[test]
fn local_catalog_discovers_limits_and_images_for_the_selected_model() {
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::time::Duration;

    let defaults = (
        SUPER_DEFAULT_CONTEXT_WINDOW,
        SUPER_DEFAULT_AUTO_COMPACT_LIMIT,
    );
    for (status, metadata, expected, limits) in [
        (
            "200 OK",
            json!({"owned_by":"ninfer","context_window":524288,"architecture":{"input_modalities":["text","image","video"]}}),
            json!(["text", "image"]),
            (524_288, 450_000),
        ),
        (
            "200 OK",
            json!({"context_window":1048576,"modalities":{"vision":true}}),
            json!(["text", "image"]),
            (1_048_576, 900_000),
        ),
        (
            "200 OK",
            json!({"context_length":786432,"architecture":{"input_modalities":["text"]}}),
            json!(["text"]),
            (786_432, 675_000),
        ),
        (
            "200 OK",
            json!({"context_window":0,"modalities":{"vision":false},"architecture":{"input_modalities":["image"]}}),
            json!(["text"]),
            defaults,
        ),
        (
            "200 OK",
            json!({"context_window":u64::MAX}),
            json!(["text"]),
            defaults,
        ),
        ("200 OK", json!({}), json!(["text"]), defaults),
        (
            "403 Forbidden",
            json!({"context_window":524288,"modalities":{"vision":true}}),
            json!(["text"]),
            defaults,
        ),
    ] {
        let server = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = server.local_addr().unwrap();
        server.set_nonblocking(true).unwrap();
        let ninfer = metadata["owned_by"] == "ninfer" && status == "200 OK";
        let mut selected = metadata;
        selected["id"] = json!("synthetic-selected");
        let body = json!({"data":[
            {"id":"another-model","owned_by":"ninfer","context_window":4096,"modalities":{"vision":true}},
            selected,
        ]})
        .to_string();
        let mock = std::thread::spawn(move || {
            let deadline = std::time::Instant::now() + Duration::from_secs(4);
            let mut stream = loop {
                match server.accept() {
                    Ok((stream, _)) => break stream,
                    Err(error)
                        if error.kind() == std::io::ErrorKind::WouldBlock
                            && std::time::Instant::now() < deadline =>
                    {
                        std::thread::sleep(Duration::from_millis(5));
                    }
                    Err(error) => panic!("model metadata request was not received: {error}"),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut headers = String::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
                headers.push_str(&line);
            }
            assert!(headers.starts_with("GET /prefix/v1/models HTTP/1.1\r\n"));
            assert!(
                headers
                    .to_ascii_lowercase()
                    .contains("authorization: bearer synthetic-local-key\r\n")
            );
            write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            )
            .unwrap();
        });
        let home = temp_codex_home("local-vision");
        let prodex_cli::Commands::Super(args) = prodex_cli::parse_cli_command_from([
            "prodex",
            "s",
            "--no-proxy",
            "--url",
            &format!("http://{addr}/prefix/v1"),
            "--api-key",
            "synthetic-local-key",
            "--model",
            "synthetic-selected",
        ])
        .unwrap() else {
            panic!("expected Super")
        };
        let (args, cached) = crate::app_commands::runtime_launch::resolved_super_runtime_tool_args(
            *args, false, None,
        )
        .unwrap();
        let args = prepare_provider_capability_codex_args(
            &home,
            &args.codex_args,
            Some(LocalModelDiscovery {
                cached,
                api_key: args.external_provider_api_key.as_deref(),
                no_proxy: args.no_proxy,
            }),
        )
        .unwrap();
        let catalog: serde_json::Value =
            serde_json::from_str(&fs::read_to_string(catalog_path_from_args(&args)).unwrap())
                .unwrap();
        mock.join().unwrap();
        fs::remove_dir_all(home).unwrap();
        assert_eq!(catalog["models"][0]["input_modalities"], expected);
        let entry = &catalog["models"][0];
        assert_eq!(entry["slug"], "synthetic-selected");
        let patch = if ninfer {
            json!(null)
        } else {
            json!("freeform")
        };
        assert_eq!(entry.get("apply_patch_tool_type"), Some(&patch));
        assert_eq!(entry["supports_search_tool"], !ninfer);
        assert_eq!(catalog["models"][0]["context_window"], limits.0);
        assert_eq!(catalog["models"][0]["auto_compact_token_limit"], limits.1);
        assert_eq!(
            crate::runtime_launch_cli_model_context_window_tokens(&args),
            Some(limits.0 as u64)
        );
        let timeout = codex_cli_config_override_value(
            &args,
            "model_providers.prodex-local.stream_idle_timeout_ms",
        );
        assert_eq!(timeout.as_deref(), (limits != defaults).then_some("900000"));
    }
}

#[test]
fn manual_limits_preserve_ninfer_tools_and_chat_adapter_selection() {
    use serde_json::{Value, json};
    use tiny_http::{Response, Server};
    for (model, patch) in [
        ("custom-alias", Value::Null),
        ("offrail-27b", json!("freeform")),
    ] {
        let server = Server::http("127.0.0.1:0").unwrap();
        let base = format!("http://{}", server.server_addr());
        let home = temp_codex_home("local-manual-ninfer");
        let mock = std::thread::spawn(move || {
            let req = server
                .recv_timeout(std::time::Duration::from_secs(4))
                .unwrap()
                .unwrap();
            assert_eq!(req.url(), "/v1/models");
            let body = json!({"data":[{"id":model,"owned_by":"ninfer","context_window":4096}]});
            req.respond(Response::from_string(body.to_string()))
                .unwrap();
        });
        let args = vec![
            "-c".into(),
            "model_provider=\"prodex-local\"".into(),
            "-c".into(),
            format!("model=\"{model}\"").into(),
            "-c".into(),
            format!("model_providers.prodex-local.base_url=\"{base}\"").into(),
            "-c".into(),
            "model_context_window=32768".into(),
            "-c".into(),
            "model_auto_compact_token_limit=24000".into(),
        ];
        let discovery = LocalModelDiscovery {
            cached: None,
            api_key: None,
            no_proxy: true,
        };
        let args =
            prepare_local_provider_catalog_codex_args(&home, &args, Some(discovery)).unwrap();
        mock.join().unwrap();
        let catalog: Value =
            serde_json::from_slice(&fs::read(catalog_path_from_args(&args)).unwrap()).unwrap();
        fs::remove_dir_all(home).unwrap();
        let entry = &catalog["models"][0];
        assert_eq!(entry.get("apply_patch_tool_type"), Some(&patch));
        assert_eq!(entry["supports_search_tool"], false);
        assert_eq!(entry["context_window"], 32768);
        assert_eq!(entry["auto_compact_token_limit"], 24000);
    }
}

#[test]
fn local_model_lookup_retries_transient_failures_once_with_auth() {
    use std::time::Duration;
    use tiny_http::{Response, Server};

    for (statuses, expected) in [
        (&[503, 200][..], Some(1_048_576)),
        (&[502, 504], None),
        (&[403], None),
    ] {
        let server = Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.server_addr());
        let result = std::thread::scope(|scope| {
            let mock = scope.spawn(|| {
                let mut count = 0;
                while let Some(request) = server.recv_timeout(Duration::from_secs(5)).unwrap() {
                    assert_eq!(request.url(), "/v1/models");
                    assert!(request.headers().iter().any(|h| {
                        h.field.equiv("Authorization") && h.value.as_str() == "Bearer synthetic-key"
                    }));
                    if statuses[count] == 200 {
                        // The recovered server still needs longer than the old three-second timeout.
                        std::thread::sleep(Duration::from_millis(3200));
                    }
                    let body = r#"{"data":[{"id":"test-model","context_window":1048576}]}"#;
                    request
                        .respond(Response::from_string(body).with_status_code(statuses[count]))
                        .unwrap();
                    count += 1;
                }
                count
            });
            let result = local_model_metadata(
                &url,
                "test-model",
                Some("synthetic-key"),
                true,
                LocalModelLookup::LimitsAndImages,
            );
            server.unblock();
            assert_eq!(mock.join().unwrap(), statuses.len());
            result
        });
        assert_eq!(result.ok().and_then(|m| m.context_window), expected);
    }
}

#[test]
fn external_model_limits_use_the_selected_provider_protocol_and_model() {
    use crate::app_commands::runtime_launch::resolved_super_runtime_tool_args;
    use std::time::Duration;
    use tiny_http::{Response, Server};

    for (provider, suffix, header, key, body, compact) in [
        (
            "anthropic",
            "/fixture",
            "x-api-key",
            "synthetic-key",
            json!({"id":"fixture","max_input_tokens":524288}),
            "498073",
        ),
        (
            "gemini",
            "/fixture",
            "x-goog-api-key",
            "synthetic-key",
            json!({"name":"models/fixture","inputTokenLimit":524288}),
            "450000",
        ),
        (
            "deepseek",
            "",
            "authorization",
            "Bearer synthetic-key",
            json!({"data":[{"id":"other","context_window":4096},{"id":"fixture","context_length":524288}]}),
            "450000",
        ),
        (
            "copilot",
            "",
            "authorization",
            "Bearer synthetic-key",
            json!({"data":[{"id":"fixture","capabilities":{"limits":{"max_prompt_tokens":524288,"max_context_window_tokens":1048576}}}]}),
            "498073",
        ),
    ] {
        let server = Server::http("127.0.0.1:0").unwrap();
        let url = format!("http://{}/prefix/", server.server_addr());
        let mock = std::thread::spawn(move || {
            let request = server
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap();
            assert_eq!(request.url(), format!("/prefix/models{suffix}"));
            assert!(
                request
                    .headers()
                    .iter()
                    .any(|h| h.field.equiv(header) && h.value.as_str() == key)
            );
            request
                .respond(Response::from_string(body.to_string()))
                .unwrap();
        });
        let prodex_cli::Commands::Super(args) = prodex_cli::parse_cli_command_from([
            "prodex",
            "s",
            "--provider",
            provider,
            "--base-url",
            &url,
            "--no-proxy",
            "--api-key",
            "synthetic-key",
            "--model",
            "fixture",
        ])
        .unwrap() else {
            panic!("expected Super")
        };
        let (args, _) = resolved_super_runtime_tool_args(*args, false, None).unwrap();
        mock.join().unwrap();
        assert_eq!(
            crate::runtime_launch_cli_model_context_window_tokens(&args.codex_args),
            Some(524_288)
        );
        assert_eq!(
            codex_cli_config_override_value(&args.codex_args, "model_auto_compact_token_limit")
                .as_deref(),
            Some(compact)
        );
    }
}

#[test]
fn local_limit_discovery_skips_manual_settings_and_dry_runs() {
    for extra in [
        &["--dry-run"][..],
        &["--context-window", "32768"],
        &["--auto-compact-token-limit", "12000"],
        &["-c", "model_context_window=4096"],
        &["-c", "model_auto_compact_token_limit=2048"],
        &["-c", "model_catalog_json=\"custom.json\""],
    ] {
        let prodex_cli::Commands::Super(args) = prodex_cli::parse_cli_command_from(
            [
                "prodex",
                "s",
                "--url",
                "http://127.0.0.1:1",
                "--model",
                "synthetic-selected",
            ]
            .into_iter()
            .chain(extra.iter().copied()),
        )
        .unwrap() else {
            panic!("expected Super")
        };
        let (_, images) = crate::app_commands::runtime_launch::resolved_super_runtime_tool_args(
            *args, false, None,
        )
        .unwrap();
        assert!(images.is_none(), "{extra:?}");
    }
}

#[test]
fn local_long_context_timeout_defaults_and_preserves_codex_overrides() {
    let home = temp_codex_home("long-context-timeout");
    fs::create_dir_all(&home).unwrap();
    let key = "model_providers.prodex-local.stream_idle_timeout_ms";
    let mut args = [
        "-c",
        "model_provider=\"prodex-local\"",
        "-c",
        "model_context_window=212992",
        "exec",
        "-",
    ]
    .map(OsString::from)
    .to_vec();
    let projected = preview_local_provider_catalog_codex_args(&home, &args).unwrap();
    assert_eq!(
        codex_cli_config_override_value(&projected, key).as_deref(),
        Some("900000")
    );

    let config = home.join("config.toml");
    fs::write(
        &config,
        "[model_providers.prodex-local]\nstream_idle_timeout_ms = 300000\n",
    )
    .unwrap();
    let projected = preview_local_provider_catalog_codex_args(&home, &args).unwrap();
    assert!(codex_cli_config_override_value(&projected, key).is_none());
    fs::remove_file(config).unwrap();

    args.splice(0..0, ["-c".into(), format!("{key}=45000").into()]);
    let projected = preview_local_provider_catalog_codex_args(&home, &args).unwrap();
    assert_eq!(
        codex_cli_config_override_value(&projected, key).as_deref(),
        Some("45000")
    );
    args.drain(0..2);
    args[3] = "model_context_window=131071".into();
    let projected = preview_local_provider_catalog_codex_args(&home, &args).unwrap();
    assert!(codex_cli_config_override_value(&projected, key).is_none());
    fs::remove_dir_all(home).unwrap();
}
