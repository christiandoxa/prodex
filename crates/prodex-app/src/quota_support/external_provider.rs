use super::{
    ExternalQuotaDetail, ExternalQuotaInfo, ProfileProvider, build_upstream_blocking_http_client,
    first_line_of_error, format_response_body, quota_error_message,
    refresh_claude_oauth_secret_if_needed,
};
use crate::{
    KIRO_MODEL_CATALOG_FILE, parse_kiro_model_catalog_text, read_kiro_auth_secret,
    read_provider_model_catalog_text,
};
use crate::{RUNTIME_PROXY_BUFFERED_RESPONSE_MAX_BYTES, read_blocking_response_body_with_limit};
use anyhow::{Context, Result, bail};
use codex_config::codex_non_openai_model_provider;
use prodex_kernel::rich::ascii_casefold_equal_exact;
use prodex_kernel::super_provider_config::{
    RuntimeModelProviderClass, runtime_model_provider_class,
};
use serde_json::Value;
use std::env;
use std::path::Path;
use std::process::Command;

pub(super) fn fetch_agy_quota_info(account: Option<&str>) -> Result<ExternalQuotaInfo> {
    let mut command = Command::new("agy");
    command.args(["auth", "quota", "--format=json", "--detail"]);
    if account.is_none() {
        command.arg("--all-accounts");
    }

    let output = crate::command_probe_output(&mut command, "agy quota command")
        .context("failed to execute 'agy' CLI. Ensure it is installed and in your PATH.")?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        bail!("agy quota command failed: {}", stderr.trim());
    }

    let value: serde_json::Value =
        serde_json::from_slice(&output.stdout).context("failed to parse agy quota JSON output")?;

    parse_agy_quota_json(value, account)
}

pub(super) fn fetch_kiro_quota_info(codex_home: &Path) -> Result<ExternalQuotaInfo> {
    let secret = read_kiro_auth_secret(codex_home)?;
    let catalog_path = codex_home.join(KIRO_MODEL_CATALOG_FILE);
    let model_count = match read_provider_model_catalog_text(&catalog_path)? {
        Some(text) => Some(
            parse_kiro_model_catalog_text(&text)
                .context("failed to parse Kiro model catalog")?
                .len(),
        ),
        None => None,
    };
    let account = secret
        .email
        .clone()
        .or_else(|| secret.profile_name.clone())
        .or_else(|| secret.profile_arn.clone());
    let mut details = vec![ExternalQuotaDetail {
        label: "Auth method".to_string(),
        value: secret.auth_kind.clone(),
    }];
    for (label, value) in [("Profile", secret.profile_name), ("Region", secret.region)] {
        if let Some(value) = value.filter(|value| !value.trim().is_empty()) {
            details.push(ExternalQuotaDetail {
                label: label.to_string(),
                value,
            });
        }
    }
    details.push(ExternalQuotaDetail {
        label: "Models".to_string(),
        value: model_count
            .map(|count| count.to_string())
            .unwrap_or_else(|| "catalog unavailable".to_string()),
    });

    Ok(ExternalQuotaInfo {
        provider: "Kiro CLI".to_string(),
        account,
        plan: Some(secret.auth_kind),
        status: "Ready (imported)".to_string(),
        main: model_count.map_or_else(
            || "credential snapshot available".to_string(),
            |count| format!("{count} imported models"),
        ),
        reset: None,
        available: Some(true),
        details,
    })
}

pub(super) fn validate_quota_json_size(value: &Value) -> Result<()> {
    fn count(value: &Value, remaining: &mut usize) -> Option<()> {
        *remaining = remaining.checked_sub(1)?;
        match value {
            Value::Array(items) => items.iter().try_for_each(|item| count(item, remaining)),
            Value::Object(fields) => fields.values().try_for_each(|item| count(item, remaining)),
            _ => Some(()),
        }
    }

    let mut remaining = crate::json_boundary::APP_JSON_MAX_NODES;
    count(value, &mut remaining).context("external quota JSON contains too many values")
}

fn quota_detail_value(value: &Value) -> String {
    value
        .as_str()
        .map_or_else(|| value.to_string(), str::to_owned)
}

fn parse_agy_quota_json(
    value: Value,
    preferred_account: Option<&str>,
) -> Result<ExternalQuotaInfo> {
    validate_quota_json_size(&value)?;
    let selected = if let Some(accounts) = value.as_array() {
        preferred_account
            .and_then(|preferred| {
                accounts.iter().find(|account| {
                    ["account", "email"]
                        .into_iter()
                        .any(|key| account[key].as_str() == Some(preferred))
                })
            })
            .or_else(|| accounts.first())
            .context("no account found in agy output")?
    } else {
        &value
    };
    let mut details = Vec::new();
    if let Some(fields) = selected.as_object() {
        for (key, value) in fields {
            match key.as_str() {
                "account" | "email" | "plan" | "status" | "credits" | "usage" => {}
                "details" | "models" | "quotas" => match value {
                    Value::Array(items) => {
                        details.extend(items.iter().enumerate().map(|(index, item)| {
                            ExternalQuotaDetail {
                                label: format!("{key}[{index}]"),
                                value: quota_detail_value(item),
                            }
                        }))
                    }
                    Value::Object(items) => {
                        details.extend(items.iter().map(|(name, item)| ExternalQuotaDetail {
                            label: format!("{key}:{name}"),
                            value: quota_detail_value(item),
                        }));
                    }
                    _ => {}
                },
                _ => details.push(ExternalQuotaDetail {
                    label: key.clone(),
                    value: quota_detail_value(value),
                }),
            }
        }
    }
    let main = [("credits", " credits available"), ("usage", " usage")]
        .into_iter()
        .find_map(|(key, suffix)| {
            selected[key]
                .as_f64()
                .map(|amount| format!("{amount:.2}{suffix}"))
        })
        .unwrap_or_else(|| "quota information available".to_owned());
    Ok(ExternalQuotaInfo {
        provider: "Anti-Gravity".to_owned(),
        account: selected
            .get("account")
            .or_else(|| selected.get("email"))
            .and_then(Value::as_str)
            .map(str::to_owned),
        plan: selected["plan"].as_str().map(str::to_owned),
        status: selected["status"].as_str().unwrap_or("Ready").to_owned(),
        main,
        reset: None,
        available: Some(true),
        details,
    })
}

pub(super) fn custom_model_provider_quota_info(
    provider: &ProfileProvider,
    codex_home: &Path,
) -> anyhow::Result<Option<ExternalQuotaInfo>> {
    if !matches!(provider, ProfileProvider::Openai) {
        return Ok(None);
    }
    let Some(model_provider) = codex_non_openai_model_provider(codex_home, None)? else {
        return Ok(None);
    };
    let provider_name = custom_model_provider_display_name(&model_provider.provider_id);
    Ok(Some(ExternalQuotaInfo {
        provider: provider_name,
        account: Some(model_provider.provider_id.clone()),
        plan: Some(model_provider.source.display_name().to_string()),
        status: "Configured".to_string(),
        main: "quota handled by provider/Codex".to_string(),
        reset: None,
        available: None,
        details: vec![
            ExternalQuotaDetail {
                label: "Model provider".to_string(),
                value: model_provider.provider_id,
            },
            ExternalQuotaDetail {
                label: "Source".to_string(),
                value: model_provider.source.display_name().to_string(),
            },
        ],
    }))
}

fn custom_model_provider_display_name(provider_id: &str) -> String {
    match runtime_model_provider_class(provider_id)
        .expect("runtime model-provider classification should accept Rust strings")
    {
        Some(RuntimeModelProviderClass::Local) => "Local OpenAI-compatible".to_string(),
        Some(RuntimeModelProviderClass::DeepSeek) => "DeepSeek".to_string(),
        Some(RuntimeModelProviderClass::Anthropic) => "Anthropic Claude".to_string(),
        _ if ascii_casefold_equal_exact(provider_id, "amazon-bedrock")
            .expect("kernel Bedrock provider comparison failed")
            || ascii_casefold_equal_exact(provider_id, "amazon-bedrock-runtime")
                .expect("kernel Bedrock provider comparison failed")
            || ascii_casefold_equal_exact(provider_id, "bedrock")
                .expect("kernel Bedrock provider comparison failed") =>
        {
            "Amazon Bedrock".to_string()
        }
        _ if ascii_casefold_equal_exact(provider_id, "gcp")
            .expect("kernel Vertex provider comparison failed") =>
        {
            "Google Cloud Vertex AI".to_string()
        }
        _ => format!("Custom provider ({provider_id})"),
    }
}

pub(super) fn fetch_anthropic_quota_info(
    codex_home: &Path,
    provider_account: Option<&str>,
    provider_auth_method: Option<&str>,
) -> Result<ExternalQuotaInfo> {
    let secret = refresh_claude_oauth_secret_if_needed(codex_home)?;
    let account = secret
        .account
        .as_deref()
        .or(provider_account)
        .map(str::to_string);
    let auth_method = secret
        .auth_method
        .as_deref()
        .or(provider_auth_method)
        .map(str::to_string);
    let mut details = Vec::new();
    if let Some(expires_at) = secret.expires_at {
        details.push(ExternalQuotaDetail {
            label: "OAuth expires".to_string(),
            value: format_claude_oauth_expiry(expires_at),
        });
    }

    if let Some(admin_key) = anthropic_admin_api_key_from_env() {
        match fetch_anthropic_rate_limits_json(&admin_key) {
            Ok(value) => {
                let (main, mut rate_details) = anthropic_rate_limits_summary(&value)?;
                details.append(&mut rate_details);
                return Ok(ExternalQuotaInfo {
                    provider: "Anthropic Claude".to_string(),
                    account,
                    plan: auth_method,
                    status: "Ready".to_string(),
                    main,
                    reset: None,
                    available: Some(true),
                    details,
                });
            }
            Err(err) => {
                let error = quota_error_message(&err);
                details.push(ExternalQuotaDetail {
                    label: "Admin API".to_string(),
                    value: format!("error: {}", first_line_of_error(&error)),
                });
            }
        }
    } else {
        details.push(ExternalQuotaDetail {
            label: "Admin API".to_string(),
            value: "set ANTHROPIC_ADMIN_KEY for configured rate limits".to_string(),
        });
    }

    Ok(ExternalQuotaInfo {
        provider: "Anthropic Claude".to_string(),
        account,
        plan: auth_method,
        status: "Ready (OAuth)".to_string(),
        main: "rate limits require admin key".to_string(),
        reset: None,
        available: Some(true),
        details,
    })
}

fn format_claude_oauth_expiry(expires_at_ms: i64) -> String {
    if expires_at_ms <= 0 {
        return "unknown".to_string();
    }
    prodex_quota::format_precise_reset_time(Some(expires_at_ms / 1000))
}

fn anthropic_admin_api_key_from_env() -> Option<String> {
    ["ANTHROPIC_ADMIN_KEY", "ANTHROPIC_ADMIN_API_KEY"]
        .into_iter()
        .find_map(|key| {
            env::var(key)
                .ok()
                .map(|value| value.trim().to_string())
                .filter(|value| !value.is_empty())
        })
}

fn anthropic_admin_base_url() -> String {
    env::var("PRODEX_ANTHROPIC_ADMIN_BASE_URL")
        .or_else(|_| env::var("ANTHROPIC_BASE_URL"))
        .ok()
        .map(|value| value.trim().trim_end_matches('/').to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| "https://api.anthropic.com".to_string())
}

fn fetch_anthropic_rate_limits_json(api_key: &str) -> Result<serde_json::Value> {
    let client = build_upstream_blocking_http_client("Anthropic quota HTTP", false)?;
    let url = format!(
        "{}/v1/organizations/rate_limits",
        anthropic_admin_base_url()
    );
    let response = client
        .get(&url)
        .header("anthropic-version", "2023-06-01")
        .header("accept", "application/json")
        .header("x-api-key", api_key)
        .send()
        .context("failed to fetch Anthropic rate limits")?;
    let status = response.status();
    let body = read_blocking_response_body_with_limit(
        response,
        RUNTIME_PROXY_BUFFERED_RESPONSE_MAX_BYTES,
        "failed to read Anthropic rate limit response",
    )?;
    if !status.is_success() {
        bail!(
            "Anthropic rate limit request failed (HTTP {}): {}",
            status.as_u16(),
            format_response_body(&body)
        );
    }
    serde_json::from_slice(&body).context("failed to parse Anthropic rate limit response")
}

fn anthropic_rate_limits_summary(value: &Value) -> Result<(String, Vec<ExternalQuotaDetail>)> {
    validate_quota_json_size(value)?;
    let groups = value["data"].as_array().map(Vec::as_slice).unwrap_or(&[]);
    let model_groups = groups
        .iter()
        .filter(|entry| entry["group_type"].as_str() == Some("model_group"))
        .count();
    let main = if model_groups > 0 {
        format!("{model_groups} model rate group(s)")
    } else {
        format!("{} rate group(s)", groups.len())
    };
    let mut details = vec![
        ExternalQuotaDetail {
            label: "Rate groups".to_owned(),
            value: groups.len().to_string(),
        },
        ExternalQuotaDetail {
            label: "Model groups".to_owned(),
            value: model_groups.to_string(),
        },
    ];
    for entry in groups.iter().take(3) {
        let Some(limits) = entry["limits"].as_array() else {
            continue;
        };
        let group = entry["group_type"].as_str().unwrap_or("rate_limit");
        let label = if group == "model_group" {
            entry["models"][0].as_str().unwrap_or(group)
        } else {
            group
        };
        let mut rendered = String::new();
        for limit in limits {
            if let (Some(kind), Some(value)) = (limit["type"].as_str(), limit.get("value")) {
                if !rendered.is_empty() {
                    rendered.push_str(", ");
                }
                rendered.push_str(kind);
                rendered.push('=');
                rendered.push_str(&quota_detail_value(value));
            }
        }
        details.push(ExternalQuotaDetail {
            label: label.to_owned(),
            value: rendered,
        });
    }
    Ok((main, details))
}

#[cfg(test)]
#[path = "external_provider_tests.rs"]
mod tests;
