use super::*;

pub(super) fn validate_tool_arguments(
    tool: &str,
    arguments: &Value,
) -> std::result::Result<(), String> {
    let Some(object) = arguments.as_object() else {
        return Err("tool arguments must be an object".to_string());
    };
    if let Some(definition) = TOOL_CATALOG
        .iter()
        .find(|definition| definition["name"] == tool)
    {
        let properties = &definition["inputSchema"]["properties"];
        if let Some(unknown) = object
            .keys()
            .find(|key| properties.get(key.as_str()).is_none())
        {
            return Err(format!("unknown tool argument: {unknown}"));
        }
    }
    Ok(())
}

static TOOL_CATALOG: std::sync::LazyLock<Vec<Value>> = std::sync::LazyLock::new(|| {
    serde_json::from_str(include_str!("tool_catalog.json"))
        .expect("valid built-in MCP tool catalog")
});

pub(super) fn tools(mode: SuperExposeMode, optional_tools: &ExposeOptionalTools) -> Vec<Value> {
    let mut tools: Vec<_> = TOOL_CATALOG
        .iter()
        .filter(|tool| !mode.exec_only() || tool["name"] == "prodex_super_exec")
        .cloned()
        .collect();
    for tool in &mut tools {
        match tool["name"].as_str() {
            Some("prodex_super_events") => {
                tool["inputSchema"]["properties"]["limit"]["maximum"] = json!(MCP_MAX_EVENT_PAGE);
            }
            Some("prodex_super_exec") => {
                let ids = optional_tools.available_ids();
                let mut description = tool["description"]
                    .as_str()
                    .expect("the built-in exec tool has a description")
                    .to_owned();
                if ids.is_empty() {
                    description.push_str(
                        " No validated Prodex optional-tool aliases are active for this endpoint.",
                    );
                } else {
                    let mut aliases = Vec::new();
                    for id in ids {
                        aliases.push(format!("optional:{id}"));
                        if id == "playwright-mcp" {
                            aliases.push("optional:playwright".to_owned());
                        }
                    }
                    description
                        .push_str(" Validated optional-tool aliases available at endpoint start: ");
                    description.push_str(&aliases.join(", "));
                    description.push_str(". Prefer these aliases over guessing PATH locations.");
                }
                tool["description"] = json!(description);
                tool["_meta"] = json!({"prodex/optionalTools": optional_tools.public_manifest()});
            }
            _ => {}
        }
    }
    tools
}

pub(super) fn required_run_id(arguments: &Value) -> std::result::Result<String, String> {
    let value = required_string(arguments, "run_id", 128)?;
    if value.strip_prefix("spr_").is_some_and(|suffix| {
        suffix
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-'))
    }) {
        Ok(value)
    } else {
        Err("run_id is invalid".to_string())
    }
}

pub(super) fn required_string(
    arguments: &Value,
    name: &str,
    max_bytes: usize,
) -> std::result::Result<String, String> {
    let Some(value) = arguments.get(name).and_then(Value::as_str) else {
        return Err(format!("{name} is required"));
    };
    if value.is_empty() || value.len() > max_bytes {
        return Err(format!("{name} is empty or too large"));
    }
    Ok(value.to_string())
}

pub(super) fn value_u64(value: &Value) -> std::result::Result<u64, String> {
    value
        .as_u64()
        .ok_or_else(|| "value must be a non-negative integer".to_string())
}

pub(super) fn value_usize(value: &Value) -> std::result::Result<usize, String> {
    usize::try_from(value_u64(value)?).map_err(|_| "integer is too large".to_string())
}

pub(super) fn optional_process_id(arguments: &Value) -> std::result::Result<Option<u32>, String> {
    let Some(value) = arguments.get("prodex_pid") else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    value
        .as_u64()
        .and_then(|value| u32::try_from(value).ok())
        .filter(|value| *value > 0)
        .map(Some)
        .ok_or_else(|| "prodex_pid is invalid".to_string())
}

pub(super) fn optional_string(
    arguments: &Value,
    name: &str,
    max_bytes: usize,
) -> std::result::Result<Option<String>, String> {
    let Some(value) = arguments.get(name) else {
        return Ok(None);
    };
    if value.is_null() {
        return Ok(None);
    }
    let Some(value) = value.as_str() else {
        return Err(format!("{name} must be a string"));
    };
    if !super::super::bounded_text_valid(value, max_bytes) {
        return Err(format!("{name} is empty or too large"));
    }
    Ok(Some(value.to_string()))
}

pub(super) fn normalized_thread_id(
    arguments: &Value,
) -> std::result::Result<Option<String>, String> {
    optional_string(arguments, "thread_id", 128)?.map_or(Ok(None), |thread_id| {
        Uuid::parse_str(&thread_id)
            .map(|thread_id| Some(thread_id.to_string()))
            .map_err(|_| "thread_id is invalid".to_string())
    })
}

pub(super) fn session_binding_key(
    instance_id: &str,
    prodex_pid: Option<u32>,
    thread_id: Option<&str>,
) -> String {
    format!(
        "{instance_id}:pid={}:thread={}",
        prodex_pid.map_or_else(|| "*".to_string(), |pid| pid.to_string()),
        thread_id.unwrap_or("*")
    )
}

#[cfg(test)]
#[path = "tool_catalog_tests.rs"]
mod catalog_tests;
