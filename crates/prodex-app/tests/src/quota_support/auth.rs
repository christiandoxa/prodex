use super::*;
use std::{
    fs,
    io::{Read, Write},
    net::{Shutdown, TcpListener},
    path::PathBuf,
    thread,
    time::Duration,
    time::{SystemTime, UNIX_EPOCH},
};

#[test]
fn chatgpt_refresh_request_debug_redacts_refresh_token() {
    let sentinel = "chatgpt-refresh-debug-secret-sentinel";
    let request = ChatgptRefreshRequest {
        client_id: CHATGPT_AUTH_REFRESH_CLIENT_ID,
        grant_type: "refresh_token",
        refresh_token: sentinel.to_string(),
    };

    let rendered = format!("{request:?}");

    assert!(rendered.contains("<redacted>"), "{rendered}");
    assert!(!rendered.contains(sentinel), "{rendered}");
}

#[test]
fn non_openai_model_provider_disables_quota_summary() {
    for provider in ["amazon-bedrock", "gcp"] {
        let root = temp_dir("non-openai-model-provider");
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join("config.toml"),
            format!("model_provider = '{provider}'\n"),
        )
        .unwrap();
        fs::write(
            secret_store::auth_json_path(&root),
            r#"{"tokens":{"access_token":"test-token"}}"#,
        )
        .unwrap();

        let summary = read_auth_summary(&root);

        assert_eq!(summary.label, format!("model-provider:{provider}"));
        assert!(!summary.quota_compatible);
    }
}

#[test]
fn reset_credit_consume_response_defaults_missing_outcome_to_reset() {
    let response: RateLimitResetCreditConsumeResponse =
        serde_json::from_str(r#"{"rate_limit_reset_credits":{"available_count":0}}"#).unwrap();

    assert_eq!(response.outcome, RateLimitResetCreditConsumeOutcome::Reset);
}

#[test]
fn reset_credit_consume_response_preserves_explicit_outcome() {
    let response: RateLimitResetCreditConsumeResponse =
        serde_json::from_str(r#"{"outcome":"nothingToReset"}"#).unwrap();

    assert_eq!(
        response.outcome,
        RateLimitResetCreditConsumeOutcome::NothingToReset
    );
}

#[test]
fn unauthorized_quota_request_reloads_new_auth_and_retries_once() {
    let temp = crate::test_support::TestTempDir::new("quota-auth-reload-retry");
    let root = temp.path();
    write_auth_json_value(
        root,
        &serde_json::json!({
            "tokens": {"access_token": "new-token", "account_id": "new-account"}
        }),
    )
    .unwrap();
    assert_eq!(read_usage_auth(root).unwrap().access_token, "new-token");
    let mut auth = UsageAuth {
        access_token: "stale-token".to_string(),
        account_id: Some("stale-account".to_string()),
        refresh_token: None,
        expires_at: None,
        last_refresh: None,
    };
    let mut attempts = Vec::new();

    let (status, body) = retry_usage_request_after_unauthorized(&mut auth, root, true, |auth| {
        attempts.push((auth.access_token.clone(), auth.account_id.clone()));
        Ok(if attempts.len() == 1 {
            (reqwest::StatusCode::UNAUTHORIZED, b"{}".to_vec())
        } else {
            (reqwest::StatusCode::OK, b"{}".to_vec())
        })
    })
    .unwrap();

    assert_eq!(status, reqwest::StatusCode::OK);
    assert_eq!(body, b"{}");
    assert_eq!(
        attempts,
        [
            ("stale-token".to_string(), Some("stale-account".to_string())),
            ("new-token".to_string(), Some("new-account".to_string())),
        ]
    );
    assert_eq!(auth.access_token, "new-token");
}

#[test]
fn reset_credit_consume_request_matches_preserved_backend_contract() {
    let root = temp_dir("reset-credit-consume");
    fs::create_dir_all(&root).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = Vec::new();
        let mut content_length = None;
        loop {
            let mut buffer = [0_u8; 1024];
            let read = stream.read(&mut buffer).unwrap();
            if read == 0 {
                break;
            }
            request.extend_from_slice(&buffer[..read]);
            if content_length.is_none()
                && let Some(header_end) =
                    request.windows(4).position(|window| window == b"\r\n\r\n")
            {
                let headers = String::from_utf8_lossy(&request[..header_end]);
                content_length = headers.lines().find_map(|line| {
                    let (name, value) = line.split_once(':')?;
                    name.eq_ignore_ascii_case("content-length")
                        .then(|| value.trim().parse::<usize>().ok())
                        .flatten()
                });
                if let Some(length) = content_length
                    && request.len() >= header_end + 4 + length
                {
                    break;
                }
            } else if let Some(length) = content_length
                && let Some(header_end) =
                    request.windows(4).position(|window| window == b"\r\n\r\n")
                && request.len() >= header_end + 4 + length
            {
                break;
            }
        }
        let body = br#"{"outcome":"alreadyRedeemed"}"#;
        write!(
            stream,
            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .unwrap();
        stream.write_all(body).unwrap();
        String::from_utf8(request).unwrap()
    });
    let client = Client::builder().no_proxy().build().unwrap();
    let auth = UsageAuth {
        access_token: "reset-credit-access".to_string(),
        account_id: Some("acct-reset".to_string()),
        refresh_token: None,
        expires_at: None,
        last_refresh: None,
    };

    let (status, body) = send_rate_limit_reset_credit_consume_request(
        &client,
        &root,
        &format!("http://{address}/api/codex/rate-limit-reset-credits/consume"),
        &auth,
        "prodex-manual-redeem-test",
    )
    .unwrap();

    assert_eq!(status.as_u16(), 200);
    let parsed: RateLimitResetCreditConsumeResponse = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        parsed.outcome,
        RateLimitResetCreditConsumeOutcome::AlreadyRedeemed
    );
    let request = server.join().unwrap();
    assert!(request.starts_with("POST /api/codex/rate-limit-reset-credits/consume HTTP/1.1\r\n"));
    assert!(request.lines().any(|line| {
        let lower = line.to_ascii_lowercase();
        lower.starts_with("authorization:") && lower.contains("bearer ")
    }));
    assert!(
        request
            .lines()
            .any(|line| line.to_ascii_lowercase().starts_with("chatgpt-account-id:"))
    );
    assert!(request.contains(r#"{"redeem_request_id":"prodex-manual-redeem-test"}"#));
}

#[test]
fn accounts_response_extracts_workspace_names() {
    let list: ChatgptAccountsResponse = serde_json::from_str(
        r#"{"accounts":[{"id":"acct_personal","structure":"personal"},{"id":"acct_team","name":"Team Workspace","structure":"workspace"}]}"#,
    )
    .unwrap();
    let accounts = list.accounts();
    assert_eq!(accounts[0].display_name().as_deref(), Some("Personal"));
    assert_eq!(
        accounts[1].display_name().as_deref(),
        Some("Team Workspace")
    );

    let map: ChatgptAccountsResponse = serde_json::from_str(
        r#"{"account_ordering":["acct_team"],"accounts":{"acct_team":{"account":{"account_id":"acct_team","name":"Team Workspace","structure":"workspace"}}}}"#,
    )
    .unwrap();
    assert_eq!(
        map.accounts()[0].display_name().as_deref(),
        Some("Team Workspace")
    );

    let unordered_map: ChatgptAccountsResponse = serde_json::from_str(
        r#"{"accounts":{"acct_team":{"account":{"account_id":"acct_team","name":"Team Workspace","structure":"workspace"}}}}"#,
    )
    .unwrap();
    assert_eq!(
        unordered_map.accounts()[0].display_name().as_deref(),
        Some("Team Workspace")
    );
}

#[test]
fn accounts_check_url_matches_codex_backend_style() {
    assert_eq!(
        chatgpt_accounts_check_url("https://chatgpt.com/backend-api"),
        "https://chatgpt.com/backend-api/wham/accounts/check"
    );
    assert_eq!(
        chatgpt_accounts_check_url("http://127.0.0.1:8080"),
        "http://127.0.0.1:8080/api/codex/accounts/check"
    );
}

#[test]
fn codex_openai_auth_headers_match_upstream_metadata_shape() {
    let request =
        codex_openai_auth_headers(reqwest::blocking::Client::new().get("http://127.0.0.1/"))
            .build()
            .unwrap();
    let headers = request.headers();

    assert_eq!(
        headers
            .get("originator")
            .and_then(|value| value.to_str().ok()),
        Some("codex_cli_rs")
    );
    if let Some(user_agent) = headers
        .get(reqwest::header::USER_AGENT)
        .and_then(|value| value.to_str().ok())
    {
        assert!(user_agent.starts_with("codex_cli_rs/"));
        assert!(!user_agent.contains("prodex"));
    }
}

#[test]
fn codex_openai_auth_headers_include_configured_residency() {
    let root = temp_dir("auth-headers-residency");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("config.toml"), "enforce_residency = 'us'\n").unwrap();

    let request = codex_openai_auth_headers_for_home(
        reqwest::blocking::Client::new().get("http://127.0.0.1/"),
        &root,
    )
    .unwrap()
    .build()
    .unwrap();

    assert_eq!(
        request
            .headers()
            .get("x-openai-internal-codex-residency")
            .and_then(|value| value.to_str().ok()),
        Some("us")
    );
}

#[test]
fn codex_openai_auth_user_agent_uses_codex_version_shape() {
    let user_agent = codex_openai_auth_user_agent_for_version(
        "codex_cli_rs",
        "0.142.5",
        "xterm-256color".to_string(),
    );

    assert!(user_agent.starts_with("codex_cli_rs/0.142.5 ("));
    assert!(user_agent.ends_with(") xterm-256color"));
    assert!(!user_agent.contains("prodex"));
}

#[test]
fn codex_cli_version_output_parses_codex_version() {
    assert_eq!(
        parse_codex_cli_version_output("codex-cli 0.142.5\n").as_deref(),
        Some("0.142.5")
    );
}

#[test]
fn codex_openai_auth_originator_honors_upstream_override() {
    let _env_lock = crate::test_support::TestEnvVarGuard::lock();
    let _originator = crate::test_support::TestEnvVarGuard::set(
        "CODEX_INTERNAL_ORIGINATOR_OVERRIDE",
        "codex-tui",
    );

    assert_eq!(codex_openai_auth_originator(), "codex-tui");
}

#[test]
fn usage_request_retries_one_transient_disconnect() {
    let root = temp_dir("usage-retry");
    fs::create_dir_all(&root).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let mut requests = Vec::new();
        for attempt in 0..2 {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            while !request.windows(4).any(|window| window == b"\r\n\r\n") {
                let mut buffer = [0_u8; 512];
                let read = stream.read(&mut buffer).unwrap();
                if read == 0 {
                    break;
                }
                request.extend_from_slice(&buffer[..read]);
            }
            requests.push(String::from_utf8(request).unwrap());
            if attempt == 0 {
                let _ = stream.shutdown(Shutdown::Both);
                continue;
            }
            let body = br#"{"ok":true}"#;
            write!(
                stream,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .unwrap();
            stream.write_all(body).unwrap();
        }
        requests
    });
    let client = Client::builder()
        .no_proxy()
        .connect_timeout(Duration::from_secs(1))
        .timeout(Duration::from_secs(2))
        .build()
        .unwrap();
    let auth = UsageAuth {
        access_token: "test-token".to_string(),
        account_id: Some("test-account".to_string()),
        refresh_token: None,
        expires_at: None,
        last_refresh: None,
    };

    let (_, body) = send_usage_request(
        &client,
        &root,
        &format!("http://{address}/backend-api/wham/usage"),
        &auth,
    )
    .unwrap();

    assert_eq!(body, br#"{"ok":true}"#);
    let requests = server.join().unwrap();
    assert!(requests.iter().all(|request| {
        request
            .lines()
            .any(|line| line.eq_ignore_ascii_case("x-openai-codex-luna-reserve: 1"))
    }));
}

#[test]
fn refresh_commit_does_not_overwrite_a_new_login() {
    let root = temp_dir("refresh-login-race");
    let codex_home = root.join("profiles/main/codex");
    secret_store::ensure_private_directory(&codex_home).unwrap();
    let _home = crate::test_support::TestEnvVarGuard::set("PRODEX_HOME", root.to_str().unwrap());
    write_auth_json_value(
        &codex_home,
        &serde_json::json!({
            "tokens": {
                "access_token": "new-login-access",
                "refresh_token": "new-login-refresh"
            }
        }),
    )
    .unwrap();

    commit_chatgpt_refresh_if_current(
        &codex_home,
        "old-refresh",
        prodex_quota::ChatgptRefreshResponse {
            id_token: None,
            access_token: Some("stale-refresh-access".to_string()),
            refresh_token: Some("stale-refresh-token".to_string()),
        },
    )
    .unwrap();

    let stored = fs::read_to_string(secret_store::auth_json_path(&codex_home)).unwrap();
    assert!(stored.contains("new-login-access"));
    assert!(!stored.contains("stale-refresh-access"));
}

#[test]
fn auth_refresh_http_error_does_not_expose_provider_body() {
    let root = temp_dir("refresh-error-redaction");
    fs::create_dir_all(&root).unwrap();
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = listener.local_addr().unwrap();
    let server = thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut request = [0_u8; 4096];
        let _ = stream.read(&mut request).unwrap();
        let body = b"provider-secret-sentinel";
        write!(
            stream,
            "HTTP/1.1 400 Bad Request\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        )
        .unwrap();
        stream.write_all(body).unwrap();
    });
    let _env_lock = crate::test_support::TestEnvVarGuard::lock();
    let _endpoint = crate::test_support::TestEnvVarGuard::set(
        CODEX_REFRESH_TOKEN_URL_OVERRIDE_ENV,
        &format!("http://{address}/refresh"),
    );

    let error = request_chatgpt_auth_refresh_direct(&root, "test-refresh-token", true)
        .unwrap_err()
        .to_string();

    assert!(error.contains("HTTP 400"), "{error}");
    assert!(!error.contains("provider-secret-sentinel"), "{error}");
    assert!(!error.contains("test-refresh-token"), "{error}");
    server.join().unwrap();
}

fn temp_dir(name: &str) -> PathBuf {
    let dir = crate::test_support::test_temp_root().join(format!(
        "prodex-auth-summary-{name}-{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    if dir.exists() {
        fs::remove_dir_all(&dir).unwrap();
    }
    dir
}

#[path = "reset_credit_details.rs"]
mod reset_credit_details;

#[test]
fn gcp_quota_remains_native_without_openai_credentials_01650() {
    let root = temp_dir("gcp-native-quota");
    fs::create_dir_all(&root).unwrap();
    fs::write(root.join("config.toml"), "model_provider = 'gcp'\n").unwrap();
    // No auth.json exists. A mistaken OpenAI fetch would fail before returning a report.
    let report =
        crate::fetch_profile_quota_json(&crate::ProfileProvider::Openai, &root, Some("not-a-url"))
            .expect("native provider reporting does not query OpenAI");
    assert_eq!(
        report,
        serde_json::json!({
            "provider": "Google Cloud Vertex AI", "account": "gcp", "plan": "config.toml",
            "status": "Configured", "main": "quota handled by provider/Codex",
            "reset": null, "available": null,
            "details": [
                {"label": "Model provider", "value": "gcp"},
                {"label": "Source", "value": "config.toml"}
            ]
        })
    );
    assert!(!root.join("auth.json").exists());
    let _ = fs::remove_dir_all(root);
}
