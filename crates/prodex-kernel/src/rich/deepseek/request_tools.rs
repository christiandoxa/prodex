use crate::{
    KernelError,
    json_scan::raw::{array_entries, last_member, last_members, object_members, string_body},
};

use super::super::history::validated_nonblank_string;
use super::request_shape::ShapeIssue;

fn tool_name(tool: &str) -> Option<&str> {
    let [name, function] = last_members(tool, ["name", "function"]);
    name.filter(|name| string_body(name).is_some())
        .or_else(|| function.and_then(|function| last_member(function, "name")))
        .filter(|name| validated_nonblank_string(name))
}

pub(super) fn tool_choice(root: &str) -> ShapeIssue<'_> {
    let Some(choice) = last_member(root, "tool_choice") else {
        return (0, None);
    };
    if let Some(name) = string_body(choice) {
        return if matches!(name, "auto" | "none" | "required") {
            (0, None)
        } else {
            (1, Some(choice))
        };
    }
    if !choice.starts_with('{') {
        return (2, None);
    }
    let kind = last_member(choice, "type");
    if kind
        .and_then(string_body)
        .is_some_and(|kind| kind == "function" || kind.starts_with("mcp"))
    {
        return (if tool_name(choice).is_some() { 0 } else { 3 }, None);
    }
    (4, kind)
}

pub(super) fn web_search_tool_kind(kind: &str) -> bool {
    matches!(kind, "web_search" | "web_search_preview") || kind.starts_with("web_search_preview_")
}

fn supported_tool_kind(kind: &str, gemini: bool) -> bool {
    if matches!(kind, "function" | "custom" | "namespace" | "tool_search")
        || kind.starts_with("mcp")
        || web_search_tool_kind(kind)
    {
        return true;
    }
    gemini
        && (matches!(
            kind,
            "web_fetch"
                | "url_context"
                | "urlContext"
                | "web_fetch_preview"
                | "code_interpreter"
                | "code_execution"
                | "codeExecution"
                | "computer"
                | "computer_use"
                | "computerUse"
                | "computer_use_preview"
        ) || kind.starts_with("web_fetch_preview_")
            || kind.starts_with("computer_"))
}

fn invalid_string(value: Option<&str>) -> bool {
    value.is_some_and(|value| string_body(value).is_none())
}

fn invalid_boolean(value: Option<&str>) -> bool {
    value.is_some_and(|value| !matches!(value, "true" | "false"))
}

fn namespace_issue(tool: &str) -> Result<Option<ShapeIssue<'_>>, KernelError> {
    let [name, tools] = last_members(tool, ["name", "tools"]);
    let Some(name) = name.filter(|name| validated_nonblank_string(name)) else {
        return Ok(Some((12, None)));
    };
    let Some(tools) = tools.filter(|tools| tools.starts_with('[')) else {
        return Ok(Some((13, Some(name))));
    };
    let mut tools = array_entries(tools, 0)?;
    let Some(first) = tools.next() else {
        return Ok(Some((14, Some(name))));
    };
    for tool in std::iter::once(first).chain(tools) {
        let tool = tool?;
        if !tool.starts_with('{') {
            return Ok(Some((15, Some(name))));
        }
        let [description, strict, kind, function_name] =
            last_members(tool, ["description", "strict", "type", "name"]);
        if invalid_string(description) {
            return Ok(Some((16, Some(name))));
        }
        if invalid_boolean(strict) {
            return Ok(Some((17, Some(name))));
        }
        if kind.and_then(string_body) != Some("function") {
            return Ok(Some((18, Some(name))));
        }
        if !function_name.is_some_and(validated_nonblank_string) {
            return Ok(Some((19, Some(name))));
        }
    }
    Ok(None)
}

fn mcp_toolset_issue(tool: &str) -> Option<ShapeIssue<'_>> {
    let [allowed, configs] = last_members(tool, ["allowed_tools", "configs"]);
    if allowed.is_none() && configs.is_none() {
        return None;
    }
    let server = last_members(
        tool,
        ["mcp_server_name", "server_label", "server_name", "name"],
    )
    .into_iter()
    .flatten()
    .find(|name| validated_nonblank_string(name));
    let Some(server) = server else {
        return Some((22, None));
    };
    if allowed
        .and_then(|value| array_entries(value, 0).ok())
        .is_some_and(|mut entries| entries.any(|entry| entry.is_ok_and(validated_nonblank_string)))
    {
        return None;
    }
    let default_enabled = last_member(tool, "default_config")
        .and_then(|config| last_member(config, "enabled"))
        != Some("false");
    let enabled = configs
        .and_then(|value| object_members(value, 0).ok())
        .is_some_and(|mut entries| {
            entries.any(|entry| {
                entry.is_ok_and(|(_, config)| match last_member(config, "enabled") {
                    Some("true") => true,
                    Some("false") => false,
                    _ => default_enabled,
                })
            })
        });
    (!enabled).then_some((23, Some(server)))
}

fn mcp_function_issue(tool: &str) -> Option<ShapeIssue<'_>> {
    let [
        name,
        parameters,
        parameters_json_schema,
        input_schema,
        schema,
    ] = last_members(
        tool,
        [
            "name",
            "parameters",
            "parametersJsonSchema",
            "input_schema",
            "schema",
        ],
    );
    let Some(name) = name.filter(|name| validated_nonblank_string(name)) else {
        return Some((20, None));
    };
    [parameters, parameters_json_schema, input_schema, schema]
        .into_iter()
        .all(|schema| schema.is_none())
        .then_some((21, Some(name)))
}

fn tool_issue(tool: &str, gemini: bool) -> Result<Option<ShapeIssue<'_>>, KernelError> {
    if !tool.starts_with('{') {
        return Ok(Some((2, None)));
    }
    let [kind, description, function, strict, format] = last_members(
        tool,
        ["type", "description", "function", "strict", "format"],
    );
    let Some(kind) = kind else {
        return Ok(None);
    };
    let Some(kind_name) = string_body(kind) else {
        return Ok(None);
    };
    if !supported_tool_kind(kind_name, gemini) {
        return Ok(Some((3, Some(kind))));
    }
    if invalid_string(description) {
        return Ok(Some((4, None)));
    }
    if let Some(function) = function.filter(|function| function.starts_with('{')) {
        let [description, strict] = last_members(function, ["description", "strict"]);
        if invalid_string(description) {
            return Ok(Some((5, None)));
        }
        if invalid_boolean(strict) {
            return Ok(Some((6, None)));
        }
    }
    if invalid_boolean(strict) {
        return Ok(Some((7, None)));
    }
    if matches!(kind_name, "function" | "custom") && tool_name(tool).is_none() {
        return Ok(Some((8, Some(kind))));
    }
    if kind_name == "custom" {
        if strict == Some("true") {
            return Ok(Some((9, None)));
        }
        if let Some(format) = format {
            if !format.starts_with('{') {
                return Ok(Some((10, None)));
            }
            if invalid_string(last_member(format, "type")) {
                return Ok(Some((11, None)));
            }
        }
    }
    match kind_name {
        "namespace" => namespace_issue(tool),
        "mcp" | "mcp_toolset" => Ok(mcp_toolset_issue(tool)),
        kind if kind.starts_with("mcp") => Ok(mcp_function_issue(tool)),
        _ => Ok(None),
    }
}

pub(super) fn tools_shape(root: &str, gemini: bool) -> Result<ShapeIssue<'_>, KernelError> {
    let Some(tools) = last_member(root, "tools") else {
        return Ok((0, None));
    };
    if !tools.starts_with('[') {
        return Ok((1, None));
    }
    for tool in array_entries(tools, 0)? {
        if let Some(issue) = tool_issue(tool?, gemini)? {
            return Ok(issue);
        }
    }
    Ok((0, None))
}

#[cfg(test)]
mod tests {
    use super::super::{DeepSeekRequestPolicyOperation, deepseek_request_policy};

    #[test]
    fn tool_choice_keeps_thinking_bypass_and_name_precedence() {
        use DeepSeekRequestPolicyOperation::ToolChoice;
        assert_eq!(
            deepseek_request_policy(ToolChoice, "{", true, 0)
                .unwrap()
                .tag,
            0
        );
        let blank =
            r#"{"tool_choice":{"type":"function","name":"\u3000","function":{"name":"nested"}}}"#;
        assert_eq!(
            deepseek_request_policy(ToolChoice, blank, false, 0)
                .unwrap()
                .tag,
            3
        );
        let nested =
            r#"{"tool_choice":{"type":"mcp_fixture","name":false,"function":{"name":"nested"}}}"#;
        assert_eq!(
            deepseek_request_policy(ToolChoice, nested, false, 0)
                .unwrap()
                .tag,
            0
        );
    }

    #[test]
    fn tool_choice_keeps_original_detail_token() {
        use DeepSeekRequestPolicyOperation::ToolChoice;
        let raw = r#" {"tool_choice":{"type":{"source":"\u0061"}}}"#;
        let plan = deepseek_request_policy(ToolChoice, raw, false, 0).unwrap();
        assert_eq!(plan.tag, 4);
        assert_eq!(
            &raw[plan.detail_start.unwrap()..plan.detail_end.unwrap()],
            r#"{"source":"\u0061"}"#
        );
    }

    #[test]
    fn tools_shape_keeps_first_namespace_issue_and_raw_name() {
        use DeepSeekRequestPolicyOperation::ToolsShape;
        let raw = r#" {"tools":[{"type":"namespace","name":"\u006e",
            "tools":[{"type":"function","name":"lookup","strict":null},null]},
            {"type":"unavailable"}]}"#;
        let plan = deepseek_request_policy(ToolsShape, raw, false, 0).unwrap();
        assert_eq!(plan.tag, 17);
        assert_eq!(
            &raw[plan.detail_start.unwrap()..plan.detail_end.unwrap()],
            r#""\u006e""#
        );
    }

    #[test]
    fn tools_shape_keeps_mcp_defaults_and_gemini_kind_gate() {
        use DeepSeekRequestPolicyOperation::ToolsShape;
        let disabled = r#"{"tools":[{"type":"mcp","mcp_server_name":"fixture",
            "default_config":{"enabled":false},"allowed_tools":[""],
            "configs":{"lookup":null}}]}"#;
        let enabled = r#"{"tools":[{"type":"mcp","mcp_server_name":"fixture",
            "default_config":{"enabled":false},"allowed_tools":[""],
            "configs":{"lookup":{"enabled":true}}}]}"#;
        assert_eq!(
            deepseek_request_policy(ToolsShape, disabled, false, 0)
                .unwrap()
                .tag,
            23
        );
        assert_eq!(
            deepseek_request_policy(ToolsShape, enabled, false, 0)
                .unwrap()
                .tag,
            0
        );

        let gemini_kind = r#"{"tools":[{"type":"web_fetch_preview_fixture"}]}"#;
        assert_eq!(
            deepseek_request_policy(ToolsShape, gemini_kind, false, 0)
                .unwrap()
                .tag,
            3
        );
        assert_eq!(
            deepseek_request_policy(ToolsShape, gemini_kind, true, 0)
                .unwrap()
                .tag,
            0
        );
    }
}
