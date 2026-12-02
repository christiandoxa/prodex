use crate::KernelError;

/// Address text and port observed from the same host SocketAddr.
#[derive(Clone, Copy)]
pub struct RuntimeLaunchReportProxy<'a> {
    pub address: &'a str,
    pub mount: &'a str,
    pub port: u16,
}

/// Observed diagnostics after the host's existing OS display and redaction.
pub struct RuntimeLaunchReportInput<'a> {
    pub flow: &'a str,
    pub binary: &'a str,
    pub provider: Option<&'a str>,
    pub model: Option<&'a str>,
    pub proxy: Option<RuntimeLaunchReportProxy<'a>>,
    pub args: &'a [String],
    pub env: &'a [(String, String)],
    pub removed_env: &'a [String],
}

/// Observed application fields appended after the shared launch report.
pub struct RuntimeLaunchReportCompletion<'a> {
    pub report: &'a str,
    pub configured_profile: bool,
    pub extra_report: Option<&'a str>,
    pub presidio_redaction_enabled: bool,
}

/// Render the plain report, preserving the host's diagnostic text and order.
pub fn render_runtime_launch_report(
    input: RuntimeLaunchReportInput<'_>,
) -> Result<String, KernelError> {
    let mut report = String::new();
    append_report_parts(
        &mut report,
        &[
            "Prodex dry run: launch diagnostics\n",
            "Flow: ",
            input.flow,
            "\nBinary: ",
            input.binary,
            "\nProvider: ",
            input.provider.unwrap_or("openai"),
            "\nModel: ",
            input.model.unwrap_or("(codex default)"),
            "\nCODEX_HOME: <CODEX_HOME>\nRuntime proxy: ",
        ],
    )?;
    match input.proxy {
        None => append_report_parts(&mut report, &["disabled\n"])?,
        Some(proxy) if proxy.port == 0 => append_report_parts(
            &mut report,
            &["would be enabled with mount ", proxy.mount, "\n"],
        )?,
        Some(proxy) => append_report_parts(
            &mut report,
            &["enabled at http://", proxy.address, proxy.mount, "\n"],
        )?,
    }
    append_report_parts(&mut report, &["Args:\n"])?;
    if input.args.is_empty() {
        append_report_parts(&mut report, &["  (none)\n"])?;
    }
    for arg in input.args {
        append_report_parts(&mut report, &["  ", arg, "\n"])?;
    }
    append_report_parts(&mut report, &["Env:\n  CODEX_HOME=<CODEX_HOME>\n"])?;
    for (key, value) in input.env {
        append_report_parts(&mut report, &["  ", key, "=", value, "\n"])?;
    }
    if !input.removed_env.is_empty() {
        append_report_parts(&mut report, &["Removed env:\n"])?;
    }
    for key in input.removed_env {
        append_report_parts(&mut report, &["  ", key, "\n"])?;
    }
    append_report_parts(
        &mut report,
        &["Codex/TUI not started because --dry-run was set.\n"],
    )?;
    Ok(report)
}

/// Append profile, optional extra text and Presidio rows without trimming.
pub fn complete_runtime_launch_report(
    input: RuntimeLaunchReportCompletion<'_>,
) -> Result<String, KernelError> {
    let profile = if input.configured_profile {
        "Profile: <configured>\n"
    } else {
        "Profile: (active/default)\n"
    };
    let presidio = if input.presidio_redaction_enabled {
        "enabled (would start at launch)\n"
    } else {
        "disabled (not started)\n"
    };
    let mut report = String::new();
    append_report_parts(&mut report, &[input.report, profile])?;
    if let Some(extra) = input.extra_report {
        append_report_parts(&mut report, &[extra, "\n"])?;
    }
    append_report_parts(&mut report, &["Presidio redaction: ", presidio])?;
    Ok(report)
}

fn append_report_parts(report: &mut String, parts: &[&str]) -> Result<(), KernelError> {
    let added_len = parts
        .iter()
        .try_fold(0_usize, |length, part| length.checked_add(part.len()))
        .ok_or(KernelError::Capacity)?;
    report
        .try_reserve(added_len)
        .map_err(|_| KernelError::Capacity)?;
    for part in parts {
        report.push_str(part);
    }
    Ok(())
}

#[cfg(test)]
#[path = "report_tests.rs"]
mod tests;
