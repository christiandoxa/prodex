use crate::json_boundary::{APP_JSON_MAX_BYTES, validate_app_json_value};
use anyhow::{Context, Result, bail};
use serde_json::Value;
use std::collections::HashSet;
use std::io::{BufRead, Read, Write};

const MAX_SEEN_CURSORS: usize = 65_536;
const MAX_SEEN_CURSOR_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum ThreadIndexScope {
    Full,
    Latest,
}

#[derive(serde::Serialize)]
struct AppServerRequest<Params> {
    id: i64,
    method: &'static str,
    params: Params,
}

#[derive(serde::Serialize)]
#[serde(rename_all = "camelCase")]
struct ThreadListParams<'a> {
    archived: bool,
    cursor: Option<&'a str>,
    limit: u32,
    model_providers: [&'static str; 0],
    sort_key: &'static str,
    source_kinds: [&'static str; 0],
    use_state_db_only: bool,
}

pub(super) fn reconcile_protocol(
    reader: &mut impl BufRead,
    writer: &mut impl Write,
    scope: ThreadIndexScope,
) -> Result<()> {
    let mut request_id = 1_i64;
    let client_version = env!("CARGO_PKG_VERSION");
    if client_version.is_empty() || client_version.len() > 256 {
        bail!("thread index reconciliation client version exceeds its allowed size");
    }
    let initialize = AppServerRequest {
        id: request_id,
        method: "initialize",
        params: serde_json::json!({
            "clientInfo": {
                "name": "prodex-thread-index-reconciliation",
                "version": client_version,
            },
        }),
    };
    write_app_server_request(writer, &initialize)?;
    read_app_server_response(reader, request_id)?;
    write_app_server_message(writer, br#"{"method":"initialized"}"#)?;

    let (archives, limit) = match scope {
        ThreadIndexScope::Full => ([false, true].as_slice(), 100),
        ThreadIndexScope::Latest => ([false].as_slice(), 1),
    };
    for &archived in archives {
        let mut cursor: Option<String> = None;
        let mut seen_cursors = HashSet::new();
        let mut seen_cursor_bytes = 0;
        loop {
            request_id = request_id
                .checked_add(1)
                .context("thread index reconciliation request id overflow")?;
            let request = AppServerRequest {
                id: request_id,
                method: "thread/list",
                params: ThreadListParams {
                    archived,
                    cursor: cursor.as_deref(),
                    limit,
                    model_providers: [],
                    sort_key: "updated_at",
                    source_kinds: [],
                    use_state_db_only: false,
                },
            };
            write_app_server_request(writer, &request)?;
            if let Some(previous) = cursor.take() {
                seen_cursors.insert(previous);
            }
            let mut result = read_app_server_response(reader, request_id)?;
            let next = match result.get_mut("nextCursor").map(Value::take) {
                None | Some(Value::Null) => break,
                Some(Value::String(next)) => next,
                Some(_) => bail!("Codex app-server returned an invalid thread list cursor"),
            };
            if scope == ThreadIndexScope::Latest {
                break;
            }
            if seen_cursors.contains(&next) {
                bail!("Codex app-server repeated a thread list cursor");
            }
            if seen_cursors.len() >= MAX_SEEN_CURSORS
                || next.len() > MAX_SEEN_CURSOR_BYTES - seen_cursor_bytes
            {
                bail!("thread index reconciliation exceeded its cursor history limit");
            }
            seen_cursor_bytes += next.len();
            cursor = Some(next);
        }
    }
    Ok(())
}

fn read_app_server_response(reader: &mut impl BufRead, request_id: i64) -> Result<Value> {
    let mut line = Vec::new();
    loop {
        line.clear();
        if reader
            .take(APP_JSON_MAX_BYTES as u64 + 1)
            .read_until(b'\n', &mut line)?
            == 0
        {
            bail!("Codex app-server stopped during thread index reconciliation");
        }
        if line.len() > APP_JSON_MAX_BYTES {
            bail!("thread index reconciliation JSON input exceeded its size limit");
        }
        let mut message: Value = serde_json::from_slice(&line)
            .context("Codex app-server returned invalid JSON during thread index reconciliation")?;
        validate_app_json_value(&message)?;
        if message.get("id").and_then(Value::as_i64) != Some(request_id) {
            continue;
        }
        if let Some(error) = message.get("error") {
            let detail = error
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("unknown app-server error");
            bail!("Codex thread index reconciliation failed: {detail}");
        }
        return message
            .get_mut("result")
            .map(Value::take)
            .context("Codex app-server response is missing its result");
    }
}

fn write_app_server_request(
    writer: &mut impl Write,
    request: &AppServerRequest<impl serde::Serialize>,
) -> Result<()> {
    let bytes = serde_json::to_vec(request).context("failed to encode app-server request")?;
    write_app_server_message(writer, &bytes)
}

fn write_app_server_message(writer: &mut impl Write, message: &[u8]) -> Result<()> {
    writer.write_all(message)?;
    writer.write_all(b"\n")?;
    writer.flush().context("failed to send app-server request")
}
