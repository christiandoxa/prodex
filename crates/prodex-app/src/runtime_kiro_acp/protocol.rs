use anyhow::{Context, Result, bail};
use serde::Deserialize;
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub(crate) struct RuntimeKiroAcpEnvelope {
    pub(crate) jsonrpc: String,
    #[serde(default)]
    pub(crate) id: Option<Value>,
    #[serde(default)]
    pub(crate) method: Option<String>,
    #[serde(default)]
    pub(crate) params: Option<Value>,
    #[serde(default)]
    pub(crate) result: Option<Value>,
    #[serde(default)]
    pub(crate) error: Option<RuntimeKiroAcpError>,
}

impl RuntimeKiroAcpEnvelope {
    pub(crate) fn numeric_id(&self) -> Option<u64> {
        self.id.as_ref().and_then(|id| {
            id.as_u64()
                .or_else(|| id.as_str().and_then(|id| id.parse().ok()))
        })
    }

    pub(crate) fn parse(line: &str) -> Result<Self> {
        let envelope: Self =
            serde_json::from_str(line).context("failed to parse Kiro ACP JSON-RPC line")?;
        if envelope.jsonrpc != "2.0" {
            bail!(
                "unsupported Kiro ACP jsonrpc version '{}'",
                envelope.jsonrpc
            );
        }
        Ok(envelope)
    }

    pub(crate) fn parse_initialize_result(&self) -> Result<RuntimeKiroAcpInitializeResult> {
        serde_json::from_value(
            self.result
                .clone()
                .context("missing Kiro ACP initialize result")?,
        )
        .context("failed to parse Kiro ACP initialize result")
    }

    pub(crate) fn parse_session_new_result(&self) -> Result<RuntimeKiroAcpNewSessionResult> {
        serde_json::from_value(
            self.result
                .clone()
                .context("missing Kiro ACP session/new result")?,
        )
        .context("failed to parse Kiro ACP session/new result")
    }

    #[cfg(test)]
    pub(crate) fn parse_prompt_response(&self) -> Result<RuntimeKiroAcpPromptResponse> {
        serde_json::from_value(
            self.result
                .clone()
                .context("missing Kiro ACP session/prompt response")?,
        )
        .context("failed to parse Kiro ACP session/prompt response")
    }

    pub(crate) fn parse_session_notification(&self) -> Result<RuntimeKiroAcpSessionNotification> {
        if self.method.as_deref() != Some("session/update") {
            bail!(
                "expected Kiro ACP session/update notification, got {:?}",
                self.method
            );
        }
        let params = self
            .params
            .clone()
            .context("missing Kiro ACP session/update params")?;
        RuntimeKiroAcpSessionNotification::parse_value(params)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct RuntimeKiroAcpError {
    pub(crate) code: i64,
    pub(crate) message: String,
    #[serde(default)]
    pub(crate) data: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RuntimeKiroAcpInitializeResult {
    pub(crate) protocol_version: u64,
    pub(crate) agent_capabilities: RuntimeKiroAcpAgentCapabilities,
    #[serde(default)]
    pub(crate) auth_methods: Vec<RuntimeKiroAcpAuthMethod>,
    pub(crate) agent_info: RuntimeKiroAcpAgentInfo,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RuntimeKiroAcpAgentCapabilities {
    pub(crate) load_session: bool,
    pub(crate) prompt_capabilities: RuntimeKiroAcpPromptCapabilities,
    pub(crate) mcp_capabilities: RuntimeKiroAcpMcpCapabilities,
    #[serde(default)]
    pub(crate) session_capabilities: Value,
    #[serde(default)]
    pub(crate) auth: Value,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RuntimeKiroAcpPromptCapabilities {
    pub(crate) image: bool,
    pub(crate) audio: bool,
    pub(crate) embedded_context: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RuntimeKiroAcpMcpCapabilities {
    pub(crate) http: bool,
    pub(crate) sse: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct RuntimeKiroAcpAuthMethod {
    pub(crate) id: String,
    pub(crate) name: String,
    pub(crate) description: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct RuntimeKiroAcpAgentInfo {
    pub(crate) name: String,
    pub(crate) title: String,
    pub(crate) version: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RuntimeKiroAcpNewSessionResult {
    pub(crate) session_id: String,
    #[serde(default)]
    pub(crate) modes: Option<RuntimeKiroAcpModeState>,
    #[serde(default)]
    pub(crate) models: Option<RuntimeKiroAcpModelState>,
}

impl RuntimeKiroAcpNewSessionResult {
    #[cfg(test)]
    pub(crate) fn model_ids(&self) -> Vec<&str> {
        self.models
            .as_ref()
            .map(|models| {
                models
                    .available_models
                    .iter()
                    .map(|model| model.model_id.as_str())
                    .collect()
            })
            .unwrap_or_default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
#[cfg(test)]
pub(crate) struct RuntimeKiroAcpPromptResponse {
    #[serde(alias = "stop_reason")]
    pub(crate) stop_reason: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RuntimeKiroAcpSessionNotification {
    pub(crate) session_id: String,
    pub(crate) update: RuntimeKiroAcpSessionUpdate,
}

impl RuntimeKiroAcpSessionNotification {
    fn parse_value(value: Value) -> Result<Self> {
        let session_id = value
            .get("sessionId")
            .and_then(Value::as_str)
            .map(str::to_string)
            .context("Kiro ACP session/update is missing sessionId")?;
        let update_value = value
            .get("update")
            .cloned()
            .context("Kiro ACP session/update is missing update payload")?;
        let update = RuntimeKiroAcpSessionUpdate::parse_value(update_value)?;
        Ok(Self { session_id, update })
    }
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub(crate) enum RuntimeKiroAcpSessionUpdate {
    UserMessageChunk {
        message_id: Option<String>,
        content: Value,
    },
    AgentMessageChunk {
        message_id: Option<String>,
        content: Value,
    },
    AgentThoughtChunk {
        message_id: Option<String>,
        content: Value,
    },
    ToolCall {
        tool_call_id: String,
        title: String,
        status: Option<String>,
        content: Option<Vec<Value>>,
        kind: Option<String>,
        raw_input: Option<Value>,
        raw_output: Option<Value>,
        locations: Option<Vec<Value>>,
    },
    ToolCallUpdate {
        tool_call_id: String,
        title: Option<String>,
        status: Option<String>,
        content: Option<Vec<Value>>,
        kind: Option<String>,
        raw_input: Option<Value>,
        raw_output: Option<Value>,
        locations: Option<Vec<Value>>,
    },
    Plan {
        entries: Vec<RuntimeKiroAcpPlanEntry>,
    },
    UsageUpdate {
        used: u64,
        size: u64,
        cost: Option<RuntimeKiroAcpCost>,
    },
    SessionInfoUpdate {
        title: Option<String>,
        updated_at: Option<String>,
    },
    AvailableCommandsUpdate {
        available_commands: Vec<Value>,
    },
    CurrentModeUpdate {
        current_mode_id: String,
    },
    Unknown {
        session_update: String,
        raw: Value,
    },
}

impl RuntimeKiroAcpSessionUpdate {
    fn parse_value(value: Value) -> Result<Self> {
        let session_update = value
            .get("sessionUpdate")
            .and_then(Value::as_str)
            .context("Kiro ACP session/update is missing sessionUpdate discriminator")?;
        let string = |key| value.get(key).and_then(Value::as_str).map(str::to_owned);
        let array = |key| value.get(key).and_then(Value::as_array).cloned();
        Ok(match session_update {
            "user_message_chunk" => Self::UserMessageChunk {
                message_id: string("messageId"),
                content: value
                    .get("content")
                    .cloned()
                    .context("user_message_chunk is missing content")?,
            },
            "agent_message_chunk" => Self::AgentMessageChunk {
                message_id: string("messageId"),
                content: value
                    .get("content")
                    .cloned()
                    .context("agent_message_chunk is missing content")?,
            },
            "agent_thought_chunk" => Self::AgentThoughtChunk {
                message_id: string("messageId"),
                content: value
                    .get("content")
                    .cloned()
                    .context("agent_thought_chunk is missing content")?,
            },
            "tool_call" => Self::ToolCall {
                tool_call_id: string("toolCallId").context("tool_call is missing toolCallId")?,
                title: string("title").context("tool_call is missing title")?,
                status: string("status"),
                content: array("content"),
                kind: string("kind"),
                raw_input: value.get("rawInput").cloned(),
                raw_output: value.get("rawOutput").cloned(),
                locations: array("locations"),
            },
            "tool_call_update" => Self::ToolCallUpdate {
                tool_call_id: string("toolCallId")
                    .context("tool_call_update is missing toolCallId")?,
                title: string("title"),
                status: string("status"),
                content: array("content"),
                kind: string("kind"),
                raw_input: value.get("rawInput").cloned(),
                raw_output: value.get("rawOutput").cloned(),
                locations: array("locations"),
            },
            "plan" => Self::Plan {
                entries: serde_json::from_value(
                    value
                        .get("entries")
                        .cloned()
                        .context("plan update is missing entries")?,
                )
                .context("failed to parse plan entries")?,
            },
            "usage_update" => Self::UsageUpdate {
                used: value
                    .get("used")
                    .and_then(Value::as_u64)
                    .context("usage_update is missing used")?,
                size: value
                    .get("size")
                    .and_then(Value::as_u64)
                    .context("usage_update is missing size")?,
                cost: value
                    .get("cost")
                    .cloned()
                    .map(serde_json::from_value)
                    .transpose()
                    .context("failed to parse usage_update cost")?,
            },
            "session_info_update" => Self::SessionInfoUpdate {
                title: string("title"),
                updated_at: string("updatedAt"),
            },
            "available_commands_update" => Self::AvailableCommandsUpdate {
                available_commands: array("availableCommands")
                    .context("available_commands_update is missing availableCommands")?,
            },
            "current_mode_update" => Self::CurrentModeUpdate {
                current_mode_id: string("currentModeId")
                    .context("current_mode_update is missing currentModeId")?,
            },
            _ => Self::Unknown {
                session_update: session_update.to_owned(),
                raw: value,
            },
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct RuntimeKiroAcpPlanEntry {
    pub(crate) content: String,
    pub(crate) priority: String,
    pub(crate) status: String,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub(crate) struct RuntimeKiroAcpCost {
    pub(crate) amount: f64,
    pub(crate) currency: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RuntimeKiroAcpModeState {
    pub(crate) current_mode_id: String,
    #[serde(default)]
    pub(crate) available_modes: Vec<RuntimeKiroAcpMode>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub(crate) struct RuntimeKiroAcpMode {
    pub(crate) id: String,
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) description: Option<String>,
    #[serde(default, rename = "_meta")]
    pub(crate) meta: Option<Value>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RuntimeKiroAcpModelState {
    pub(crate) current_model_id: String,
    #[serde(default)]
    pub(crate) available_models: Vec<RuntimeKiroAcpModelInfo>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RuntimeKiroAcpModelInfo {
    pub(crate) model_id: String,
    pub(crate) name: String,
}

#[cfg(test)]
mod kernel_session_update_tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn kiro_acp_session_update_preserves_protocol_shapes_and_unicode() {
        use RuntimeKiroAcpSessionUpdate as Update;
        let user = Update::parse_value(json!({
            "sessionUpdate":"user_message_chunk",
            "messageId":"msg_東京",
            "content":null
        }))
        .unwrap();
        assert!(matches!(user, Update::UserMessageChunk {
            message_id: Some(ref id), content: Value::Null
        } if id == "msg_東京"));

        for name in ["agent_message_chunk", "agent_thought_chunk"] {
            let update = Update::parse_value(json!({
                "sessionUpdate":name,
                "content":{"type":"text","text":"Snow 雪"}
            }))
            .unwrap();
            assert!(matches!(
                update,
                Update::AgentMessageChunk { .. } | Update::AgentThoughtChunk { .. }
            ));
        }
        let call = Update::parse_value(json!({
            "sessionUpdate":"tool_call",
            "toolCallId":"call_🚀",
            "title":"Read config",
            "rawInput":{"path":"src/main.rs"}
        }))
        .unwrap();
        assert!(
            matches!(call, Update::ToolCall { ref tool_call_id, ref title, .. }
            if tool_call_id == "call_🚀" && title == "Read config")
        );
        let updated = Update::parse_value(json!({
            "sessionUpdate":"tool_call_update",
            "toolCallId":"call_🚀"
        }))
        .unwrap();
        assert!(matches!(updated, Update::ToolCallUpdate { ref title, .. } if title.is_none()));
        let plan = Update::parse_value(json!({
            "sessionUpdate":"plan",
            "entries":[{"content":"Design","priority":"medium","status":"pending"}]
        }))
        .unwrap();
        assert!(matches!(plan, Update::Plan { ref entries } if entries.len() == 1));
        let usage = Update::parse_value(json!({
            "sessionUpdate":"usage_update","used":0,"size":42
        }))
        .unwrap();
        assert!(matches!(
            usage,
            Update::UsageUpdate {
                used: 0,
                size: 42,
                cost: None
            }
        ));
        let info = Update::parse_value(json!({
            "sessionUpdate":"session_info_update","title":"🔍"
        }))
        .unwrap();
        assert!(matches!(info, Update::SessionInfoUpdate { ref title, .. }
            if title.as_deref() == Some("🔍")));
        let commands = Update::parse_value(json!({
            "sessionUpdate":"available_commands_update",
            "availableCommands":[{"name":"test"}]
        }))
        .unwrap();
        assert!(matches!(commands, Update::AvailableCommandsUpdate {
            ref available_commands
        } if available_commands.len() == 1));
        let mode = Update::parse_value(json!({
            "sessionUpdate":"current_mode_update","currentModeId":"mode_🧭"
        }))
        .unwrap();
        assert!(
            matches!(mode, Update::CurrentModeUpdate { ref current_mode_id }
            if current_mode_id == "mode_🧭")
        );
        let unknown = Update::parse_value(json!({
            "sessionUpdate":"future_session_type",
            "unexpected":{"nested":[1,2,3]}
        }))
        .unwrap();
        assert!(
            matches!(unknown, Update::Unknown { ref session_update, ref raw }
            if session_update == "future_session_type" && raw["unexpected"]["nested"][2] == 3)
        );
    }

    #[test]
    fn kiro_acp_session_update_preserves_required_field_failure_precedence() {
        let cases = [
            (json!({}), "missing sessionUpdate discriminator"),
            (
                json!({"sessionUpdate":"user_message_chunk"}),
                "user_message_chunk is missing content",
            ),
            (
                json!({"sessionUpdate":"agent_message_chunk"}),
                "agent_message_chunk is missing content",
            ),
            (
                json!({"sessionUpdate":"agent_thought_chunk"}),
                "agent_thought_chunk is missing content",
            ),
            (
                json!({"sessionUpdate":"tool_call","title":"title"}),
                "tool_call is missing toolCallId",
            ),
            (
                json!({"sessionUpdate":"tool_call","toolCallId":"id"}),
                "tool_call is missing title",
            ),
            (
                json!({"sessionUpdate":"tool_call_update"}),
                "tool_call_update is missing toolCallId",
            ),
            (
                json!({"sessionUpdate":"plan"}),
                "plan update is missing entries",
            ),
            (
                json!({"sessionUpdate":"usage_update"}),
                "usage_update is missing used",
            ),
            (
                json!({"sessionUpdate":"usage_update","used":0}),
                "usage_update is missing size",
            ),
            (
                json!({"sessionUpdate":"available_commands_update","availableCommands":{}}),
                "available_commands_update is missing availableCommands",
            ),
            (
                json!({"sessionUpdate":"current_mode_update","currentModeId":123}),
                "current_mode_update is missing currentModeId",
            ),
        ];
        for (value, expected) in cases {
            let error = RuntimeKiroAcpSessionUpdate::parse_value(value.clone()).unwrap_err();
            assert!(error.to_string().contains(expected), "{value:?}: {error:#}");
        }
        let envelope = RuntimeKiroAcpEnvelope::parse(
            r#"{"jsonrpc":"2.0","method":"session/update","params":{"sessionId":"session_1","update":{"sessionUpdate":"usage_update","used":1,"size":5}}}"#
        ).unwrap();
        let notification = envelope.parse_session_notification().unwrap();
        assert_eq!(notification.session_id, "session_1");
        assert!(matches!(
            notification.update,
            RuntimeKiroAcpSessionUpdate::UsageUpdate {
                used: 1,
                size: 5,
                ..
            }
        ));
    }
}
