use prodex_kernel::{KernelError, json::session_report_update_json};

/// Observed facts for one decoded JSONL line.
#[derive(Clone, Copy)]
pub(super) struct SessionRepairLine<'a> {
    pub(super) text: &'a str,
    pub(super) blank: bool,
    pub(super) valid_json: bool,
    pub(super) starts_resume_metadata: bool,
    pub(super) matches_selector: bool,
    pub(super) starts_codex_metadata: bool,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct SessionRepairPlan {
    pub(super) should_repair: bool,
    pub(super) selected_line: Option<usize>,
    pub(super) synthesize_metadata: bool,
    pub(super) keep_lines: Vec<bool>,
}

pub(super) fn session_repair_plan(
    selector: &str,
    lines: &[SessionRepairLine<'_>],
    synthesize_missing: bool,
) -> Result<SessionRepairPlan, KernelError> {
    if selector.is_empty() {
        return Err(KernelError::InvalidInput);
    }
    let mut first_content_line = None;
    let mut metadata_line = None;
    let mut unreadable = false;
    for (index, line) in lines.iter().enumerate() {
        if !line.blank {
            first_content_line.get_or_insert(index);
            unreadable |= !line.valid_json;
        }
        if first_content_line.is_none_or(|first| index > first)
            && metadata_line.is_none()
            && line.starts_codex_metadata
            && line.matches_selector
        {
            metadata_line = Some(index);
        }
    }

    let first_content = first_content_line.map(|index| (index, &lines[index]));
    let (selected_line, synthesize_metadata) = match first_content {
        Some((index, first))
            if first.starts_resume_metadata
                && first.matches_selector
                && first.starts_codex_metadata =>
        {
            (unreadable.then_some(index), false)
        }
        Some(_) => (metadata_line, metadata_line.is_none() && synthesize_missing),
        None => (None, false),
    };
    let should_repair = selected_line.is_some() || synthesize_metadata;
    let keep_lines = lines
        .iter()
        .map(|line| {
            should_repair
                && !line.blank
                && line.valid_json
                && !(line.starts_resume_metadata && line.matches_selector)
        })
        .collect();
    Ok(SessionRepairPlan {
        should_repair,
        selected_line,
        synthesize_metadata,
        keep_lines,
    })
}

/// A JSON string token selected from an observed session line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SessionSyntheticSpan {
    pub(super) line_index: usize,
    pub(super) start: usize,
    pub(super) end: usize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum SessionSyntheticSessionIdSource {
    Line(SessionSyntheticSpan),
    Path,
    Selector,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct SessionSyntheticMetadataPlan {
    pub(super) session_id: SessionSyntheticSessionIdSource,
    pub(super) timestamp: Option<SessionSyntheticSpan>,
    pub(super) cwd: Option<SessionSyntheticSpan>,
    pub(super) model_provider: Option<SessionSyntheticSpan>,
}

pub(super) fn session_synthetic_metadata_plan(
    selector: &str,
    lines: &[SessionRepairLine<'_>],
    path_id_present: bool,
    selector_is_full: bool,
) -> Result<Option<SessionSyntheticMetadataPlan>, KernelError> {
    if selector.is_empty() {
        return Err(KernelError::InvalidInput);
    }
    let mut session_id = None;
    let mut timestamp = None;
    let mut cwd = None;
    let mut model_provider = None;
    for (line_index, line) in lines.iter().enumerate() {
        let update = match session_report_update_json(line.text) {
            Ok(update) => update,
            Err(KernelError::InvalidInput) => continue,
            Err(error) => return Err(error),
        };
        let span = |(start, end)| SessionSyntheticSpan {
            line_index,
            start,
            end,
        };
        if session_id.is_none() && line.matches_selector {
            session_id = update.metadata.resume_id.map(span);
        }
        timestamp = timestamp.or(update.repair_timestamp.map(span));
        cwd = cwd.or(update.repair_cwd.map(span));
        model_provider = model_provider.or(update.repair_model_provider.map(span));
    }

    let session_id = session_id
        .map(SessionSyntheticSessionIdSource::Line)
        .or(path_id_present.then_some(SessionSyntheticSessionIdSource::Path))
        .or(selector_is_full.then_some(SessionSyntheticSessionIdSource::Selector));
    Ok(session_id.map(|session_id| SessionSyntheticMetadataPlan {
        session_id,
        timestamp,
        cwd,
        model_provider,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(
        text: &'static str,
        blank: bool,
        valid_json: bool,
        starts_resume_metadata: bool,
        matches_selector: bool,
        starts_codex_metadata: bool,
    ) -> SessionRepairLine<'static> {
        SessionRepairLine {
            text,
            blank,
            valid_json,
            starts_resume_metadata,
            matches_selector,
            starts_codex_metadata,
        }
    }

    #[test]
    fn repair_plan_promotes_late_metadata_and_drops_corrupt_duplicates() {
        let lines = [
            line("event", false, true, false, false, false),
            line("{broken", false, false, false, false, false),
            line("metadata", false, true, true, true, true),
            line("duplicate", false, true, true, true, false),
            line("chat", false, true, false, false, false),
        ];
        assert_eq!(
            session_repair_plan("session", &lines, false),
            Ok(SessionRepairPlan {
                should_repair: true,
                selected_line: Some(2),
                synthesize_metadata: false,
                keep_lines: vec![true, false, false, false, true],
            })
        );
    }

    #[test]
    fn clean_metadata_prefix_and_blank_files_need_no_rewrite() {
        let lines = [
            line(" ", true, false, false, false, false),
            line("\u{3000}metadata\u{00a0}", false, true, true, true, true),
            line("chat", false, true, false, false, false),
        ];
        let plan = session_repair_plan("session", &lines, true).unwrap();
        assert!(!plan.should_repair);
        assert_eq!(plan.keep_lines, [false, false, false]);
        assert!(
            !session_repair_plan("session", &lines[..1], true)
                .unwrap()
                .should_repair
        );
    }

    #[test]
    fn missing_metadata_needs_explicit_synthesis_and_keeps_valid_chat() {
        let lines = [line("chat", false, true, false, false, false)];
        assert!(
            !session_repair_plan("session", &lines, false)
                .unwrap()
                .should_repair
        );
        assert_eq!(
            session_repair_plan("session", &lines, true),
            Ok(SessionRepairPlan {
                should_repair: true,
                selected_line: None,
                synthesize_metadata: true,
                keep_lines: vec![true],
            })
        );
    }

    #[test]
    fn synthetic_plan_keeps_id_precedence_and_first_valid_repair_fields() {
        let lines = [
            line(
                r#"{"type":"session_meta","timestamp":" ","payload":{"id":"line-id","timestamp":" ","cwd":" /first ","model_provider":" "}}"#,
                false,
                true,
                true,
                true,
                false,
            ),
            line(
                r#"{"type":"event","timestamp":"first-time","payload":{"cwd":"/second","model_provider":"provider-one"}}"#,
                false,
                true,
                false,
                false,
                false,
            ),
            line(
                r#"{"type":"event","payload":{"model_provider":"provider-two"}}"#,
                false,
                true,
                false,
                false,
                false,
            ),
        ];
        let plan = session_synthetic_metadata_plan("line", &lines, true, true)
            .unwrap()
            .unwrap();
        assert!(matches!(
            plan.session_id,
            SessionSyntheticSessionIdSource::Line(SessionSyntheticSpan { line_index: 0, .. })
        ));
        assert_eq!(plan.timestamp.map(|span| span.line_index), Some(1));
        assert_eq!(plan.cwd.map(|span| span.line_index), Some(0));
        assert_eq!(plan.model_provider.map(|span| span.line_index), Some(1));

        let no_line_match = &lines[1..];
        for (path, full, expected) in [
            (true, true, Some(SessionSyntheticSessionIdSource::Path)),
            (false, true, Some(SessionSyntheticSessionIdSource::Selector)),
            (false, false, None),
        ] {
            let plan = session_synthetic_metadata_plan("line", no_line_match, path, full).unwrap();
            assert_eq!(plan.map(|plan| plan.session_id), expected);
        }
    }

    #[test]
    fn synthetic_plan_skips_malformed_rows_and_keeps_text_timestamp_fallback() {
        let lines = [
            line("{broken", false, false, false, false, false),
            line("", true, false, false, false, false),
            line(
                r#"{"type":"event","timestamp":-9223372036854775808,"payload":{"timestamp":"-1"}}"#,
                false,
                true,
                false,
                false,
                false,
            ),
        ];
        let plan = session_synthetic_metadata_plan("line", &lines, false, true)
            .unwrap()
            .unwrap();
        let timestamp = plan.timestamp.unwrap();
        assert_eq!(timestamp.line_index, 2);
        assert_eq!(&lines[2].text[timestamp.start..timestamp.end], r#""-1""#);
    }
}
