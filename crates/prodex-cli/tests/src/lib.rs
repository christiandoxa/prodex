use super::*;
use std::ffi::OsString;
mod app_server;
mod codex_01491;
mod codex_0161;
mod external_provider;
mod ping;
mod presentation;
mod process_reporting;
mod quota;
mod redeem;
mod runtime_features;
mod session_tail;
mod shortcuts;
mod status;
mod sub_agent;
mod super_expose_alias;
mod super_tools;
fn parse_super_as_runtime_tools(args: &[&str]) -> RuntimeToolArgs {
    let command = parse_cli_command_from(args.iter().copied()).expect("super command should parse");
    let Commands::Super(args) = command else {
        panic!("expected super command");
    };
    args.into_runtime_tool_args()
        .expect("Codex feature plan should succeed")
}
fn parse_super_as_runtime_tools_with_presidio_preference(args: &[&str]) -> RuntimeToolArgs {
    let command = parse_cli_command_from(args.iter().copied()).expect("super command should parse");
    let Commands::Super(args) = command else {
        panic!("expected super command");
    };
    let use_presidio = args.presidio_preference().unwrap_or(false);
    args.into_runtime_tool_args_with_presidio(use_presidio)
        .expect("Codex feature plan should succeed")
}
fn os_args(args: &[&str]) -> Vec<OsString> {
    args.iter().map(OsString::from).collect()
}
fn rendered_codex_args(args: &RuntimeToolArgs) -> Vec<String> {
    args.codex_args
        .iter()
        .map(|arg| arg.to_string_lossy().into_owned())
        .collect()
}
fn assert_same_runtime_tool_args(left: RuntimeToolArgs, right: RuntimeToolArgs) {
    assert_eq!(left.profile, right.profile);
    assert_eq!(left.auto_rotate, right.auto_rotate);
    assert_eq!(left.no_auto_rotate, right.no_auto_rotate);
    assert_eq!(left.skip_quota_check, right.skip_quota_check);
    assert_eq!(left.full_access, right.full_access);
    assert_eq!(left.dry_run, right.dry_run);
    assert_eq!(left.base_url, right.base_url);
    assert_eq!(left.no_proxy, right.no_proxy);
    assert_eq!(left.smart_context, right.smart_context);
    assert_eq!(left.super_mode, right.super_mode);
    assert_eq!(left.tools, right.tools);
    assert_eq!(left.required_tools, right.required_tools);
    assert_eq!(left.presidio, right.presidio);
    assert_eq!(left.external_provider, right.external_provider);
    assert_eq!(
        left.external_provider_api_key,
        right.external_provider_api_key
    );
    assert_eq!(left.codex_args, right.codex_args);
}

#[test]
fn profile_lifecycle_commands_parse_insecure_flag() {
    let Commands::Profile(ProfileCommands::Add(args)) =
        parse_cli_command_from(["prodex", "profile", "add", "main", "--insecure"])
            .expect("profile add should parse")
    else {
        panic!("expected profile add");
    };
    assert!(args.insecure);

    let Commands::Profile(ProfileCommands::Import(args)) =
        parse_cli_command_from(["prodex", "profile", "import", "backup.json", "--insecure"])
            .expect("profile import should parse")
    else {
        panic!("expected profile import");
    };
    assert!(args.insecure);

    let Commands::Profile(ProfileCommands::ImportCurrent(args)) =
        parse_cli_command_from(["prodex", "profile", "import-current", "main", "--insecure"])
            .expect("profile import-current should parse")
    else {
        panic!("expected profile import-current");
    };
    assert!(args.insecure);
}

#[test]
fn doctor_install_parse_as_top_level_command() {
    let command = parse_cli_command_from(["prodex", "doctor", "--install"])
        .expect("doctor install should parse");
    let Commands::Doctor(args) = command else {
        panic!("expected doctor command");
    };
    assert!(args.install);
}

#[test]
fn runtime_broker_hidden_command_accepts_no_secret_arguments() {
    let command = parse_cli_command_from(["prodex", "__runtime-broker"])
        .expect("runtime broker command should parse without configuration arguments");
    assert!(matches!(
        command,
        Commands::RuntimeBroker(RuntimeBrokerArgs {})
    ));

    assert!(
        parse_cli_command_from([
            "prodex",
            "__runtime-broker",
            "--admin-token",
            "must-not-enter-argv",
        ])
        .is_err()
    );
    assert!(
        parse_cli_command_from([
            "prodex",
            "__runtime-broker",
            "--instance-token",
            "must-not-enter-argv",
        ])
        .is_err()
    );
}

#[test]
fn sub_agent_exec_hidden_command_is_not_rewritten_to_managed_run() {
    let args = os_args(&[
        "prodex",
        "__sub-agent-exec",
        "--config",
        "/tmp/config.json",
        "--task-file",
        "/tmp/task.txt",
    ]);
    assert!(!should_default_cli_invocation_to_run(&args));
    assert!(matches!(
        parse_cli_command_from(args).unwrap(),
        Commands::SubAgentExec(_)
    ));
}

#[test]
fn secret_bearing_runtime_args_debug_is_redacted_through_commands() {
    const API_KEY: &str = "debug-api-key-sentinel";
    const AUTH_TOKEN: &str = "debug-auth-token-sentinel";
    const BASE_URL: &str = "https://debug-base-url-sentinel.example";
    const CODEX_ARG: &str = "debug-codex-arg-sentinel";

    let super_command = parse_cli_command_from([
        "prodex",
        "super",
        "--provider",
        "deepseek",
        "--base-url",
        BASE_URL,
        "--api-key",
        API_KEY,
        CODEX_ARG,
    ])
    .expect("super command should parse");
    let super_debug = format!("{super_command:?}");
    let Commands::Super(super_args) = super_command else {
        panic!("expected super command");
    };
    let runtime_tools_debug = format!(
        "{:?}",
        super_args
            .into_runtime_tool_args()
            .expect("Codex feature plan should succeed")
    );

    let gateway_debug = format!(
        "{:?}",
        parse_cli_command_from([
            "prodex",
            "gateway",
            "--base-url",
            BASE_URL,
            "--api-key",
            API_KEY,
        ])
        .expect("gateway command should parse")
    );

    for rendered in [super_debug, runtime_tools_debug, gateway_debug] {
        assert!(rendered.contains("<redacted>"), "{rendered}");
        for secret in [API_KEY, AUTH_TOKEN, BASE_URL, CODEX_ARG] {
            assert!(!rendered.contains(secret), "{rendered}");
        }
    }
}
#[test]
fn super_url_sets_runtime_base_url_for_local_rewrite_proxy() {
    let args = parse_super_as_runtime_tools(&["prodex", "super", "--url", "http://127.0.0.1:8131"]);
    assert_eq!(args.base_url.as_deref(), Some("http://127.0.0.1:8131/v1"));
}
#[test]
fn super_url_local_provider_uses_openai_responses_wire_api() {
    let args = parse_super_as_runtime_tools(&[
        "prodex",
        "super",
        "--url",
        "http://127.0.0.1:8131",
        "--model",
        "qwen3-coder",
    ]);
    let rendered = rendered_codex_args(&args);
    assert!(rendered.contains(&"model_provider=\"prodex-local\"".to_string()));
    assert!(rendered.contains(&"model=\"qwen3-coder\"".to_string()));
    assert!(rendered.contains(&"model_providers.prodex-local.wire_api=\"responses\"".to_string()));
    assert!(
        rendered.contains(&"model_providers.prodex-local.requires_openai_auth=true".to_string())
    );
    assert!(
        rendered.contains(&"model_providers.prodex-local.supports_websockets=false".to_string())
    );
    assert!(rendered.contains(&"model_reasoning_summary=\"none\"".to_string()));
}
#[test]
fn super_model_without_provider_selects_codex_model() {
    let args =
        parse_super_as_runtime_tools(&["prodex", "s", "--model", "gpt-test", "exec", "review"]);

    assert!(rendered_codex_args(&args).contains(&"model=\"gpt-test\"".to_string()));
    assert_eq!(args.external_provider, None);
    assert_eq!(args.base_url, None);
    assert!(!args.skip_quota_check);
}
#[test]
fn super_deepseek_provider_expands_to_local_responses_adapter_config() {
    let args = parse_super_as_runtime_tools(&[
        "prodex",
        "s",
        "--provider",
        "deepseek",
        "--model",
        "deepseek-v4-pro",
        "--api-key",
        "ds-test-key",
        "exec",
        "review",
    ]);
    assert_eq!(
        args.external_provider,
        Some(SuperExternalProvider::DeepSeek)
    );
    assert_eq!(
        args.external_provider_api_key.as_deref(),
        Some("ds-test-key")
    );
    assert_eq!(args.base_url.as_deref(), Some("https://api.deepseek.com"));
    assert!(args.skip_quota_check);
    let rendered = rendered_codex_args(&args);
    assert!(rendered.contains(&"model_provider=\"prodex-deepseek\"".to_string()));
    assert!(rendered.contains(&"model=\"deepseek-v4-pro\"".to_string()));
    assert!(rendered.contains(
        &"model_providers.prodex-deepseek.base_url=\"https://api.deepseek.com\"".to_string()
    ));
    assert!(
        rendered.contains(&"model_providers.prodex-deepseek.wire_api=\"responses\"".to_string())
    );
    assert!(rendered.contains(&"web_search=\"live\"".to_string()));
    assert!(rendered.contains(&"model_reasoning_summary=\"none\"".to_string()));
    assert!(rendered.contains(&"features.apps=false".to_string()));
    assert!(!rendered.iter().any(|arg| arg.contains("ds-test-key")));
}
#[test]
fn super_gemini_provider_expands_to_local_responses_adapter_config() {
    let args = parse_super_as_runtime_tools(&[
        "prodex",
        "s",
        "--provider",
        "gemini",
        "--api-key",
        "gemini-test-key",
        "exec",
        "review",
    ]);
    assert_eq!(args.external_provider, Some(SuperExternalProvider::Gemini));
    assert_eq!(
        args.external_provider_api_key.as_deref(),
        Some("gemini-test-key")
    );
    assert_eq!(
        args.base_url.as_deref(),
        Some("https://generativelanguage.googleapis.com/v1beta")
    );
    assert!(args.skip_quota_check);
    let rendered = rendered_codex_args(&args);
    assert!(rendered.contains(&"model_provider=\"prodex-gemini\"".to_string()));
    assert!(rendered.contains(&"model=\"auto\"".to_string()));
    assert!(rendered.contains(&"model_providers.prodex-gemini.name=\"Azure\"".to_string()));
    assert!(rendered.contains(
        &"model_providers.prodex-gemini.base_url=\"https://generativelanguage.googleapis.com/v1beta\""
            .to_string()
    ));
    assert!(rendered.contains(&"model_providers.prodex-gemini.wire_api=\"responses\"".to_string()));
    assert!(rendered.contains(&"model_context_window=1048576".to_string()));
    assert!(rendered.contains(&"model_auto_compact_token_limit=900000".to_string()));
    assert!(rendered.contains(&"model_reasoning_summary=\"none\"".to_string()));
    assert!(
        !rendered
            .iter()
            .any(|arg| arg.starts_with("model_supports_reasoning_summaries="))
    );
    assert!(rendered.contains(&"web_search=\"live\"".to_string()));
    assert!(rendered.contains(&"features.apps=false".to_string()));
    assert!(rendered.contains(&"features.image_generation=true".to_string()));
    assert!(!rendered.iter().any(|arg| arg.contains("gemini-test-key")));
}
#[test]
fn codex_remote_control_defaults_to_managed_run_passthrough() {
    assert!(should_default_cli_invocation_to_run(&os_args(&[
        "prodex",
        "remote-control",
        "--help",
    ])));
    let command = parse_cli_command_from(["prodex", "remote-control", "--help"])
        .expect("remote-control should parse as run passthrough");
    let Commands::Run(args) = command else {
        panic!("expected run command");
    };
    assert_eq!(args.codex_args, os_args(&["remote-control", "--help"]));
}
#[test]
fn codex_archive_commands_default_to_managed_run_passthrough() {
    for passthrough in [
        ["archive", "019c9e3d-45a0-7ad0-a6ee-b194ac2d44f9"],
        ["unarchive", "019c9e3d-45a0-7ad0-a6ee-b194ac2d44f9"],
    ] {
        let mut raw_args = vec![OsString::from("prodex")];
        raw_args.extend(passthrough.iter().map(|value| OsString::from(*value)));
        assert!(should_default_cli_invocation_to_run(&raw_args));
        let command = parse_cli_command_from(raw_args).expect("codex archive command should parse");
        let Commands::Run(args) = command else {
            panic!("expected run command");
        };
        assert_eq!(
            args.codex_args,
            passthrough
                .iter()
                .map(|value| OsString::from(*value))
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn codex_0149_queue_and_agents_default_to_exact_managed_run_passthrough() {
    for passthrough in [
        vec![
            "queue",
            "--thread",
            "019c9e3d-45a0-7ad0-a6ee-b194ac2d44f9",
            "--message",
            "continue the audit",
        ],
        vec!["agents", "--no-alt-screen"],
    ] {
        let mut raw_args = vec![OsString::from("prodex")];
        raw_args.extend(passthrough.iter().map(OsString::from));
        assert!(should_default_cli_invocation_to_run(&raw_args));

        let Commands::Run(args) =
            parse_cli_command_from(raw_args).expect("Codex 0.149 command should pass through")
        else {
            panic!("expected run command");
        };
        assert_eq!(args.codex_args, os_args(&passthrough));
    }
}

#[test]
fn run_passes_codex_short_profile_after_separator() {
    let Commands::Run(prodex_args) =
        parse_cli_command_from(["prodex", "run", "-p", "main"]).expect("Prodex profile parses")
    else {
        panic!("expected run command");
    };
    assert_eq!(prodex_args.profile.as_deref(), Some("main"));
    assert!(prodex_args.codex_args.is_empty());

    let Commands::Run(args) =
        parse_cli_command_from(["prodex", "run", "--profile", "main", "--", "-p", "bedrock"])
            .expect("run should parse Codex short profile after separator")
    else {
        panic!("expected run command");
    };

    assert_eq!(args.profile.as_deref(), Some("main"));
    assert_eq!(args.codex_args, os_args(&["-p", "bedrock"]));
}

#[test]
fn upstream_codex_doctor_remains_available_through_explicit_run() {
    let Commands::Run(args) = parse_cli_command_from(["prodex", "run", "doctor", "--json"])
        .expect("explicit upstream doctor should parse")
    else {
        panic!("expected run command");
    };
    assert_eq!(args.codex_args, os_args(&["doctor", "--json"]));
}
#[test]
fn codex_delete_defaults_to_managed_run_passthrough() {
    assert!(should_default_cli_invocation_to_run(&os_args(&[
        "prodex",
        "delete",
        "019c9e3d-45a0-7ad0-a6ee-b194ac2d44f9",
    ])));
    let command =
        parse_cli_command_from(["prodex", "delete", "019c9e3d-45a0-7ad0-a6ee-b194ac2d44f9"])
            .expect("codex delete should parse as run passthrough");
    let Commands::Run(args) = command else {
        panic!("expected run command");
    };
    assert_eq!(
        args.codex_args,
        os_args(&["delete", "019c9e3d-45a0-7ad0-a6ee-b194ac2d44f9"])
    );
}
#[test]
fn codex_exec_resume_output_schema_defaults_to_managed_run_passthrough() {
    assert!(should_default_cli_invocation_to_run(&os_args(&[
        "prodex",
        "exec",
        "resume",
        "019c9e3d-45a0-7ad0-a6ee-b194ac2d44f9",
        "--output-schema",
        "schema.json",
        "return json",
    ])));
    let command = parse_cli_command_from([
        "prodex",
        "exec",
        "resume",
        "019c9e3d-45a0-7ad0-a6ee-b194ac2d44f9",
        "--output-schema",
        "schema.json",
        "return json",
    ])
    .expect("exec resume should parse as run passthrough");
    let Commands::Run(args) = command else {
        panic!("expected run command");
    };
    assert_eq!(
        args.codex_args,
        os_args(&[
            "exec",
            "resume",
            "019c9e3d-45a0-7ad0-a6ee-b194ac2d44f9",
            "--output-schema",
            "schema.json",
            "return json",
        ])
    );
}
#[test]
fn codex_command_server_subcommands_default_to_run_passthrough() {
    for subcommand in ["mcp-server", "app-server", "exec-server"] {
        assert!(should_default_cli_invocation_to_run(&os_args(&[
            "prodex", subcommand, "--help",
        ])));
        let command = parse_cli_command_from(["prodex", subcommand, "--help"])
            .expect("command-server subcommand should parse as run passthrough");
        let Commands::Run(args) = command else {
            panic!("expected run command");
        };
        assert_eq!(args.codex_args, os_args(&[subcommand, "--help"]));
    }
}
#[test]
fn codex_mcp_server_meta_args_are_exact_run_passthrough() {
    let passthrough = [
        "mcp-server",
        "--stdio",
        "--method",
        "tools/call",
        "--params",
        r#"{"_meta":{"trace_id":"trace-smoke"},"meta":{"compat":"codex-rust-v0.132.0"},"arguments":{"image":{"detail":"low"}}}"#,
    ];
    let mut argv = vec!["prodex"];
    argv.extend(passthrough);
    let command = parse_cli_command_from(argv).expect("mcp-server args should parse as run");
    let Commands::Run(args) = command else {
        panic!("expected run command");
    };
    assert_eq!(args.codex_args, os_args(&passthrough));
}
#[test]
fn codex_command_server_detection_is_first_arg_only() {
    assert!(is_codex_command_server_subcommand(&os_args(&[
        "mcp-server",
        "--stdio",
    ])));
    assert!(is_codex_command_server_subcommand(&os_args(&[
        "app-server",
        "--stdio",
    ])));
    assert!(is_codex_command_server_subcommand(&os_args(&[
        "exec-server",
        "--stdio",
    ])));
    assert!(!is_codex_command_server_subcommand(&os_args(&[
        "remote-control",
    ])));
    assert!(!is_codex_command_server_subcommand(&os_args(&[
        "exec",
        "mcp-server",
    ])));
    assert!(!is_codex_command_server_subcommand(&[]));
}
#[test]
fn session_list_parses_line_modes_and_filters() {
    let command = parse_cli_command_from([
        "prodex",
        "session",
        "list",
        "--id-only",
        "--profile",
        "main",
        "--query",
        "triage",
        "--limit",
        "5",
        "--parent-only",
    ])
    .expect("session list should parse");
    let Commands::Session(SessionCommands::List(args)) = command else {
        panic!("expected session list command");
    };
    assert!(args.id_only);
    assert!(!args.resume_command);
    assert_eq!(args.profile.as_deref(), Some("main"));
    assert_eq!(args.query.as_deref(), Some("triage"));
    assert_eq!(args.limit, Some(5));
    assert!(!args.include_subagents);
    assert!(args.parent_only);
}
#[test]
fn session_current_parses_resume_command_filters_and_cwd() {
    let command = parse_cli_command_from([
        "prodex",
        "session",
        "current",
        "--resume-command",
        "--profile",
        "main",
        "--query",
        "triage",
        "--cwd",
        "/tmp/work",
    ])
    .expect("session current should parse");
    let Commands::Session(SessionCommands::Current(args)) = command else {
        panic!("expected session current command");
    };
    assert!(!args.id_only);
    assert!(args.resume_command);
    assert_eq!(args.profile.as_deref(), Some("main"));
    assert_eq!(args.query.as_deref(), Some("triage"));
    assert_eq!(args.cwd.as_deref(), Some(std::path::Path::new("/tmp/work")));
    assert!(!args.include_subagents);
}

#[test]
fn session_line_modes_conflict_with_json_and_each_other() {
    assert!(parse_cli_command_from(["prodex", "session", "list", "--json", "--id-only"]).is_err());
    assert!(
        parse_cli_command_from([
            "prodex",
            "session",
            "current",
            "--id-only",
            "--resume-command",
        ])
        .is_err()
    );
}
#[test]
fn session_resume_parses_partial_id() {
    let command = parse_cli_command_from(["prodex", "session", "resume", "1234abcd"])
        .expect("session resume should parse");
    let Commands::Session(SessionCommands::Resume(args)) = command else {
        panic!("expected session resume command");
    };
    assert_eq!(args.id, "1234abcd");
}

#[test]
fn log_parses_as_top_level_command_with_modes() {
    let Commands::Log(default) =
        parse_cli_command_from(["prodex", "log"]).expect("log should parse")
    else {
        panic!("expected log command");
    };
    assert_eq!(default.mode, LogMode::Stream);
    assert!(!default.json);

    let Commands::Log(upstream) = parse_cli_command_from(["prodex", "log", "upstream", "--json"])
        .expect("upstream log should parse")
    else {
        panic!("expected log command");
    };
    assert_eq!(upstream.mode, LogMode::Upstream);
    assert!(upstream.json);
}

#[test]
fn info_parses_as_read_only_summary_command() {
    let Commands::Info(default) =
        parse_cli_command_from(["prodex", "info"]).expect("info should parse")
    else {
        panic!("expected info command");
    };
    assert!(!default.json);
    assert!(!default.tokens);

    let Commands::Info(json) =
        parse_cli_command_from(["prodex", "info", "--json"]).expect("info json should parse")
    else {
        panic!("expected info command");
    };
    assert!(json.json);

    let Commands::Info(tokens) =
        parse_cli_command_from(["prodex", "info", "--tokens"]).expect("info tokens should parse")
    else {
        panic!("expected info command");
    };
    assert!(tokens.tokens);
}

#[test]
fn super_expose_alias_parses_local_endpoint() {
    let command = parse_cli_command_from([
        "prodex",
        "s",
        "expose",
        "--listen",
        "127.0.0.1:0",
        "--no-tunnel",
        "--no-presidio",
        "--tool",
        "rtk",
    ])
    .expect("super expose should parse");
    let Commands::SuperExpose(args) = command else {
        panic!("expected hidden super expose command");
    };
    assert_eq!(args.listen, "127.0.0.1:0");
    assert!(args.no_tunnel);
    assert!(!args.tunnel);
    assert_eq!(args.mode, SuperExposeMode::Full);
    assert!(args.super_args.no_presidio);
    assert!(
        args.super_args
            .tools
            .contains(&prodex_optional_tools::OptionalToolId::Rtk)
    );
}

#[test]
fn super_expose_alias_accepts_super_options_before_expose() {
    let command = parse_cli_command_from([
        "prodex",
        "s",
        "--no-presidio",
        "--model",
        "model-before-expose",
        "expose",
        "--no-tunnel",
    ])
    .expect("options before expose should parse");
    let Commands::SuperExpose(args) = command else {
        panic!("expected hidden super expose command");
    };
    assert!(args.super_args.no_presidio);
    assert_eq!(
        args.super_args.local_model.as_deref(),
        Some("model-before-expose")
    );
    assert!(args.no_tunnel);
}

#[test]
fn super_expose_exec_selects_exec_only_surface() {
    let command = parse_cli_command_from([
        "prodex",
        "s",
        "expose",
        "exec",
        "--listen",
        "127.0.0.1:0",
        "--no-presidio",
    ])
    .expect("super expose exec should parse");
    let Commands::SuperExpose(args) = command else {
        panic!("expected hidden super expose command");
    };
    assert_eq!(args.mode, SuperExposeMode::Exec);
    assert!(args.mode.exec_only());
    assert_eq!(args.listen, "127.0.0.1:0");
}

#[test]
fn super_profile_named_expose_is_not_rewritten_as_expose_command() {
    let command = parse_cli_command_from([
        "prodex",
        "s",
        "--profile",
        "expose",
        "--no-presidio",
        "--dry-run",
    ])
    .expect("profile named expose should stay a Super launch");
    let Commands::Super(args) = command else {
        panic!("expected Super command");
    };
    assert_eq!(args.profile.as_deref(), Some("expose"));
}

#[test]
fn super_expose_exec_openai_tunnel_alias_parses() {
    let Commands::SuperExpose(args) = parse_cli_command_from([
        "prodex",
        "s",
        "expose",
        "exec",
        "--openai-tunnel-id",
        "tunnel_0123456789abcdef0123456789abcdef",
        "--no-presidio",
    ])
    .expect("exec-only OpenAI tunnel expose should parse") else {
        panic!("expected SuperExpose");
    };
    assert_eq!(args.mode, SuperExposeMode::Exec);
    assert_eq!(
        args.openai_tunnel_id.as_deref(),
        Some("tunnel_0123456789abcdef0123456789abcdef")
    );
    assert!(
        parse_cli_command_from([
            "prodex",
            "s",
            "expose",
            "exec",
            "--openai-tunnel-id",
            "tunnel_0123456789abcdef0123456789abcdef",
            "--no-tunnel",
        ])
        .is_err()
    );
}
