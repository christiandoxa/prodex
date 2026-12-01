use super::*;

#[cfg(test)]
#[path = "../../tests/src/render/profile_panels.rs"]
mod tests;

pub(super) fn display_optional(value: Option<&str>) -> &str {
    value.unwrap_or("-")
}

pub fn render_profile_quota(profile_name: &str, usage: &UsageResponse) -> String {
    render_profile_quota_with_width(profile_name, usage, current_cli_width())
}

pub fn render_profile_quota_with_width(
    profile_name: &str,
    usage: &UsageResponse,
    total_width: usize,
) -> String {
    render_openai_profile_panel(profile_name, usage, false, total_width)
}

pub fn render_profile_quota_snapshot(
    profile_name: &str,
    snapshot: &ProviderQuotaSnapshot,
) -> String {
    match snapshot {
        ProviderQuotaSnapshot::OpenAi(usage) => render_profile_quota(profile_name, usage),
        ProviderQuotaSnapshot::Copilot(info) => render_profile_copilot_quota(profile_name, info),
        ProviderQuotaSnapshot::Gemini(info) => render_profile_gemini_quota(profile_name, info),
        ProviderQuotaSnapshot::External(info) => render_profile_external_quota(profile_name, info),
    }
}

pub fn render_profile_quota_snapshot_with_detail(
    profile_name: &str,
    snapshot: &ProviderQuotaSnapshot,
    detail: bool,
) -> String {
    match snapshot {
        ProviderQuotaSnapshot::OpenAi(usage) => {
            render_profile_quota_with_detail(profile_name, usage, detail)
        }
        _ => render_profile_quota_snapshot(profile_name, snapshot),
    }
}

fn render_profile_quota_with_detail(
    profile_name: &str,
    usage: &UsageResponse,
    detail: bool,
) -> String {
    render_openai_profile_panel(profile_name, usage, detail, current_cli_width())
}

fn render_openai_profile_panel(
    profile_name: &str,
    usage: &UsageResponse,
    detail: bool,
    total_width: usize,
) -> String {
    let mut fields = panel_fields(
        profile_name,
        usage.email.as_deref(),
        usage.plan_type.as_deref(),
    );
    fields.extend([
        row("Status", format_openai_quota_status(usage)),
        row("Main", format_main_windows(usage)),
    ]);
    if detail {
        fields.push(row("Reset", format_main_reset_summary(usage)));
    }
    if let Some(code_review) = &usage.code_review_rate_limit {
        fields.push(row("Code review", format_window_pair(code_review)));
    }
    if let Some(credits) = &usage.rate_limit_reset_credits {
        fields.push(row("Reset credits", format_reset_credits(credits)));
    }
    for additional in &usage.additional_rate_limits {
        let name = additional
            .limit_name
            .as_deref()
            .or(additional.metered_feature.as_deref())
            .or(additional.limit_id.as_deref())
            .unwrap_or("Additional");
        for window in [
            additional.rate_limit.primary_window.as_ref(),
            additional.rate_limit.secondary_window.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            fields.push((
                format!("{name} {}", window_label(window.limit_window_seconds)),
                format_window_details(window),
            ));
        }
    }
    render_panel_with_width(&format!("Quota {profile_name}"), &fields, total_width)
}

pub fn render_profile_copilot_quota(profile_name: &str, info: &CopilotQuotaInfo) -> String {
    render_profile_copilot_quota_with_width(profile_name, info, current_cli_width())
}

pub fn render_profile_copilot_quota_with_width(
    profile_name: &str,
    info: &CopilotQuotaInfo,
    total_width: usize,
) -> String {
    let plan = info.copilot_plan.as_deref();
    let access = info.access_type_sku.as_deref();
    let mut fields = panel_fields(profile_name, info.login.as_deref(), plan.or(access));
    if let Some(access) = access.filter(|access| plan != Some(*access)) {
        fields.push(row("Access", access));
    }
    fields.extend([
        row("Status", format_copilot_quota_status(info)),
        row("Main", format_copilot_main_quota(info)),
    ]);
    if let Some(reset) = format_copilot_reset_summary(info) {
        fields.push(row("Reset", reset));
    }
    render_panel_with_width(&format!("Quota {profile_name}"), &fields, total_width)
}

pub fn render_profile_gemini_quota(profile_name: &str, info: &GeminiQuotaInfo) -> String {
    render_profile_gemini_quota_with_width(profile_name, info, current_cli_width())
}

pub fn render_profile_gemini_quota_with_width(
    profile_name: &str,
    info: &GeminiQuotaInfo,
    total_width: usize,
) -> String {
    let mut fields = panel_fields(profile_name, info.email.as_deref(), info.plan.as_deref());
    fields.extend([
        row("Project", display_optional(info.project_id.as_deref())),
        row("Status", format_gemini_quota_status(info)),
        row("Main", format_gemini_main_quota(info)),
    ]);
    if let Some(reset) = format_gemini_reset_summary(info) {
        fields.push(row("Reset", reset));
    }
    fields.extend(
        format_gemini_bucket_summaries(info)
            .into_iter()
            .enumerate()
            .map(|(index, value)| (format!("Bucket {}", index + 1), value)),
    );
    render_panel_with_width(&format!("Quota {profile_name}"), &fields, total_width)
}

pub fn render_profile_external_quota(profile_name: &str, info: &ExternalQuotaInfo) -> String {
    render_profile_external_quota_with_width(profile_name, info, current_cli_width())
}

pub fn render_profile_external_quota_with_width(
    profile_name: &str,
    info: &ExternalQuotaInfo,
    total_width: usize,
) -> String {
    let mut fields = panel_fields(profile_name, info.account.as_deref(), info.plan.as_deref());
    fields.insert(1, row("Provider", info.provider.as_str()));
    fields.extend([
        row("Status", info.status.as_str()),
        row("Main", info.main.as_str()),
    ]);
    if let Some(reset) = info.reset.as_deref() {
        fields.push(row("Reset", reset));
    }
    fields.extend(
        info.details
            .iter()
            .map(|detail| (detail.label.clone(), detail.value.clone())),
    );
    render_panel_with_width(&format!("Quota {profile_name}"), &fields, total_width)
}

fn panel_fields(
    profile_name: &str,
    account: Option<&str>,
    plan: Option<&str>,
) -> Vec<(String, String)> {
    vec![
        row("Profile", profile_name),
        row("Account", display_optional(account)),
        row("Plan", display_optional(plan)),
    ]
}

fn row(label: &str, value: impl Into<String>) -> (String, String) {
    (label.to_owned(), value.into())
}

pub fn render_quota_error_panel_with_width(
    title: &str,
    message: &str,
    total_width: usize,
) -> String {
    render_panel_with_width(
        title,
        &[row("Error", first_line_of_error(message))],
        total_width,
    )
}

fn render_panel_with_width(title: &str, fields: &[(String, String)], total_width: usize) -> String {
    let label_width = panel_label_width(fields, total_width);
    let mut lines = vec![section_header_with_width(title, total_width)];
    for (label, value) in fields {
        lines.extend(format_field_lines_with_layout(
            label,
            value,
            total_width,
            label_width,
        ));
    }
    lines.join("\n")
}

pub fn first_line_of_error(input: &str) -> String {
    input
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
        .unwrap_or("-")
        .to_owned()
}
