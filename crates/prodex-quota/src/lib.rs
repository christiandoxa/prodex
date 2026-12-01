mod auth;
mod capacity;
mod models;
mod mojo;
mod render;

pub use self::auth::*;
pub use self::models::*;
pub use self::render::*;

fn quota_identifier_bytes(raw: &str) -> impl Iterator<Item = u8> + '_ {
    raw.trim()
        .bytes()
        .filter(|byte| !matches!(byte, b' ' | b'-' | b'_'))
        .map(|byte| byte.to_ascii_lowercase())
}

pub fn usage_url(base_url: &str) -> String {
    quota_endpoint_url(base_url, "usage")
}

pub fn rate_limit_reset_credits_url(base_url: &str) -> String {
    quota_endpoint_url(base_url, "rate-limit-reset-credits")
}

fn quota_endpoint_url(base_url: &str, resource: &str) -> String {
    let base_url = base_url.trim_end_matches('/');
    if base_url.contains("/backend-api") {
        format!("{base_url}/wham/{resource}")
    } else {
        format!("{base_url}/api/codex/{resource}")
    }
}

pub fn format_response_body(body: &[u8]) -> String {
    if body.is_empty() {
        return String::new();
    }

    if let Ok(value) = serde_json::from_slice::<serde_json::Value>(body) {
        return serde_json::to_string_pretty(&value)
            .unwrap_or_else(|_| String::from_utf8_lossy(body).trim().to_string());
    }

    String::from_utf8_lossy(body).trim().to_string()
}

#[cfg(test)]
#[path = "../tests/src/lib.rs"]
mod tests;
