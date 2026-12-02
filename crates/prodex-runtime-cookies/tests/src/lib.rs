use super::*;

#[test]
fn guardian_parent_cookie_survives_another_handshake() {
    use tungstenite::http::{HeaderMap, HeaderValue, header::SET_COOKIE};
    let endpoint = format!(
        "wss://{}/backend-api/codex/responses",
        super::routing_pin::CHATGPT_HOST
    );
    let url = endpoint.as_str();
    let mut headers = HeaderMap::new();
    headers.append(
        SET_COOKIE,
        HeaderValue::from_static("__oailb=parent; Path=/; Secure"),
    );
    let pin = RuntimeProxyRoutingPin::from_handshake(url, &headers).expect("parent pin");
    let jar = RuntimeProxyCookieJar::new();
    capture(
        &jar,
        "alpha",
        super::routing_pin::CHATGPT_HOST,
        "/backend-api/codex/responses",
        &["__oailb=other; Path=/; Secure"],
    );
    assert_eq!(pin.cookie_header(url).as_deref(), Some("__oailb=parent"));
    assert_eq!(
        merged(
            &jar,
            "alpha",
            &format!(
                "https://{}/backend-api/codex/responses",
                super::routing_pin::CHATGPT_HOST
            ),
            &[]
        )
        .as_deref(),
        Some("__oailb=other")
    );
}

#[test]
fn guardian_pin_rejects_wrong_scope_and_ambiguous_cookies() {
    use tungstenite::http::{HeaderMap, HeaderValue, header::SET_COOKIE};
    let endpoint = format!(
        "wss://{}/backend-api/codex/responses",
        super::routing_pin::CHATGPT_HOST
    );
    let url = endpoint.as_str();
    let mut headers = HeaderMap::new();
    headers.append(
        SET_COOKIE,
        HeaderValue::from_str(&format!(
            "__oailb=pin; Domain={}; Path=/; Secure",
            super::routing_pin::CHATGPT_HOST
        ))
        .unwrap(),
    );
    let pin = RuntimeProxyRoutingPin::from_handshake(url, &headers).expect("valid pin");
    assert_eq!(
        pin.merge_cookie_header(url, Some("other=kept; __oailb=old; __cflb=old"))
            .as_deref(),
        Some("other=kept; __oailb=pin")
    );
    for other in [
        format!(
            "ws://{}/backend-api/codex/responses",
            super::routing_pin::CHATGPT_HOST
        ),
        format!("wss://{}/other", super::routing_pin::CHATGPT_HOST),
        format!(
            "wss://{}:444/backend-api/codex/responses",
            super::routing_pin::CHATGPT_HOST
        ),
        format!(
            "wss://other.{}/backend-api/codex/responses",
            super::routing_pin::CHATGPT_HOST
        ),
        "wss://example.com/backend-api/codex/responses".to_owned(),
    ] {
        assert!(pin.cookie_header(&other).is_none(), "{other}");
    }
    headers.append(
        SET_COOKIE,
        HeaderValue::from_static("__oailb=ambiguous; Path=/; Secure"),
    );
    assert!(RuntimeProxyRoutingPin::from_handshake(url, &headers).is_none());
    headers.clear();
    headers.append(
        SET_COOKIE,
        HeaderValue::from_static("__oailb=wrong-domain; Domain=example.com; Path=/; Secure"),
    );
    assert!(RuntimeProxyRoutingPin::from_handshake(url, &headers).is_none());
    headers.clear();
    headers.append(
        SET_COOKIE,
        HeaderValue::from_static("__oailb=expired; Max-Age=0; Path=/; Secure"),
    );
    assert!(RuntimeProxyRoutingPin::from_handshake(url, &headers).is_none());
}

#[test]
fn guardian_registry_is_scoped_by_runtime_and_profile() {
    use std::sync::Arc;
    use tungstenite::http::{HeaderMap, HeaderValue, header::SET_COOKIE};
    let mut headers = HeaderMap::new();
    headers.insert(
        SET_COOKIE,
        HeaderValue::from_static("__oailb=synthetic; Secure; Path=/"),
    );
    let pin = Arc::new(
        RuntimeProxyRoutingPin::from_handshake(
            &format!(
                "wss://{}/backend-api/codex/responses",
                super::routing_pin::CHATGPT_HOST
            ),
            &headers,
        )
        .expect("pin"),
    );
    remember_runtime_guardian_pins(
        "guardian-test-runtime",
        "alpha",
        &["response-test".into()],
        Some(&pin),
    );
    assert!(Arc::ptr_eq(
        &pin,
        &runtime_guardian_pin("guardian-test-runtime", "alpha", "response-test")
            .expect("matching pin")
    ));
    assert!(runtime_guardian_pin("guardian-test-runtime", "beta", "response-test").is_none());
    assert!(runtime_guardian_pin("other-runtime", "alpha", "response-test").is_none());
    remember_runtime_guardian_pins(
        "guardian-test-runtime",
        "alpha",
        &["response-test".into()],
        None,
    );
    assert!(runtime_guardian_pin("guardian-test-runtime", "alpha", "response-test").is_none());
}

#[test]
fn guardian_accepts_upstream_sized_routing_cookie_only() {
    use tungstenite::http::{HeaderMap, HeaderValue, header::SET_COOKIE};
    let endpoint = format!(
        "wss://{}/backend-api/codex/responses",
        super::routing_pin::CHATGPT_HOST
    );
    let url = endpoint.as_str();
    let value = "a".repeat(6000);
    let mut headers = HeaderMap::new();
    headers.insert(
        SET_COOKIE,
        HeaderValue::from_str(&format!("__oailb={value}; Path=/; Secure")).unwrap(),
    );
    let pin = RuntimeProxyRoutingPin::from_handshake(url, &headers).expect("upstream-sized cookie");
    assert_eq!(pin.cookie_header(url), Some(format!("__oailb={value}")));
    let jar = RuntimeProxyCookieJar::new();
    capture(
        &jar,
        "alpha",
        "example.com",
        "/",
        &[&format!("unrelated={value}; Path=/; Secure")],
    );
    assert_eq!(merged(&jar, "alpha", "https://example.com/", &[]), None);
}

fn capture(jar: &RuntimeProxyCookieJar, profile: &str, host: &str, path: &str, headers: &[&str]) {
    jar.capture_set_cookie_headers("", profile, host, path, true, headers.iter().copied());
}

fn merged(
    jar: &RuntimeProxyCookieJar,
    profile: &str,
    url: &str,
    headers: &[(String, String)],
) -> Option<String> {
    jar.merged_cookie_header_for_reqwest_in_namespace("", profile, url, headers)
}

#[test]
fn cookie_jar_replays_profile_and_host_scoped_cookie() {
    let jar = RuntimeProxyCookieJar::new();
    capture(
        &jar,
        "alpha",
        "chatgpt.com",
        "/backend-api/conversation",
        &["cf_clearance=token; Path=/backend-api; Secure; HttpOnly"],
    );

    assert_eq!(
        merged(
            &jar,
            "alpha",
            "https://chatgpt.com/backend-api/responses",
            &[],
        )
        .as_deref(),
        Some("cf_clearance=token")
    );
    assert_eq!(
        merged(
            &jar,
            "beta",
            "https://chatgpt.com/backend-api/responses",
            &[],
        ),
        None
    );
    assert_eq!(
        merged(
            &jar,
            "alpha",
            "https://api.openai.com/backend-api/responses",
            &[],
        ),
        None
    );
}

#[test]
fn cookie_jar_rejects_secure_cookie_from_insecure_origin() {
    let jar = RuntimeProxyCookieJar::new();
    jar.capture_set_cookie_headers(
        "",
        "alpha",
        "chatgpt.com",
        "/backend-api/responses",
        false,
        ["cf_clearance=token; Path=/; Secure"],
    );

    assert_eq!(
        merged(
            &jar,
            "alpha",
            "https://chatgpt.com/backend-api/responses",
            &[],
        ),
        None
    );
}

#[test]
fn cookie_policy_is_case_insensitive_through_kernel() {
    let jar = RuntimeProxyCookieJar::new();
    jar.capture_set_cookie_headers(
        "",
        "alpha",
        "chatgpt.com",
        "/backend-api/responses",
        true,
        [
            "case_cookie=live; pAtH=/backend-api; sEcUrE; eXpIrEs=Tue, 01 Jan 2030 00:00:00 GMT",
            "deleted=gone; mAx-aGe=0; pAtH=/backend-api",
        ],
    );

    assert_eq!(
        merged(
            &jar,
            "alpha",
            "https://chatgpt.com/backend-api/responses",
            &[("cOoKiE".to_string(), "caller=one".to_string())],
        )
        .as_deref(),
        Some("caller=one; case_cookie=live")
    );
}

#[test]
fn cookie_jar_gives_max_age_precedence_over_expires_in_any_order() {
    let jar = RuntimeProxyCookieJar::new();
    capture(
        &jar,
        "alpha",
        "chatgpt.com",
        "/",
        &[
            "max_age_last=gone; Expires=Tue, 01 Jan 2030 00:00:00 GMT; Max-Age=0; Path=/",
            "max_age_first=live; Max-Age=3600; Expires=Thu, 01 Jan 1970 00:00:00 GMT; Path=/",
        ],
    );

    assert_eq!(
        merged(&jar, "alpha", "https://chatgpt.com/", &[]).as_deref(),
        Some("max_age_first=live")
    );
}

#[test]
fn cookie_jar_ignores_invalid_leading_plus_max_age() {
    let jar = RuntimeProxyCookieJar::new();
    capture(
        &jar,
        "alpha",
        "chatgpt.com",
        "/",
        &["plus=live; Max-Age=+0; Expires=Tue, 01 Jan 2030 00:00:00 GMT; Path=/"],
    );

    assert_eq!(
        merged(&jar, "alpha", "https://chatgpt.com/", &[]).as_deref(),
        Some("plus=live")
    );
}

#[test]
fn cookie_jar_treats_pre_epoch_expires_as_expired() {
    let jar = RuntimeProxyCookieJar::new();
    capture(
        &jar,
        "alpha",
        "chatgpt.com",
        "/",
        &["expired=token; Expires=Wed, 31 Dec 1969 23:59:59 GMT; Path=/"],
    );

    assert_eq!(merged(&jar, "alpha", "https://chatgpt.com/", &[]), None);
}

#[test]
fn cookie_jar_uses_last_valid_expires_attribute() {
    let jar = RuntimeProxyCookieJar::new();
    capture(
        &jar,
        "alpha",
        "chatgpt.com",
        "/",
        &[
            "restored=live; Expires=Wed, 31 Dec 1969 23:59:59 GMT; Expires=Tue, 01 Jan 2030 00:00:00 GMT; Path=/",
            "deleted=gone; Expires=Tue, 01 Jan 2030 00:00:00 GMT; Expires=Wed, 31 Dec 1969 23:59:59 GMT; Path=/",
        ],
    );

    assert_eq!(
        merged(&jar, "alpha", "https://chatgpt.com/", &[]).as_deref(),
        Some("restored=live")
    );
}

#[test]
fn cookie_jar_merges_caller_cookie_without_duplicate_name() {
    let jar = RuntimeProxyCookieJar::new();
    capture(
        &jar,
        "alpha",
        "chatgpt.com",
        "/backend-api/responses",
        &["cf_clearance=relayed; Path=/", "__cf_bm=bm; Path=/"],
    );

    assert_eq!(
        merged(
            &jar,
            "alpha",
            "https://chatgpt.com/backend-api/responses",
            &[(
                "Cookie".to_string(),
                "cf_clearance=caller; session=local".to_string(),
            )],
        )
        .as_deref(),
        Some("cf_clearance=caller; session=local; __cf_bm=bm")
    );
}

#[test]
fn cookie_jar_preserves_multiple_caller_cookie_fields_without_comma_joining() {
    let jar = RuntimeProxyCookieJar::new();
    capture(
        &jar,
        "alpha",
        "chatgpt.com",
        "/backend-api/responses",
        &["relayed=three; Path=/"],
    );

    let header = merged(
        &jar,
        "alpha",
        "https://chatgpt.com/backend-api/responses",
        &[
            ("Cookie".to_string(), "first=one".to_string()),
            ("cookie".to_string(), "second=two".to_string()),
        ],
    )
    .expect("caller and relayed cookies should be merged");

    assert_eq!(header, "first=one; second=two; relayed=three");
    assert!(!header.contains(','));
}

#[test]
fn cookie_jar_deletes_expired_cookie() {
    let jar = RuntimeProxyCookieJar::new();
    capture(
        &jar,
        "alpha",
        "chatgpt.com",
        "/",
        &["cf_clearance=token; Path=/"],
    );
    capture(
        &jar,
        "alpha",
        "chatgpt.com",
        "/",
        &["cf_clearance=gone; Max-Age=0; Path=/"],
    );

    assert_eq!(
        merged(
            &jar,
            "alpha",
            "https://chatgpt.com/backend-api/responses",
            &[]
        ),
        None
    );
}

#[test]
fn cookie_jar_keeps_same_name_on_distinct_paths_and_deletes_only_one_path() {
    let jar = RuntimeProxyCookieJar::new();
    capture(
        &jar,
        "alpha",
        "chatgpt.com",
        "/api/login",
        &["sid=root; Path=/", "sid=api; Path=/api"],
    );

    assert_eq!(
        merged(&jar, "alpha", "https://chatgpt.com/api/responses", &[]).as_deref(),
        Some("sid=api; sid=root")
    );
    assert_eq!(
        merged(&jar, "alpha", "https://chatgpt.com/other", &[]).as_deref(),
        Some("sid=root")
    );

    capture(
        &jar,
        "alpha",
        "chatgpt.com",
        "/api/login",
        &["sid=gone; Path=/api; Max-Age=0"],
    );
    assert_eq!(
        merged(&jar, "alpha", "https://chatgpt.com/api/responses", &[]).as_deref(),
        Some("sid=root")
    );
}

#[test]
fn cookie_jar_orders_relayed_paths_and_names_after_caller_cookies() {
    let jar = RuntimeProxyCookieJar::new();
    capture(
        &jar,
        "alpha",
        "example.com",
        "/api/responses",
        &[
            "z=deep; Path=/api",
            "a=root; Path=/",
            "sid=root; Path=/",
            "sid=deep; Path=/api",
            "a=deep; Path=/api",
            "secure=hidden; Path=/api; Secure",
            "other=hidden; Path=/elsewhere",
        ],
    );
    assert_eq!(
        merged(&jar, "alpha", "http://example.com/api/responses", &[]).as_deref(),
        Some("a=deep; sid=deep; z=deep; a=root; sid=root")
    );
    assert_eq!(
        jar.merged_cookie_header_for_websocket_in_namespace(
            "",
            "alpha",
            "wss://example.com/api/responses",
            &[("Cookie".to_string(), "sid=caller".to_string())],
        )
        .as_deref(),
        Some("sid=caller; a=deep; secure=hidden; z=deep; a=root")
    );
}

#[test]
fn cookie_jar_debug_redacts_cookie_values() {
    let jar = RuntimeProxyCookieJar::new();
    capture(
        &jar,
        "alpha",
        "chatgpt.com",
        "/",
        &["session=synthetic-cookie-value; Path=/"],
    );

    let debug = format!("{jar:?}");
    assert!(debug.contains("RuntimeProxyCookieJar"), "{debug}");
    assert!(debug.contains("RuntimeProxyCookieEntry"), "{debug}");
    assert!(debug.contains("<redacted>"), "{debug}");
    assert!(!debug.contains("synthetic-cookie-value"), "{debug}");
}

#[test]
fn cookie_jar_prunes_oldest_host_cookie_through_kernel_policy() {
    let jar = RuntimeProxyCookieJar::new();
    let headers = (0..33)
        .map(|index| format!("cookie{index:02}=value; Path=/"))
        .collect::<Vec<_>>();
    jar.capture_set_cookie_headers(
        "",
        "alpha",
        "chatgpt.com",
        "/",
        true,
        headers.iter().map(String::as_str),
    );

    let merged = merged(&jar, "alpha", "https://chatgpt.com/", &[])
        .expect("cookie jar should retain the host after pruning");
    assert!(!merged.contains("cookie00=value"), "{merged}");
    assert!(merged.contains("cookie32=value"), "{merged}");
}

#[test]
fn cookie_jar_prunes_globally_oldest_host_and_keeps_first_tie_break() {
    for tied in [false, true] {
        let mut jar = RuntimeProxyCookieJar::default();
        let entries = jar.entries.get_mut().expect("isolated jar lock");
        for index in 0..=RUNTIME_PROXY_COOKIE_MAX_HOSTS {
            let host = format!("host{index:03}.chatgpt.com");
            let cookie = RuntimeProxyCookieEntry {
                name: "probe".to_string(),
                value: "synthetic".to_string(),
                path: "/".to_string(),
                secure: true,
                expires_at: None,
                updated_at: UNIX_EPOCH + Duration::from_secs(if tied { 1 } else { index as u64 }),
            };
            entries.insert(
                RuntimeProxyCookieKey {
                    namespace: "".to_string(),
                    profile_name: "alpha".to_string(),
                    host,
                },
                BTreeMap::from([(
                    RuntimeProxyCookieIdentity {
                        name: "probe".to_string(),
                        path: "/".to_string(),
                    },
                    cookie,
                )]),
            );
        }
        runtime_proxy_cookie_prune_global_locked(entries);
        assert_eq!(entries.len(), RUNTIME_PROXY_COOKIE_MAX_HOSTS);
        assert!(!entries.keys().any(|key| key.host == "host000.chatgpt.com"));
        assert!(entries.keys().any(
            |key| key.host == format!("host{:03}.chatgpt.com", RUNTIME_PROXY_COOKIE_MAX_HOSTS)
        ));
    }
}
