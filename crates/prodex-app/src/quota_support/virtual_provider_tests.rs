use super::{
    deepseek_base_url, deepseek_quota_from_balance, local_models_quota,
    openai_compatible_models_url,
};
use crate::quota_support::{ExternalQuotaDetail, ExternalQuotaInfo};

#[test]
fn deepseek_quota_preserves_ordered_balances_and_string_defaults() {
    let value = serde_json::json!({"is_available":true, "balance_infos":[
        {"currency":"USD", "total_balance":"12.500", "granted_balance":"2.5", "topped_up_balance":"10.000"},
        null,
        {"currency":"雪\0🧭", "total_balance":7, "granted_balance":false, "topped_up_balance":"quote\""},
        {"currency":"", "total_balance":"", "granted_balance":"", "topped_up_balance":""}
    ]});
    let expected = ExternalQuotaInfo {
        provider: "DeepSeek".into(),
        account: None,
        plan: Some("api-key".into()),
        status: "Ready".into(),
        main: "USD 12.500 | balance - | 雪\0🧭 - | \u{20}".into(),
        reset: None,
        available: Some(true),
        details: [
            ("USD balance", "total 12.500; granted 2.5; topped up 10.000"),
            ("balance balance", "total -; granted -; topped up -"),
            ("雪\0🧭 balance", "total -; granted -; topped up quote\""),
            (" balance", "total ; granted ; topped up "),
        ]
        .into_iter()
        .map(|(label, value)| ExternalQuotaDetail {
            label: label.into(),
            value: value.into(),
        })
        .collect(),
    };
    assert_eq!(deepseek_quota_from_balance(&value).unwrap(), expected);
    let blocked = ExternalQuotaInfo {
        provider: "DeepSeek".into(),
        account: None,
        plan: Some("api-key".into()),
        status: "Blocked".into(),
        main: "balance unavailable".into(),
        reset: None,
        available: Some(false),
        details: vec![],
    };
    for value in [
        serde_json::Value::Null,
        serde_json::json!({}),
        serde_json::json!({"balance_infos":{}}),
        serde_json::json!({"is_available":1}),
        serde_json::json!({"is_available":"true"}),
        serde_json::json!({"is_available":false,"balance_infos":[]}),
    ] {
        assert_eq!(deepseek_quota_from_balance(&value).unwrap(), blocked);
    }
}

#[test]
fn local_models_quota_preserves_count_presence_and_host_metadata() {
    for (value, main) in [
        (serde_json::json!({"data":[]}), "0 model(s)"),
        (
            serde_json::json!({"data":[null,{},"same","same"]}),
            "4 model(s)",
        ),
        (serde_json::Value::Null, "models endpoint reachable"),
        (serde_json::json!({"data":{}}), "models endpoint reachable"),
    ] {
        let expected = ExternalQuotaInfo {
            provider: "Local OpenAI-compatible".into(),
            account: Some("http://example.com/".into()),
            plan: Some("local".into()),
            status: "Reachable".into(),
            main: main.into(),
            reset: None,
            available: Some(true),
            details: vec![ExternalQuotaDetail {
                label: "Models URL".into(),
                value: "http://example.com/v1/models".into(),
            }],
        };
        assert_eq!(
            local_models_quota(
                &value,
                "http://example.com/",
                "http://example.com/v1/models".into(),
            )
            .unwrap(),
            expected
        );
    }
}

#[test]
fn deepseek_quota_rejects_responses_over_the_json_value_limit() {
    use serde_json::Value;
    let balances = Value::Array(vec![Value::Null; crate::json_boundary::APP_JSON_MAX_NODES]);
    let value = Value::Object(
        [("balance_infos".to_owned(), balances)]
            .into_iter()
            .collect(),
    );
    assert_eq!(
        deepseek_quota_from_balance(&value).unwrap_err().to_string(),
        "external quota JSON contains too many values"
    );
}

#[test]
fn virtual_provider_base_urls_reject_credentials_and_query_data_without_echoing_them() {
    for base_url in [
        "https://user:quota-secret@example.com/v1",
        "https://example.com/v1?token=quota-secret",
        "https://example.com/v1#quota-secret",
    ] {
        for error in [
            deepseek_base_url(Some(base_url)).unwrap_err().to_string(),
            openai_compatible_models_url(base_url)
                .unwrap_err()
                .to_string(),
        ] {
            assert!(!error.contains("quota-secret"), "{error}");
        }
    }
}
