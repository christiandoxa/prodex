use crate::KernelError;
#[path = "super_expose/tunnel.rs"]
mod tunnel;
pub use tunnel::super_expose_tunnel_supported_version;

const SUPER_EXPOSE_MAX_NAME_BYTES: usize = 128;
const SUPER_EXPOSE_MAX_CONCURRENCY_PRESETS: usize = 32;

#[cfg(test)]
#[path = "super_expose/tests.rs"]
mod concurrency_tests;
#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuperExposeMethod {
    Unknown = 0,
    Initialize = 1,
    Ping = 2,
    ToolsList = 3,
    ToolsCall = 4,
    Notification = 5,
    ServerDiscover = 6,
}

#[repr(i64)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuperExposeTool {
    Unknown = 0,
    Start = 1,
    Status = 2,
    Result = 3,
    Cancel = 4,
    List = 5,
    Exec = 6,
    Events = 7,
    SessionPromptWrite = 8,
    SessionPreempt = 9,
    SessionOutputRead = 10,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SuperExposeRoute {
    pub method: SuperExposeMethod,
    pub tool: SuperExposeTool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SuperExposeConcurrencyChoice {
    Default,
    Preset(u16),
    Custom,
}

impl SuperExposeMethod {
    fn from_name(name: &str) -> Self {
        match name {
            "initialize" => Self::Initialize,
            "ping" => Self::Ping,
            "tools/list" => Self::ToolsList,
            "tools/call" => Self::ToolsCall,
            "notifications/initialized" | "notifications/cancelled" => Self::Notification,
            "server/discover" => Self::ServerDiscover,
            _ => Self::Unknown,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Initialize => "initialize",
            Self::Ping => "ping",
            Self::ToolsList => "tools_list",
            Self::ToolsCall => "tools_call",
            Self::Notification => "notification",
            Self::ServerDiscover => "server_discover",
        }
    }
}

impl SuperExposeTool {
    fn from_name(name: &str) -> Self {
        match name {
            "prodex_super_start" => Self::Start,
            "prodex_super_status" => Self::Status,
            "prodex_super_result" => Self::Result,
            "prodex_super_cancel" => Self::Cancel,
            "prodex_super_list" => Self::List,
            "prodex_super_exec" => Self::Exec,
            "prodex_super_events" => Self::Events,
            "prodex_session_prompt_write" => Self::SessionPromptWrite,
            "prodex_session_preempt" => Self::SessionPreempt,
            "prodex_session_output_read" => Self::SessionOutputRead,
            _ => Self::Unknown,
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Self::Unknown => "unknown",
            Self::Start => "start",
            Self::Status => "status",
            Self::Result => "result",
            Self::Cancel => "cancel",
            Self::List => "list",
            Self::Exec => "exec",
            Self::Events => "events",
            Self::SessionPromptWrite => "session_prompt_write",
            Self::SessionPreempt => "session_preempt",
            Self::SessionOutputRead => "session_output_read",
        }
    }
}

pub fn super_expose_route(
    method: &str,
    tool: Option<&str>,
) -> Result<SuperExposeRoute, KernelError> {
    let tool = tool.unwrap_or_default();
    if method.len() > SUPER_EXPOSE_MAX_NAME_BYTES || tool.len() > SUPER_EXPOSE_MAX_NAME_BYTES {
        return Err(KernelError::InvalidInput);
    }
    Ok(SuperExposeRoute {
        method: SuperExposeMethod::from_name(method),
        tool: SuperExposeTool::from_name(tool),
    })
}

pub fn super_expose_tool_allowed(exec_only: bool, tool: &str) -> Result<bool, KernelError> {
    if tool.len() > SUPER_EXPOSE_MAX_NAME_BYTES {
        return Err(KernelError::InvalidInput);
    }
    let tool = SuperExposeTool::from_name(tool);
    Ok(if exec_only {
        tool == SuperExposeTool::Exec
    } else {
        tool != SuperExposeTool::Unknown
    })
}

pub fn super_expose_concurrency_plan(
    default_value: u16,
    presets: &[u16],
    hard_max: u16,
    selected_index: Option<usize>,
) -> Result<
    (
        Vec<SuperExposeConcurrencyChoice>,
        Option<SuperExposeConcurrencyChoice>,
    ),
    KernelError,
> {
    if !(1..=hard_max).contains(&default_value)
        || presets.len() > SUPER_EXPOSE_MAX_CONCURRENCY_PRESETS
        || selected_index.is_some_and(|index| index >= presets.len() + 2)
        || presets.iter().enumerate().any(|(index, preset)| {
            !(1..=hard_max).contains(preset) || presets[..index].contains(preset)
        })
    {
        return Err(KernelError::InvalidInput);
    }
    let mut choices = Vec::with_capacity(presets.len() + 2);
    choices.push(SuperExposeConcurrencyChoice::Default);
    choices.extend(
        presets
            .iter()
            .copied()
            .map(SuperExposeConcurrencyChoice::Preset),
    );
    choices.push(SuperExposeConcurrencyChoice::Custom);
    let selected = selected_index.and_then(|index| choices.get(index).copied());
    Ok((choices, selected))
}

#[cfg(test)]
#[path = "super_expose/protocol_tests.rs"]
mod protocol_policy_tests;
