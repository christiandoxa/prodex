use serde_json::{Value, json};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use super::TestDir;

const IO_TIMEOUT: Duration = Duration::from_secs(5);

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
        IO_TIMEOUT,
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
    let upstream = TcpListener::bind("127.0.0.1:0").unwrap();
    upstream.set_nonblocking(true).unwrap();
    let base_url = format!("http://{}/v1beta", upstream.local_addr().unwrap());
    let stderr_path = home.path.join("gateway.stderr");
    let mut child = GatewayChild(
        gateway_command(home)
            .args(["--provider", "gemini", "--base-url", &base_url])
            .env("GEMINI_API_KEY", "fixture-gemini-key")
            .stdout(Stdio::piped())
            .stderr(File::create(&stderr_path).unwrap())
            .spawn()
            .unwrap(),
    );
    let stdout = child.0.stdout.take().unwrap();
    let (ready, address) = mpsc::sync_channel(1);
    let stdout_reader = thread::spawn(move || {
        for line in BufReader::new(stdout).lines().map_while(Result::ok) {
            if let Some(bind) = line
                .strip_prefix("Prodex gateway listening on http://")
                .and_then(|endpoint| endpoint.strip_suffix("/v1"))
            {
                let _ = ready.send(bind.parse::<SocketAddr>().unwrap());
                return;
            }
        }
    });
    let listen = address.recv_timeout(IO_TIMEOUT).unwrap_or_else(|err| {
        let stderr = std::fs::read_to_string(stderr_path).unwrap_or_default();
        panic!("Gemini gateway did not start: {err}; {stderr}");
    });
    stdout_reader.join().unwrap();
    assert!(listen.ip().is_loopback());

    let body =
        json!({"model": "gemini-2.5-pro", "input": "hello from the gateway", "stream": false});
    let mut connection = TcpStream::connect_timeout(&listen, IO_TIMEOUT).unwrap();
    connection.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
    connection.set_write_timeout(Some(IO_TIMEOUT)).unwrap();
    let mut response = String::new();
    thread::scope(|scope| {
        scope.spawn(move || answer_gemini_request(upstream));
        let body = body.to_string();
        write!(
            connection,
            "POST /v1/responses HTTP/1.1\r\nHost: {listen}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        )
        .unwrap();
        connection.read_to_string(&mut response).unwrap();
    });
    let (headers, body) = response.split_once("\r\n\r\n").unwrap();
    assert!(headers.starts_with("HTTP/1.1 200 "), "{response}");
    let response: Value = serde_json::from_str(body).unwrap();
    assert_eq!(response["object"], "response");
    assert!(response["error"].is_null(), "{response}");
    assert_eq!(response["output"][0]["content"][0]["text"], "fixture reply");
}

fn gateway_command(home: &TestDir) -> Command {
    let shared = home.path.join("shared-codex");
    let mut command = Command::new(env!("CARGO_BIN_EXE_prodex"));
    command
        .current_dir(&home.path)
        .env("PRODEX_HOME", home.path.join("prodex"))
        .env("PRODEX_SHARED_CODEX_HOME", &shared)
        .env("CODEX_HOME", shared)
        .env("CLAUDE_CONFIG_DIR", home.path.join("claude"))
        .env("PRODEX_RUNTIME_LOG_DIR", home.path.join("logs"))
        .env("NO_PROXY", "127.0.0.1,::1")
        .env("no_proxy", "127.0.0.1,::1")
        .env_remove("GEMINI_API_KEYS")
        .env_remove("GEMINI_API_KEY")
        .env_remove("GOOGLE_API_KEYS")
        .env_remove("GOOGLE_API_KEY")
        .arg("gateway");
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

fn answer_gemini_request(listener: TcpListener) {
    let deadline = Instant::now() + IO_TIMEOUT;
    let (mut stream, _) = loop {
        match listener.accept() {
            Ok(connection) => break connection,
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                assert!(
                    Instant::now() < deadline,
                    "Gemini fixture received no request"
                );
                thread::sleep(Duration::from_millis(10));
            }
            Err(err) => panic!("Gemini fixture could not accept request: {err}"),
        }
    };
    stream.set_nonblocking(false).unwrap();
    stream.set_read_timeout(Some(IO_TIMEOUT)).unwrap();
    stream.set_write_timeout(Some(IO_TIMEOUT)).unwrap();
    let mut request = BufReader::new(&mut stream);
    let mut line = String::new();
    request.read_line(&mut line).unwrap();
    assert_eq!(line, "POST /v1beta/openai/chat/completions HTTP/1.1\r\n");
    let mut content_length = None;
    let mut has_fixture_key = false;
    loop {
        line.clear();
        assert_ne!(request.read_line(&mut line).unwrap(), 0);
        if line == "\r\n" {
            break;
        }
        let (name, value) = line.split_once(':').unwrap();
        if name.eq_ignore_ascii_case("content-length") {
            content_length = Some(value.trim().parse().unwrap());
        } else if name.eq_ignore_ascii_case("authorization") {
            has_fixture_key = value.trim() == "Bearer fixture-gemini-key";
        }
    }
    assert!(has_fixture_key);
    let mut body = vec![0; content_length.unwrap()];
    request.read_exact(&mut body).unwrap();
    let body: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(body["model"], "gemini-2.5-pro");
    assert_eq!(body["stream"], false);
    assert_eq!(
        body["messages"],
        json!([{"role": "user", "content": "hello from the gateway"}])
    );

    let body = json!({
        "id": "chatcmpl-fixture",
        "object": "chat.completion",
        "model": "gemini-2.5-pro",
        "choices": [{
            "index": 0,
            "message": {"role": "assistant", "content": "fixture reply"},
            "finish_reason": "stop"
        }],
        "usage": {"prompt_tokens": 4, "completion_tokens": 2, "total_tokens": 6}
    })
    .to_string();
    write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
}
