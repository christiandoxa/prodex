use super::{ensure_rich_abi, mojo_mut_pointer_address};
use crate::MojoError;
#[path = "super_expose/origin.rs"]
mod origin;
pub use origin::{SuperExposeParsedOriginUrl, super_expose_origin_allowed};

#[path = "super_expose/tunnel.rs"]
mod tunnel;
pub use tunnel::{super_expose_tunnel_id_valid, super_expose_tunnel_supported_version};

const SUPER_EXPOSE_ABI_VERSION: i64 = 1;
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

pub fn super_expose_route(method: &str, tool: Option<&str>) -> Result<SuperExposeRoute, MojoError> {
    let tool = tool.unwrap_or_default();
    if method.len() > SUPER_EXPOSE_MAX_NAME_BYTES || tool.len() > SUPER_EXPOSE_MAX_NAME_BYTES {
        return Err(MojoError::InvalidInput);
    }
    Ok(SuperExposeRoute {
        method: SuperExposeMethod::from_name(method),
        tool: SuperExposeTool::from_name(tool),
    })
}

pub fn super_expose_tool_allowed(exec_only: bool, tool: &str) -> Result<bool, MojoError> {
    if tool.len() > SUPER_EXPOSE_MAX_NAME_BYTES {
        return Err(MojoError::InvalidInput);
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
    MojoError,
> {
    if !(1..=hard_max).contains(&default_value)
        || presets.len() > SUPER_EXPOSE_MAX_CONCURRENCY_PRESETS
        || selected_index.is_some_and(|index| index >= presets.len() + 2)
        || presets.iter().enumerate().any(|(index, preset)| {
            !(1..=hard_max).contains(preset) || presets[..index].contains(preset)
        })
    {
        return Err(MojoError::InvalidInput);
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

unsafe extern "C" {
    fn prodex_mojo_super_expose_media_header_v1(
        abi_version: i64,
        kind: i64,
        present: i64,
        address: u64,
        length: i64,
        output_address: u64,
    ) -> i64;
    fn prodex_mojo_super_expose_json_nesting_v1(
        abi_version: i64,
        address: u64,
        length: i64,
        limit: i64,
        output_address: u64,
    ) -> i64;
}

fn super_expose_status(status: i64) -> Result<(), MojoError> {
    match status {
        0 => Ok(()),
        1 | 2 => Err(MojoError::InvalidInput),
        4 => Err(MojoError::AbiMismatch),
        _ => Err(MojoError::InvalidOutput),
    }
}

fn optional_string_parts(value: Option<&str>) -> Result<(i64, u64, i64), MojoError> {
    match value {
        Some(value) => Ok((
            1,
            value.as_ptr() as usize as u64,
            i64::try_from(value.len()).map_err(|_| MojoError::InvalidInput)?,
        )),
        None => Ok((0, 0, 0)),
    }
}

fn bool_output(value: i64) -> Result<bool, MojoError> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(MojoError::InvalidOutput),
    }
}

fn media_header_allowed(kind: i64, value: Option<&str>) -> Result<bool, MojoError> {
    ensure_rich_abi()?;
    let value = optional_string_parts(value)?;
    let mut output = 0_i64;
    super_expose_status(unsafe {
        prodex_mojo_super_expose_media_header_v1(
            SUPER_EXPOSE_ABI_VERSION,
            kind,
            value.0,
            value.1,
            value.2,
            mojo_mut_pointer_address(&mut output),
        )
    })?;
    bool_output(output)
}

pub fn super_expose_content_type_allowed(value: Option<&str>) -> Result<bool, MojoError> {
    media_header_allowed(0, value)
}

pub fn super_expose_accept_allowed(value: Option<&str>) -> Result<bool, MojoError> {
    media_header_allowed(1, value)
}

pub fn super_expose_json_nesting_within_limit(
    body: &[u8],
    limit: usize,
) -> Result<bool, MojoError> {
    ensure_rich_abi()?;
    let mut output = 0_i64;
    super_expose_status(unsafe {
        prodex_mojo_super_expose_json_nesting_v1(
            SUPER_EXPOSE_ABI_VERSION,
            body.as_ptr() as usize as u64,
            i64::try_from(body.len()).map_err(|_| MojoError::InvalidInput)?,
            i64::try_from(limit).map_err(|_| MojoError::InvalidInput)?,
            mojo_mut_pointer_address(&mut output),
        )
    })?;
    bool_output(output)
}

#[cfg(test)]
#[path = "super_expose/protocol_tests.rs"]
mod protocol_policy_tests;
