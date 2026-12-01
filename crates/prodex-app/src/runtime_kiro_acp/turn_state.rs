use super::{RuntimeKiroAcpCost, RuntimeKiroAcpPromptTurnResult, RuntimeKiroAcpSessionUpdate};
use serde_json::Value;
use std::collections::BTreeMap;

pub(super) fn runtime_kiro_acp_collect_turn_state(
    turn: &RuntimeKiroAcpPromptTurnResult,
) -> RuntimeKiroAcpTurnState {
    let mut state = RuntimeKiroAcpTurnStateBuilder::default();

    for envelope in &turn.notifications {
        let Some(update) = runtime_kiro_acp_session_update(envelope) else {
            continue;
        };
        state.apply(update);
    }

    state.finish()
}

#[derive(Default)]
struct RuntimeKiroAcpTurnStateBuilder {
    assistant_text: String,
    reasoning_text: String,
    usage_update: Option<Value>,
    plan_entries: Option<Vec<Value>>,
    available_commands: Option<Vec<Value>>,
    current_mode_id: Option<String>,
    session_title: Option<String>,
    session_updated_at: Option<String>,
    tool_activities: Vec<Value>,
    tool_activity_ledger: RuntimeKiroToolActivityLedger,
}

impl RuntimeKiroAcpTurnStateBuilder {
    fn apply(&mut self, update: RuntimeKiroAcpSessionUpdate) {
        match update {
            RuntimeKiroAcpSessionUpdate::AgentMessageChunk { content, .. } => {
                Self::append_content(&mut self.assistant_text, &content);
            }
            RuntimeKiroAcpSessionUpdate::AgentThoughtChunk { content, .. } => {
                Self::append_content(&mut self.reasoning_text, &content);
            }
            RuntimeKiroAcpSessionUpdate::ToolCall {
                tool_call_id,
                title,
                status,
                content,
                kind,
                raw_input,
                raw_output,
                locations,
                ..
            } => self.apply_tool_activity(
                &tool_call_id,
                Some(title.as_str()),
                status.as_deref(),
                kind.as_deref(),
                true,
                raw_input.is_some()
                    || raw_output.is_some()
                    || content.as_ref().is_some_and(|items| !items.is_empty())
                    || locations.as_ref().is_some_and(|items| !items.is_empty()),
            ),
            RuntimeKiroAcpSessionUpdate::ToolCallUpdate {
                tool_call_id,
                title,
                status,
                content,
                kind,
                raw_input,
                raw_output,
                locations,
                ..
            } => self.apply_tool_activity(
                &tool_call_id,
                title.as_deref(),
                status.as_deref(),
                kind.as_deref(),
                false,
                raw_input.is_some()
                    || raw_output.is_some()
                    || content.as_ref().is_some_and(|items| !items.is_empty())
                    || locations.as_ref().is_some_and(|items| !items.is_empty()),
            ),
            RuntimeKiroAcpSessionUpdate::UsageUpdate { used, size, cost } => {
                self.usage_update = Some(runtime_kiro_acp_usage_update_json(used, size, cost));
            }
            RuntimeKiroAcpSessionUpdate::Plan { entries } => {
                self.plan_entries = Some(
                    entries
                        .into_iter()
                        .map(|entry| {
                            prodex_provider_core::kiro_provider_core_acp_plan_entry(
                                &entry.content,
                                &entry.priority,
                                &entry.status,
                            )
                        })
                        .collect(),
                );
            }
            RuntimeKiroAcpSessionUpdate::AvailableCommandsUpdate { available_commands } => {
                self.available_commands = Some(available_commands)
            }
            RuntimeKiroAcpSessionUpdate::CurrentModeUpdate { current_mode_id } => {
                self.current_mode_id = Some(current_mode_id);
            }
            RuntimeKiroAcpSessionUpdate::SessionInfoUpdate { title, updated_at } => {
                if title.is_some() {
                    self.session_title = title;
                }
                if updated_at.is_some() {
                    self.session_updated_at = updated_at;
                }
            }
            RuntimeKiroAcpSessionUpdate::UserMessageChunk { .. }
            | RuntimeKiroAcpSessionUpdate::Unknown { .. } => {}
        }
    }

    fn append_content(target: &mut String, content: &Value) {
        if let Some(text) = runtime_kiro_acp_content_text(content) {
            target.push_str(&text);
        }
    }

    fn apply_tool_activity(
        &mut self,
        tool_call_id: &str,
        title: Option<&str>,
        status: Option<&str>,
        kind: Option<&str>,
        initial: bool,
        details_omitted: bool,
    ) {
        let Some(activity) = self.tool_activity_ledger.next(
            tool_call_id,
            title,
            status,
            kind,
            initial,
            details_omitted,
        ) else {
            return;
        };
        self.assistant_text
            .push_str(&prodex_provider_core::kiro_provider_core_tool_activity_text(&activity));
        self.tool_activities.push(activity);
    }

    fn finish(self) -> RuntimeKiroAcpTurnState {
        RuntimeKiroAcpTurnState {
            assistant_text: self.assistant_text,
            reasoning_text: self.reasoning_text,
            usage_update: self.usage_update,
            plan_entries: self.plan_entries,
            available_commands: self.available_commands,
            current_mode_id: self.current_mode_id,
            session_title: self.session_title,
            session_updated_at: self.session_updated_at,
            tool_activities: self.tool_activities,
        }
    }
}

fn runtime_kiro_acp_session_update(
    envelope: &super::RuntimeKiroAcpEnvelope,
) -> Option<RuntimeKiroAcpSessionUpdate> {
    (envelope.method.as_deref() == Some("session/update"))
        .then(|| envelope.parse_session_notification().ok())
        .flatten()
        .map(|notification| notification.update)
}

fn runtime_kiro_acp_content_text(value: &Value) -> Option<String> {
    prodex_provider_core::kiro_provider_core_stream_content_text(value)
}

fn runtime_kiro_acp_usage_update_json(
    used: u64,
    size: u64,
    cost: Option<RuntimeKiroAcpCost>,
) -> Value {
    prodex_provider_core::kiro_provider_core_acp_usage_update_json(
        used,
        size,
        cost.as_ref()
            .map(|cost| (cost.amount, cost.currency.as_str())),
    )
}

#[derive(Debug, Clone, PartialEq)]
pub(super) struct RuntimeKiroAcpTurnState {
    pub(super) assistant_text: String,
    pub(super) reasoning_text: String,
    pub(super) usage_update: Option<Value>,
    pub(super) plan_entries: Option<Vec<Value>>,
    pub(super) available_commands: Option<Vec<Value>>,
    pub(super) current_mode_id: Option<String>,
    pub(super) session_title: Option<String>,
    pub(super) session_updated_at: Option<String>,
    pub(super) tool_activities: Vec<Value>,
}

#[derive(Default)]
pub(crate) struct RuntimeKiroToolActivityLedger {
    events: usize,
    labels: BTreeMap<String, (String, Option<String>)>,
}

impl RuntimeKiroToolActivityLedger {
    pub(crate) fn next(
        &mut self,
        tool_call_id: &str,
        title: Option<&str>,
        status: Option<&str>,
        kind: Option<&str>,
        initial: bool,
        details_omitted: bool,
    ) -> Option<Value> {
        const MAX_ACTIVITY_EVENTS: usize = 128;
        const MAX_TOOL_ID_BYTES: usize = 256;
        if self.events == MAX_ACTIVITY_EVENTS {
            return None;
        }
        self.events += 1;
        if self.events == MAX_ACTIVITY_EVENTS {
            return Some(prodex_provider_core::kiro_provider_core_truncated_tool_activity_item());
        }
        let can_cache = tool_call_id.len() <= MAX_TOOL_ID_BYTES;
        let previous = can_cache.then(|| self.labels.get(tool_call_id)).flatten();
        let activity = prodex_provider_core::kiro_provider_core_tool_activity_item(
            title.or_else(|| previous.map(|(name, _)| name.as_str())),
            status,
            kind.or_else(|| previous.and_then(|(_, kind)| kind.as_deref())),
            initial,
            details_omitted,
        );
        if can_cache {
            // Each regular event contributes at most one label.
            self.labels.insert(
                tool_call_id.to_owned(),
                (
                    activity["name"]
                        .as_str()
                        .expect("Kiro tool activity omitted name")
                        .to_owned(),
                    activity["kind"].as_str().map(str::to_owned),
                ),
            );
        }
        Some(activity)
    }
}

#[cfg(test)]
mod tool_activity_ledger_tests {
    use super::*;

    #[test]
    fn kiro_acp_tool_activity_ledger_caps_events_and_inherits_labels() {
        let mut state = RuntimeKiroAcpTurnStateBuilder::default();
        state.apply_tool_activity(
            "call-1",
            Some("Read file"),
            Some("in_progress"),
            Some("read"),
            true,
            true,
        );
        state.apply_tool_activity("call-1", None, Some("completed"), None, false, true);
        assert_eq!(state.tool_activities.len(), 2);
        assert_eq!(state.tool_activities[0]["name"], "Read file");
        assert_eq!(state.tool_activities[1]["name"], "Read file");
        assert_eq!(state.tool_activities[1]["kind"], "read");
        assert_eq!(state.tool_activities[1]["phase"], "completed");
        assert_eq!(state.tool_activity_ledger.labels.len(), 1);

        for index in 0..130 {
            state.apply_tool_activity(
                &format!("call-{index}"),
                Some("Tool"),
                None,
                None,
                true,
                false,
            );
        }
        assert_eq!(state.tool_activities.len(), 128);
        assert_eq!(
            state.tool_activities[127]["name"],
            "Additional Kiro activities omitted",
        );
        // The generated call-1 updates the existing label rather than adding a new ID.
        assert_eq!(state.tool_activity_ledger.labels.len(), 125);
    }

    #[test]
    fn kiro_acp_tool_activity_ledger_bounds_label_ids_by_utf8_bytes() {
        let mut state = RuntimeKiroToolActivityLedger::default();
        for (id, caches) in [
            ("東".repeat(85) + "a", true),
            ("東".repeat(85) + "aa", false),
        ] {
            let first = state
                .next(&id, Some("Private label"), None, Some("read"), true, true)
                .expect("initial activity");
            let second = state
                .next(&id, None, Some("completed"), None, false, true)
                .expect("follow-up activity");
            assert_eq!(first["name"], "Private label");
            assert_eq!(second["name"] == "Private label", caches);
            assert_eq!(second["kind"] == "read", caches);
        }
        assert_eq!(state.labels.len(), 1);
    }
}
