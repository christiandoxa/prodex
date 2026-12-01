use crate::json_scan::raw::{last_member, last_members, string_body};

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
}
