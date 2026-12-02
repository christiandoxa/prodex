use crate::json_scan::{raw, scan_value_with_limit};

const JSON_SPACE: [char; 4] = [' ', '\t', '\n', '\r'];

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(i64)]
pub(super) enum Class {
    Quota = 1,
    Rate,
    Profile,
    Overload,
    Transient,
    PolicyCapacity,
}

// Keep the transport operation and result tags stable for existing Rust callers.
#[derive(Clone, Copy)]
pub(super) enum Mode {
    Http(u16),
    Stream,
    Json(Class),
    Text(Class),
    AuthoritativeQuota,
    Workspace,
    Code(Class),
}

pub(super) type Evidence<'a> = (Class, Option<&'a str>);

pub(super) fn code_class(code: &str) -> Option<Class> {
    const CODES: &[(Class, &[&str])] = &[
        (
            Class::Quota,
            &[
                "insufficient_quota",
                "credit_balance_exhausted",
                "api_key_spend_limit_exceeded",
                "organization_spend_limit_exceeded",
                "project_spend_limit_exceeded",
                "quota_exhausted",
                "quota_exceeded",
                "resource_exhausted",
                "usage_limit_reached",
                "usage_not_included",
                "workspace_member_credits_depleted",
            ],
        ),
        (
            Class::Rate,
            &[
                "rate_limit_exceeded",
                "rate_limit_exceeded_error",
                "slow_down",
            ],
        ),
        (Class::Profile, &["deactivated_workspace"]),
        (Class::Overload, &["server_is_overloaded"]),
    ];
    CODES.iter().find_map(|(class, codes)| {
        codes
            .iter()
            .any(|candidate| code.eq_ignore_ascii_case(candidate))
            .then_some(*class)
    })
}

fn any(text: &str, needles: &[&str]) -> bool {
    needles.iter().any(|needle| text.contains(needle))
}

fn authoritative_quota(text: &str) -> bool {
    any(
        text,
        &[
            "you've hit your usage limit",
            "you have hit your usage limit",
            "you hit your usage limit",
        ],
    )
}

fn usage_text(text: &str) -> bool {
    any(
        text,
        &[
            "you've hit your usage limit",
            "you have hit your usage limit",
            "usage limit has been reached",
        ],
    ) || text.contains("usage limit")
        && any(
            text,
            &["try again at", "request to your admin", "more access now"],
        )
}

fn workspace_text(text: &str) -> bool {
    any(
        text,
        &[
            "workspace_member_credits_depleted",
            "workspace is out of credits",
        ],
    ) || ["out of credits", "workspace owner", "refill"]
        .iter()
        .all(|needle| text.contains(needle))
}

fn overload_text(text: &str) -> bool {
    any(
        text,
        &[
            "selected model is at capacity",
            "backend under high demand",
            "experiencing high demand",
            "server is overloaded",
            "currently overloaded",
        ],
    ) || text.contains("model is at capacity")
        && any(text, &["try a different model", "please try again"])
}

fn nonretryable_429(text: &str) -> bool {
    any(
        &text.to_ascii_lowercase(),
        &[
            "invalid_prompt",
            "bio_policy",
            "cyber_policy",
            "content_policy",
            "invalid_request",
            "context_length_exceeded",
        ],
    )
}

fn transient(status: u16) -> bool {
    matches!(status, 500 | 502 | 503 | 504 | 529)
}

fn match_text(text: &str, mode: Mode) -> Option<Evidence<'_>> {
    if text.is_empty() {
        return None;
    }
    let lower = text.to_ascii_lowercase();
    let class = match mode {
        Mode::Text(Class::Quota)
            if code_class(text) == Some(Class::Quota)
                || usage_text(&lower)
                || workspace_text(&lower) =>
        {
            Class::Quota
        }
        Mode::AuthoritativeQuota if authoritative_quota(&lower) => Class::Quota,
        Mode::Text(Class::Rate) if lower.contains("rate_limit_exceeded") => Class::Rate,
        Mode::Text(Class::Profile) if lower.contains("deactivated_workspace") => Class::Profile,
        Mode::Text(Class::Overload) if overload_text(&lower) => Class::Overload,
        Mode::Workspace if workspace_text(&lower) => Class::Quota,
        Mode::Code(class) if code_class(text) == Some(class) => class,
        _ => return None,
    };
    Some((class, Some(text)))
}

fn scan_json(text: &str, mode: Mode) -> Option<Option<Evidence<'_>>> {
    // Validate the whole input at the original depth limit before accepting a nested signal.
    let tail = scan_value_with_limit::<32>(text.as_bytes(), 0)?;
    if !crate::json_scan::skip_whitespace(tail).is_empty() {
        return None;
    }
    Some(scan_value(text, mode, 0))
}

fn scan_value(text: &str, mode: Mode, depth: usize) -> Option<Evidence<'_>> {
    match text.as_bytes().first()? {
        b'[' => raw::array_entries(text, depth + 1)
            .ok()?
            .filter_map(Result::ok)
            .find_map(|item| scan_value(item, mode, depth + 1)),
        b'{' => scan_object(text, mode, depth),
        _ => None,
    }
}

fn scan_object(text: &str, mode: Mode, depth: usize) -> Option<Evidence<'_>> {
    let mut nested = None;
    let mut messages = [None; 3];
    let mut codes = [false; 4];
    let mut policy_capacity = false;
    for field in raw::object_members(text, depth + 1).ok()? {
        let (key, value) = field.ok()?;
        if depth == 0 && matches!(mode, Mode::Http(503)) && key == r#""error""# {
            policy_capacity =
                raw::last_member(value, "code") == Some(r#""policy_capacity_unavailable""#);
        }
        if let Some(value) = raw::string_body(value) {
            match key {
                r#""code""# | r#""type""# | r#""status""# | r#""reason""# => {
                    if let Some(class) = code_class(value) {
                        codes[class as usize - 1] = true;
                    }
                }
                r#""message""# => messages[0] = Some(value),
                r#""detail""# => messages[1] = Some(value),
                r#""error""# => messages[2] = Some(value),
                _ => {}
            }
        } else if nested.is_none() {
            nested = scan_value(value, mode, depth + 1);
        }
    }
    if policy_capacity {
        return Some((Class::PolicyCapacity, None));
    }
    let [quota, rate, profile, overload] = codes;
    let message = messages.into_iter().flatten().next();
    let lower = message.unwrap_or_default().to_ascii_lowercase();
    let quota_message = || {
        quota
            || messages[2].and_then(code_class) == Some(Class::Quota)
            || usage_text(&lower)
            || workspace_text(&lower)
    };
    let class = match mode {
        Mode::Http(402 | 403) if profile => Class::Profile,
        Mode::Http(402 | 403) | Mode::Json(Class::Quota) if quota_message() => Class::Quota,
        Mode::Http(429) | Mode::Json(Class::Rate) if rate => Class::Rate,
        Mode::Http(429) if quota || authoritative_quota(&lower) => Class::Quota,
        Mode::Http(status) if transient(status) && overload => Class::Overload,
        Mode::Json(Class::Profile) if profile => Class::Profile,
        Mode::Json(Class::Overload) if overload || overload_text(&lower) => Class::Overload,
        Mode::Stream if profile => Class::Profile,
        Mode::Stream if overload => Class::Overload,
        Mode::Stream if quota => Class::Quota,
        Mode::Stream if rate => Class::Rate,
        _ => return nested,
    };
    Some((class, message.filter(|message| !message.is_empty())))
}

pub(super) fn scan_body(body: &str, mode: Mode) -> Option<Evidence<'_>> {
    let text = body.trim_matches(JSON_SPACE);
    if matches!(
        mode,
        Mode::Text(_) | Mode::AuthoritativeQuota | Mode::Workspace | Mode::Code(_)
    ) {
        return match_text(text, mode);
    }
    if text.starts_with(['{', '[']) {
        let record = scan_json(text, mode);
        if let Some(Some(record)) = record {
            return Some(record);
        }
        match mode {
            Mode::Http(429) if !nonretryable_429(text) => return Some((Class::Rate, Some(text))),
            Mode::Http(status) if transient(status) => return Some((Class::Transient, Some(text))),
            _ if record.is_some() => return None,
            _ => {}
        }
    }
    if matches!(mode, Mode::Http(_) | Mode::Stream)
        && let Some(record) = text.lines().find_map(|line| {
            let data = line.trim_matches(JSON_SPACE).strip_prefix("data:")?;
            scan_json(data.trim_start_matches(JSON_SPACE), mode).flatten()
        })
    {
        return Some(record);
    }
    let message = (!text.is_empty()).then_some(text);
    match mode {
        Mode::Http(402 | 403) => match_text(text, Mode::Text(Class::Profile))
            .or_else(|| match_text(text, Mode::Text(Class::Quota))),
        Mode::Http(429) => match_text(text, Mode::AuthoritativeQuota)
            .or_else(|| (!nonretryable_429(text)).then_some((Class::Rate, message))),
        Mode::Http(status) if transient(status) => {
            match_text(text, Mode::Text(Class::Overload)).or(Some((Class::Transient, message)))
        }
        _ => None,
    }
}

pub(super) fn default_message(class: Class, status: u16) -> &'static str {
    match class {
        Class::Quota => "Upstream Codex account quota was exhausted.",
        Class::Rate => "Upstream Codex profile is temporarily rate limited.",
        Class::Profile => "Upstream Codex workspace is deactivated for this profile.",
        Class::Overload => "Upstream Codex backend is currently overloaded.",
        Class::Transient => match status {
            500 => "Upstream Codex backend is currently experiencing high demand.",
            502 => "Upstream Codex backend returned transient HTTP 502.",
            503 => "Upstream Codex backend returned transient HTTP 503.",
            504 => "Upstream Codex backend returned transient HTTP 504.",
            _ => "Upstream Codex backend returned transient HTTP 529.",
        },
        Class::PolicyCapacity => "",
    }
}
