use std::borrow::Cow;
use std::ffi::{OsStr, OsString};

const REDACTED: &str = "<redacted>";
pub fn redaction_text_snippet(text: &str, max_chars: usize) -> String {
    prodex_mojo_core::redaction::redaction_text_snippet(text, max_chars)
        .expect("compiled Mojo redaction diagnostic snippet returned invalid output")
}

pub fn redaction_redacted_body_snippet(body: &[u8], max_chars: usize) -> String {
    let redacted = match serde_json::from_slice::<serde_json::Value>(body) {
        Ok(mut value) => {
            redaction_redact_json_value(&mut value);
            serde_json::to_string(&value).unwrap_or_else(|_| {
                redaction_redact_secret_like_text(&String::from_utf8_lossy(body))
            })
        }
        Err(_) => redaction_redact_secret_like_text(&String::from_utf8_lossy(body)),
    };
    redaction_text_snippet(&redacted, max_chars)
}

pub fn redaction_redacted_cli_args(args: &[OsString]) -> Vec<String> {
    let mut redact_next = false;
    let mut redacted = Vec::with_capacity(args.len());

    for arg in args {
        if redact_next {
            redacted.push(REDACTED.to_string());
            redact_next = false;
            continue;
        }

        let text = arg.to_string_lossy();
        let sensitive_flag_without_value =
            prodex_mojo_core::redaction::redaction_cli_redact_next(&text)
                .expect("compiled Mojo redaction CLI flag policy returned invalid output");
        if sensitive_flag_without_value {
            redacted.push(redaction_display_os(arg));
            redact_next = true;
            continue;
        }

        let redacted_text = redaction_redact_secret_like_text(&text);
        if redacted_text != text {
            redacted.push(redacted_text);
        } else {
            redacted.push(redaction_display_os(arg));
        }
    }

    redacted
}

pub fn redaction_redacted_env_value(key: &OsStr, value: &OsStr) -> String {
    if redaction_key_looks_sensitive(&key.to_string_lossy()) {
        return REDACTED.to_string();
    }

    let text = value.to_string_lossy();
    let redacted = redaction_redact_secret_like_text(&text);
    if redacted != text {
        redacted
    } else {
        redaction_display_os(value)
    }
}

pub fn redaction_display_os(value: &OsStr) -> String {
    redaction_display_text(&value.to_string_lossy())
}

pub fn redaction_key_looks_sensitive(name: &str) -> bool {
    redaction_sensitive_key_kind(name).is_some()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SensitiveKeyKind {
    PrivateKey,
    ApiKey,
    AccessToken,
    Password,
}

/// Classifies sensitive field names using ASCII letters and digits, ignoring punctuation.
pub fn redaction_sensitive_key_kind(name: &str) -> Option<SensitiveKeyKind> {
    let normalized = if name
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
    {
        Cow::Borrowed(name)
    } else {
        Cow::Owned(
            name.bytes()
                .filter(u8::is_ascii_alphanumeric)
                .map(|byte| char::from(byte.to_ascii_lowercase()))
                .collect(),
        )
    };
    let key = normalized.as_ref();
    if key.contains("privatekey") {
        return Some(SensitiveKeyKind::PrivateKey);
    }
    if key.contains("apikey") {
        return Some(SensitiveKeyKind::ApiKey);
    }
    if key == "authorization" || key.ends_with("token") {
        return Some(SensitiveKeyKind::AccessToken);
    }
    if matches!(
        key,
        "authkey"
            | "email"
            | "githublogin"
            | "profilearn"
            | "profilenameupstream"
            | "starturl"
            | "accountid"
            | "chatgptaccountid"
            | "proxyauthorization"
    ) || ["secret", "password", "cookie", "credential"]
        .into_iter()
        .any(|fragment| key.contains(fragment))
    {
        return Some(if key.contains("token") {
            SensitiveKeyKind::AccessToken
        } else {
            SensitiveKeyKind::Password
        });
    }
    None
}

fn redaction_redact_json_value(value: &mut serde_json::Value) {
    match value {
        serde_json::Value::Object(map) => {
            for (key, value) in map.iter_mut() {
                if redaction_key_looks_sensitive(key) {
                    *value = serde_json::Value::String(REDACTED.to_string());
                } else {
                    redaction_redact_json_value(value);
                }
            }
        }
        serde_json::Value::Array(values) => {
            for value in values {
                redaction_redact_json_value(value);
            }
        }
        serde_json::Value::String(value) => {
            *value = redaction_redact_gateway_text(value);
        }
        _ => {}
    }
}

pub fn redaction_redact_json(value: &mut serde_json::Value) {
    redaction_redact_json_value(value);
}

pub fn redaction_redact_secret_like_text(value: &str) -> String {
    prodex_mojo_core::redaction::redact_secret_like_text(value)
        .unwrap_or_else(|_| REDACTED.to_string())
}

fn redaction_redact_gateway_text(value: &str) -> String {
    prodex_mojo_core::redaction::redact_gateway_text(value).unwrap_or_else(|_| REDACTED.to_string())
}

fn redaction_display_text(value: &str) -> String {
    match prodex_mojo_core::redaction::redaction_display_text_mode(value)
        .expect("compiled Mojo redaction CLI display policy returned invalid output")
    {
        prodex_mojo_core::redaction::RedactionDisplayTextMode::Empty => "''".to_string(),
        prodex_mojo_core::redaction::RedactionDisplayTextMode::Unquoted => value.to_string(),
        prodex_mojo_core::redaction::RedactionDisplayTextMode::DebugQuoted => format!("{value:?}"),
    }
}

#[cfg(test)]
#[path = "../tests/src/lib.rs"]
mod tests;
