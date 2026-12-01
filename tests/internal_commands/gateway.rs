use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use super::TestDir;

const IO_TIMEOUT: Duration = Duration::from_secs(5);
const STARTUP_TIMEOUT: Duration = Duration::from_secs(15);
const OPENAI_GATEWAY_MOUNT: &str = "/backend-api/prodex";
const OPENAI_RESPONSES_PATH: &str = "/backend-api/prodex/responses";

#[test]
fn gemini_gateway_uses_bridge_without_profiles() {
    let home = TestDir::new();
    assert_gemini_bridge(&home);
}

#[test]
fn gemini_gateway_uses_bridge_with_unrelated_openai_profile() {
    let home = TestDir::new();
    seed_openai_profile(&home);
    assert_gemini_bridge(&home);
}

#[test]
fn gateway_processes_merge_affinity() {
    let home = TestDir::new();
    let (first, first_upstream, first_listen) = start_gemini_gateway(&home);
    let (second, second_upstream, second_listen) = start_gemini_gateway(&home);
    assert_ne!(first.0.id(), second.0.id());

    let log_dirs = [&first_upstream, &second_upstream]
        .map(|upstream| gateway_runtime_log_dir(&home, upstream.local_addr().unwrap()));
    let journal = home.path.join("prodex/runtime-continuation-journal.json");
    let first_bindings = [
        ("response_profile_bindings", "chatcmpl-first"),
        ("session_profile_bindings", "fixture-session-first"),
        ("turn_state_bindings", "fixture-turn-first"),
    ];
    let second_bindings = [
        ("response_profile_bindings", "chatcmpl-second"),
        ("session_profile_bindings", "fixture-session-second"),
        ("turn_state_bindings", "fixture-turn-second"),
    ];

    thread::scope(|scope| {
        let (second_arrived, wait_for_second) = mpsc::sync_channel(1);
        let (release_second, wait_for_release) = mpsc::sync_channel(1);
        scope.spawn(move || {
            answer_gemini_request(second_upstream, "chatcmpl-second", || {
                second_arrived.send(()).unwrap();
                wait_for_release.recv_timeout(IO_TIMEOUT).unwrap();
            });
        });
        let second_request = scope.spawn(|| {
            post_gemini_response(
                second_listen,
                &[
                    ("session_id", "fixture-session-second"),
                    ("x-codex-turn-state", "fixture-turn-second"),
                ],
            )
        });
        wait_for_second.recv_timeout(IO_TIMEOUT).unwrap();

        scope.spawn(move || answer_gemini_request(first_upstream, "chatcmpl-first", || {}));
        let first_response = post_gemini_response(
            first_listen,
            &[
                ("session_id", "fixture-session-first"),
                ("x-codex-turn-state", "fixture-turn-first"),
            ],
        );
        assert_eq!(first_response["id"], "chatcmpl-first");
        wait_for_journal_bindings("first gateway", &journal, &first_bindings, &log_dirs);

        release_second.send(()).unwrap();
        assert_eq!(second_request.join().unwrap()["id"], "chatcmpl-second");
        wait_for_journal_bindings(
            "merged gateway",
            &journal,
            &[first_bindings, second_bindings].concat(),
            &log_dirs,
        );
    });
}

#[test]
fn gateway_rejects_bindings_from_replaced_profile_registration() {
    const PROFILE: &str = "fixture-openai";
    const OLD_RESPONSE: &str = "resp-fixture-stale-registration";
    const NEW_RESPONSE: &str = "resp-fixture-new-registration";

    let home = TestDir::new();
    let prodex_home = home.path.join("prodex");
    let profile_home = home.path.join("external-codex-home");
    fs::create_dir(&prodex_home).unwrap();
    fs::create_dir(&profile_home).unwrap();
    #[cfg(unix)]
    for directory in [&prodex_home, &profile_home] {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(directory, fs::Permissions::from_mode(0o700)).unwrap();
    }
    secret_store::SecretManager::new(secret_store::FileSecretBackend::new())
        .write_text(
            &secret_store::auth_json_location(&profile_home),
            json!({"tokens": {"access_token": "fixture-openai-token", "account_id": "fixture-openai-account"}}).to_string(),
        )
        .unwrap();
    let register_profile = || {
        assert_profile_command(
            isolated_prodex_command(&home)
                .args(["profile", "add", PROFILE, "--activate", "--codex-home"])
                .arg(&profile_home),
        );
    };
    register_profile();

    let upstream = gateway_upstream();
    let log_dir = gateway_runtime_log_dir(&home, upstream.local_addr().unwrap());
    let journal = prodex_home.join("runtime-continuation-journal.json");
    let start = || {
        start_gateway(
            &home,
            gateway_command(&home),
            &upstream,
            OPENAI_GATEWAY_MOUNT,
            "/backend-api",
        )
    };
    let body = json!({"model": "gpt-5.4", "input": "fixture request", "stream": false});

    thread::scope(|scope| {
        let (arrived, wait_for_request) = mpsc::sync_channel(1);
        let (release, wait_for_release) = mpsc::sync_channel(1);
        let first_upstream = &upstream;
        scope.spawn(move || {
            answer_openai_request(first_upstream, OLD_RESPONSE, || {
                arrived.send(()).unwrap();
                wait_for_release.recv_timeout(IO_TIMEOUT * 3).unwrap();
            });
        });
        let (first, listen) = start();
        let request = send_gateway_request(listen, OPENAI_RESPONSES_PATH, &body, &[]);
        wait_for_request.recv_timeout(IO_TIMEOUT).unwrap();
        assert_profile_command(isolated_prodex_command(&home).args(["profile", "remove", PROFILE]));
        register_profile();
        release.send(()).unwrap();
        assert_eq!(read_gateway_response(request)["id"], OLD_RESPONSE);

        crate::test_wait::wait_for_poll(
            "the old gateway's response binding journal transaction",
            IO_TIMEOUT,
            Duration::from_millis(10),
            || {
                let markers = journal_save_markers(&log_dir)?;
                markers
                    .lines()
                    .any(|line| {
                        line.contains("continuation_journal_save_ok")
                            && line.contains("reason=response_ids:fixture-openai")
                    })
                    .then_some(())
            },
        );
        let old_journal: Value = serde_json::from_reader(File::open(&journal).unwrap()).unwrap();
        assert!(
            old_journal["value"]["continuations"]["response_profile_bindings"][OLD_RESPONSE]
                .is_null()
        );
        drop(first);

        scope.spawn(|| answer_openai_request(&upstream, NEW_RESPONSE, || {}));
        let (_second, listen) = start();
        let request = send_gateway_request(listen, OPENAI_RESPONSES_PATH, &body, &[]);
        assert_eq!(read_gateway_response(request)["id"], NEW_RESPONSE);
        wait_for_journal_bindings(
            "replacement gateway",
            &journal,
            &[("response_profile_bindings", NEW_RESPONSE)],
            std::slice::from_ref(&log_dir),
        );
        let journal: Value = serde_json::from_reader(File::open(&journal).unwrap()).unwrap();
        let bindings = &journal["value"]["continuations"]["response_profile_bindings"];
        assert_eq!(bindings[NEW_RESPONSE]["profile_name"], PROFILE);
        assert!(bindings[OLD_RESPONSE].is_null());
    });
}

fn assert_profile_command(command: &mut Command) {
    let output = command.stdin(Stdio::null()).output().unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn gateway_rejects_an_occupied_listen_address() {
    let home = TestDir::new();
    seed_openai_profile(&home);
    let occupied = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = occupied.local_addr().unwrap().to_string();
    let mut child = GatewayChild(
        gateway_command(&home)
            .args(["--listen", &address, "--base-url", "http://127.0.0.1:1"])
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let status = crate::test_wait::wait_for_poll(
        "gateway to reject the occupied port",
        STARTUP_TIMEOUT,
        Duration::from_millis(10),
        || child.0.try_wait().unwrap(),
    );
    let mut stderr = String::new();
    child
        .0
        .stderr
        .take()
        .unwrap()
        .read_to_string(&mut stderr)
        .unwrap();
    assert!(!status.success());
    assert!(
        stderr.contains("failed to bind runtime auto-rotate proxy"),
        "{stderr}"
    );
    assert!(stderr.contains(&address), "{stderr}");
}

#[test]
fn gateway_rejects_non_loopback_listen_address() {
    let home = TestDir::new();
    let output = gateway_command(&home)
        .args(["--listen", "0.0.0.0:4000"])
        .output()
        .unwrap();
    assert!(!output.status.success());
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(
        error.contains("--listen requires a loopback IP and port"),
        "{error}"
    );
}

fn assert_gemini_bridge(home: &TestDir) {
    let (_child, upstream, listen) = start_gemini_gateway(home);
    let response = thread::scope(|scope| {
        scope.spawn(move || answer_gemini_request(upstream, "chatcmpl-fixture", || {}));
        post_gemini_response(listen, &[])
    });
    assert_eq!(response["object"], "response");
    assert!(response["error"].is_null(), "{response}");
    assert_eq!(response["output"][0]["content"][0]["text"], "fixture reply");
}

fn start_gemini_gateway(home: &TestDir) -> (GatewayChild, TcpListener, SocketAddr) {
    let upstream = gateway_upstream();
    let mut command = gateway_command(home);
    command
        .args(["--provider", "gemini"])
        .env("GEMINI_API_KEY", "fixture-gemini-key");
    let (child, listen) = start_gateway(home, command, &upstream, "/v1", "/v1beta");
    (child, upstream, listen)
}

fn gateway_upstream() -> TcpListener {
    let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
    upstream.set_nonblocking(true).unwrap();
    upstream
}

fn start_gateway(
    home: &TestDir,
    mut command: Command,
    upstream: &TcpListener,
    mount_path: &'static str,
    upstream_mount_path: &str,
) -> (GatewayChild, SocketAddr) {
    let upstream_addr = upstream.local_addr().unwrap();
    let base_url = format!("http://{upstream_addr}{upstream_mount_path}");
    let stderr_path = home
        .path
        .join(format!("gateway-{}.stderr", upstream_addr.port()));
    let mut child = GatewayChild(
        command
            .args(["--base-url", &base_url])
            .env("PRODEX_RUNTIME_LOG_RECORD", "1")
            .env("PRODEX_RUNTIME_LOG_FORMAT", "text")
            .env(
                "PRODEX_RUNTIME_LOG_DIR",
                gateway_runtime_log_dir(home, upstream_addr),
            )
            .stdout(Stdio::piped())
            .stderr(File::create(&stderr_path).unwrap())
            .spawn()
            .unwrap(),
    );
    let stdout = child.0.stdout.take().unwrap();
    let (ready, address) = mpsc::sync_channel(1);
    let stdout_reader = thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Some(endpoint) = line.strip_prefix("Prodex gateway listening on http://") {
                let _ = ready.send(endpoint.to_owned());
                return;
            }
        }
    });
    let endpoint = address.recv_timeout(STARTUP_TIMEOUT).unwrap_or_else(|err| {
        let stderr = std::fs::read_to_string(stderr_path).unwrap_or_default();
        panic!("gateway did not start at {mount_path}: {err}; {stderr}");
    });
    stdout_reader.join().unwrap();
    let listen = endpoint
        .strip_suffix(mount_path)
        .and_then(|address| address.parse::<SocketAddr>().ok())
        .unwrap_or_else(|| {
            panic!("gateway reported {endpoint}, expected a listener at {mount_path}")
        });
    assert!(listen.ip().is_loopback());
    (child, listen)
}

fn gateway_runtime_log_dir(home: &TestDir, upstream: SocketAddr) -> PathBuf {
    home.path.join(format!("logs-{}", upstream.port()))
}

fn post_gemini_response(listen: SocketAddr, extra_headers: &[(&str, &str)]) -> Value {
    read_gateway_response(send_gateway_request(
        listen,
        "/v1/responses",
        &json!({"model": "gemini-2.5-pro", "input": "hello from the gateway", "stream": false}),
        extra_headers,
    ))
}

fn send_gateway_request(
    listen: SocketAddr,
    path: &str,
    body: &Value,
    extra_headers: &[(&str, &str)],
) -> TcpStream {
    let body = body.to_string();
    let mut connection = TcpStream::connect_timeout(&listen, IO_TIMEOUT).unwrap();
    connection.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
    connection.set_write_timeout(Some(IO_TIMEOUT)).unwrap();
    write!(
        connection,
        "POST {path} HTTP/1.1\r\nHost: {listen}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    )
    .unwrap();
    for (name, value) in extra_headers {
        write!(connection, "{name}: {value}\r\n").unwrap();
    }
    write!(connection, "\r\n{body}").unwrap();
    connection
}

fn read_gateway_response(mut connection: TcpStream) -> Value {
    let mut response = String::new();
    connection.read_to_string(&mut response).unwrap();
    let (headers, body) = response.split_once("\r\n\r\n").unwrap();
    assert!(headers.starts_with("HTTP/1.1 200 "), "{response}");
    serde_json::from_str(body).unwrap()
}

fn wait_for_journal_bindings(
    phase: &str,
    journal: &Path,
    expected: &[(&str, &str)],
    log_dirs: &[PathBuf],
) {
    let result =
        crate::test_wait::wait_for_poll_result(IO_TIMEOUT, Duration::from_millis(10), || {
            let file =
                File::open(journal).map_err(|err| format!("could not open journal ({err})"))?;
            let journal: Value = serde_json::from_reader(file)
                .map_err(|err| format!("could not parse journal ({err})"))?;
            let continuations = &journal["value"]["continuations"];
            let missing: Vec<_> = expected
                .iter()
                .copied()
                .filter(|&(field, key)| !continuations[field][key].is_object())
                .collect();
            if missing.is_empty() {
                return Ok(());
            }
            Err(format!(
                "generation {} missing bindings {missing:?}",
                journal["generation"]
            ))
        });

    if let Err(last_observation) = result {
        for (index, log_dir) in log_dirs.iter().enumerate() {
            let markers = journal_save_markers(log_dir);
            eprintln!(
                "Gateway {} continuation journal saves:\n{}",
                index + 1,
                markers.as_deref().unwrap_or("no save markers available")
            );
        }
        panic!(
            "timed out waiting for {phase} journal bindings. Last observation was {last_observation}"
        );
    }
}

fn journal_save_markers(log_dir: &Path) -> Option<String> {
    let latest = fs::read_to_string(log_dir.join("prodex-runtime-latest.path")).ok()?;
    let log_name = Path::new(latest.trim_end()).file_name()?;
    let log = fs::read_to_string(log_dir.join(log_name)).ok()?;
    let mut markers: Vec<_> = log
        .lines()
        .rev()
        .filter(|line| line.contains("continuation_journal_save_"))
        .take(8)
        .collect();
    markers.reverse();
    (!markers.is_empty()).then(|| markers.join("\n"))
}

fn gateway_command(home: &TestDir) -> Command {
    let mut command = isolated_prodex_command(home);
    command.arg("gateway");
    command
}

fn isolated_prodex_command(home: &TestDir) -> Command {
    let prodex_home = home.path.join("prodex");
    secret_store::ensure_private_directory(&prodex_home).unwrap();
    // Keep the release notice offline before gateway and profile commands dispatch.
    serde_json::to_writer(
        File::create(prodex_home.join("update-check-codex-aligned-v1.json")).unwrap(),
        &json!({"latest_version": env!("CARGO_PKG_VERSION"), "checked_at": fixture_unix_time()}),
    )
    .unwrap();
    let shared = home.path.join("shared-codex");
    let mut command = Command::new(env!("CARGO_BIN_EXE_prodex"));
    command
        .current_dir(&home.path)
        .env("PRODEX_HOME", prodex_home)
        .env("PRODEX_SHARED_CODEX_HOME", &shared)
        .env("CODEX_HOME", shared)
        .env("CLAUDE_CONFIG_DIR", home.path.join("claude"))
        .env("PRODEX_RUNTIME_LOG_DIR", home.path.join("logs"))
        .env("NO_PROXY", "127.0.0.1,::1")
        .env("no_proxy", "127.0.0.1,::1")
        .env_remove("GEMINI_API_KEYS")
        .env_remove("GEMINI_API_KEY")
        .env_remove("GOOGLE_API_KEYS")
        .env_remove("GOOGLE_API_KEY");
    command
}

fn seed_openai_profile(home: &TestDir) {
    let state_root = home.path.join("prodex");
    let profile_home = home.path.join("openai-profile");
    fs::create_dir_all(&state_root).unwrap();
    fs::create_dir_all(&profile_home).unwrap();
    #[cfg(unix)]
    for directory in [&state_root, &profile_home] {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(directory, fs::Permissions::from_mode(0o700)).unwrap();
    }
    fs::write(
        state_root.join("state.json"),
        json!({
            "active_profile": "fixture-openai",
            "profiles": {
                "fixture-openai": { "codex_home": profile_home, "managed": false }
            }
        })
        .to_string(),
    )
    .unwrap();
}

struct GatewayChild(Child);

impl Drop for GatewayChild {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn answer_gemini_request(listener: TcpListener, response_id: &str, before_reply: impl FnOnce()) {
    let (mut stream, line, body) = accept_upstream_request(&listener, "Bearer fixture-gemini-key");
    assert_eq!(line, "POST /v1beta/openai/chat/completions HTTP/1.1\r\n");
    assert_eq!(body["model"], "gemini-2.5-pro");
    assert_eq!(body["stream"], false);
    assert_eq!(
        body["messages"],
        json!([{"role": "user", "content": "hello from the gateway"}])
    );

    before_reply();
    write_upstream_response(
        &mut stream,
        json!({
            "id": response_id,
            "object": "chat.completion",
            "model": "gemini-2.5-pro",
            "choices": [{
                "index": 0,
                "message": {"role": "assistant", "content": "fixture reply"},
                "finish_reason": "stop"
            }],
            "usage": {"prompt_tokens": 4, "completion_tokens": 2, "total_tokens": 6}
        }),
    );
}

fn answer_openai_request(listener: &TcpListener, response_id: &str, before_reply: impl FnOnce()) {
    loop {
        let (mut stream, line, body) =
            accept_upstream_request(listener, "Bearer fixture-openai-token");
        match line.as_str() {
            "GET /backend-api/wham/usage HTTP/1.1\r\n" => {
                let reset_at = fixture_unix_time();
                write_upstream_response(
                    &mut stream,
                    json!({
                        "email": "fixture@example.com",
                        "plan_type": "plus",
                        "rate_limit": {
                            "primary_window": {"used_percent": 5, "reset_at": reset_at + 18_000, "limit_window_seconds": 18_000},
                            "secondary_window": {"used_percent": 5, "reset_at": reset_at + 604_800, "limit_window_seconds": 604_800}
                        }
                    }),
                );
            }
            "POST /backend-api/codex/responses HTTP/1.1\r\n" => {
                assert_eq!(body["model"], "gpt-5.4");
                assert_eq!(body["stream"], false);
                before_reply();
                write_upstream_response(
                    &mut stream,
                    json!({
                        "object": "response",
                        "id": response_id,
                        "status": "completed",
                        "output": [],
                    }),
                );
                return;
            }
            _ => panic!("unexpected OpenAI fixture request: {line}"),
        }
    }
}

fn fixture_unix_time() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_secs()
}

fn accept_upstream_request(
    listener: &TcpListener,
    expected_auth: &str,
) -> (TcpStream, String, Value) {
    let deadline = Instant::now() + STARTUP_TIMEOUT + IO_TIMEOUT;
    let (mut stream, _) = loop {
        match listener.accept() {
            Ok(connection) => break connection,
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(
                    Instant::now() < deadline,
                    "upstream fixture received no request"
                );
                thread::sleep(Duration::from_millis(10));
            }
            Err(err) => panic!("upstream fixture could not accept request: {err}"),
        }
    };
    stream.set_nonblocking(false).unwrap();
    stream.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
    stream.set_write_timeout(Some(IO_TIMEOUT)).unwrap();
    let mut request = BufReader::new(&mut stream);
    let mut request_line = String::new();
    request.read_line(&mut request_line).unwrap();
    let mut line = String::new();
    let mut content_length = 0;
    let mut has_fixture_key = false;
    loop {
        line.clear();
        assert_ne!(request.read_line(&mut line).unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        let (name, value) = line.split_once(':').unwrap();
        if name.eq_ignore_ascii_case("content-length") {
            content_length = value.trim().parse().unwrap();
        } else if name.eq_ignore_ascii_case("authorization") {
            has_fixture_key = value.trim() == expected_auth;
        }
    }
    assert!(has_fixture_key);
    let mut body = vec![0; content_length];
    request.read_exact(&mut body).unwrap();
    let body = if body.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&body).unwrap()
    };
    (stream, request_line, body)
}

fn write_upstream_response(stream: &mut TcpStream, body: Value) {
    let body = body.to_string();
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
}
