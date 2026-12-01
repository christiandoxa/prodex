use super::repair_plan::{
    SessionRepairLine, SessionSyntheticSessionIdSource, SessionSyntheticSpan,
    session_synthetic_metadata_plan,
};
use chrono::{SecondsFormat, Utc};
use serde::Serialize;
use std::path::Path;

pub(crate) fn line_starts_codex_rollout_metadata(line: &str) -> bool {
    prodex_mojo_core::json::session_report_update_json(line)
        .ok()
        .is_some_and(|plan| plan.starts_rollout_metadata)
}

fn session_meta_span_string(
    lines: &[SessionRepairLine<'_>],
    span: Option<SessionSyntheticSpan>,
) -> Option<String> {
    let span = span?;
    let line = lines.get(span.line_index)?;
    let token = line.text.get(span.start..span.end)?;
    serde_json::from_str::<String>(token)
        .ok()
        .map(|value| value.trim().to_string())
}

pub(crate) fn synthetic_session_metadata_line(
    path: &Path,
    selector: &str,
    lines: &[SessionRepairLine<'_>],
) -> Option<String> {
    let path_id = super::session_path_id_matching_selector(path, selector, false);
    let selector_id = super::full_codex_session_id(selector).map(ToOwned::to_owned);
    let plan =
        session_synthetic_metadata_plan(selector, lines, path_id.is_some(), selector_id.is_some())
            .ok()??;
    let session_id = match plan.session_id {
        SessionSyntheticSessionIdSource::Line(span) => session_meta_span_string(lines, Some(span))?,
        SessionSyntheticSessionIdSource::Path => path_id?,
        SessionSyntheticSessionIdSource::Selector => selector_id?,
    };
    let timestamp = session_meta_span_string(lines, plan.timestamp)
        .unwrap_or_else(|| Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true));
    let cwd = session_meta_span_string(lines, plan.cwd)
        .or_else(|| {
            std::env::current_dir()
                .ok()
                .map(|path| path.to_string_lossy().into_owned())
        })
        .unwrap_or_else(|| ".".to_string());
    let model_provider = session_meta_span_string(lines, plan.model_provider);
    session_synthetic_metadata_json(
        &session_id,
        &timestamp,
        &cwd,
        model_provider.as_deref(),
        env!("CARGO_PKG_VERSION"),
    )
    .ok()
}

fn session_synthetic_metadata_json(
    session_id: &str,
    timestamp: &str,
    cwd: &str,
    model_provider: Option<&str>,
    cli_version: &str,
) -> serde_json::Result<String> {
    #[derive(Serialize)]
    struct Payload<'a> {
        cli_version: &'a str,
        cwd: &'a str,
        id: &'a str,
        #[serde(skip_serializing_if = "Option::is_none")]
        model_provider: Option<&'a str>,
        originator: &'static str,
        session_id: &'a str,
        source: &'static str,
        timestamp: &'a str,
    }

    #[derive(Serialize)]
    struct Metadata<'a> {
        payload: Payload<'a>,
        timestamp: &'a str,
        #[serde(rename = "type")]
        record_type: &'static str,
    }

    // Field order matches the persisted metadata line.
    serde_json::to_string(&Metadata {
        payload: Payload {
            cli_version,
            cwd,
            id: session_id,
            model_provider,
            originator: "prodex-repair",
            session_id,
            source: "cli",
            timestamp,
        },
        timestamp,
        record_type: "session_meta",
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn synthetic_metadata_keeps_wire_order_and_escapes_strings() {
        let with_provider = session_synthetic_metadata_json(
            "id\"\\",
            "2026-06-13T02:04:31Z\n",
            "/tmp/workspace\tname",
            Some("provider"),
            "0.1\"",
        )
        .unwrap();
        assert_eq!(
            with_provider,
            r#"{"payload":{"cli_version":"0.1\"","cwd":"/tmp/workspace\tname","id":"id\"\\","model_provider":"provider","originator":"prodex-repair","session_id":"id\"\\","source":"cli","timestamp":"2026-06-13T02:04:31Z\n"},"timestamp":"2026-06-13T02:04:31Z\n","type":"session_meta"}"#
        );
    }

    #[test]
    fn synthetic_metadata_omits_an_absent_provider_and_keeps_signed_timestamp_text() {
        let without_provider =
            session_synthetic_metadata_json("id", "-1", "/tmp/workspace", None, "0.1").unwrap();
        assert_eq!(
            without_provider,
            r#"{"payload":{"cli_version":"0.1","cwd":"/tmp/workspace","id":"id","originator":"prodex-repair","session_id":"id","source":"cli","timestamp":"-1"},"timestamp":"-1","type":"session_meta"}"#
        );
    }
}
