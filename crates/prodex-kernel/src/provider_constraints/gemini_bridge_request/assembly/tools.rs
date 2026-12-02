use super::super::super::gemini_request_json::{
    JsonOutput, member, string_body, string_has_non_space, write_sanitized_schema,
};
use crate::KernelError::{self, InvalidInput};
use crate::json_scan::raw::array_spans;

type Result<T> = std::result::Result<T, KernelError>;

#[derive(Default)]
struct Builtins<'a> {
    computer: Option<&'a [u8]>,
    code: bool,
    web: bool,
    url: bool,
}

impl<'a> Builtins<'a> {
    fn collect(&mut self, tool: &'a [u8]) {
        let kind = member(tool, b"type")
            .and_then(string_body)
            .unwrap_or_default();
        if self.computer.is_none()
            && (matches!(kind, b"computer" | b"computer_use" | b"computerUse")
                || kind.starts_with(b"computer_")
                || member(tool, b"computerUse").is_some())
        {
            self.computer = Some(tool);
        }
        self.code |= matches!(
            kind,
            b"code_interpreter" | b"code_execution" | b"codeExecution"
        ) || member(tool, b"codeExecution").is_some();
        self.web |= matches!(kind, b"web_search" | b"web_search_preview")
            || kind.starts_with(b"web_search_preview_");
        self.url |= matches!(
            kind,
            b"web_fetch" | b"url_context" | b"urlContext" | b"web_fetch_preview"
        ) || kind.starts_with(b"web_fetch_preview_")
            || member(tool, b"urlContext").is_some();
    }

    fn has_any(&self) -> bool {
        self.computer.is_some() || self.code || self.web || self.url
    }

    fn write(&self, output: &mut JsonOutput, start: usize) -> Result<()> {
        if let Some(computer) = self.computer {
            write_computer(output, computer)?;
        }
        for (present, fixture) in [
            (self.code, br#"{"codeExecution":{}}"#.as_slice()),
            (self.web, br#"{"googleSearch":{}}"#.as_slice()),
            (self.url, br#"{"urlContext":{}}"#.as_slice()),
        ] {
            if present {
                output.separator(start)?;
                output.append(fixture)?;
            }
        }
        Ok(())
    }
}

pub(super) fn write_tools(
    output: &mut JsonOutput,
    start: usize,
    original: &[u8],
    supplemental: Option<&[u8]>,
) -> Result<()> {
    let mut functions = Vec::new();
    let mut builtins = Builtins::default();
    if let Some(tools) = member(original, b"tools") {
        for entry in array_spans(tools, 0)? {
            let tool = &tools[entry?];
            builtins.collect(tool);
            if supplemental.is_none()
                && let Some(function) = member(tool, b"function")
            {
                functions.push(function);
            }
        }
    }
    if let Some(supplemental) = supplemental {
        for entry in array_spans(supplemental, 0)? {
            let tool = &supplemental[entry?];
            functions.push(member(tool, b"function").ok_or(InvalidInput)?);
        }
    }
    if !builtins.has_any() && functions.is_empty() {
        return Ok(());
    }
    output.field(start, b"\"tools\":[")?;
    let tools_start = output.position();
    builtins.write(output, tools_start)?;
    if !functions.is_empty() {
        output.separator(tools_start)?;
        output.append(b"{\"functionDeclarations\":[")?;
        let functions_start = output.position();
        for function in functions {
            output.separator(functions_start)?;
            write_function(output, function)?;
        }
        output.append(b"]}")?;
    }
    output.append(b"]")
}

fn write_computer(output: &mut JsonOutput, tool: &[u8]) -> Result<()> {
    let config = member(tool, b"computerUse")
        .or_else(|| member(tool, b"computer_use"))
        .unwrap_or(tool);
    let environment = member(config, b"environment")
        .filter(|value| string_has_non_space(value))
        .unwrap_or(b"\"ENVIRONMENT_BROWSER\"");
    let excluded = member(config, b"excludedPredefinedFunctions")
        .or_else(|| member(config, b"excluded_predefined_functions"))
        .filter(|value| *value != b"null");
    output.append(b"{\"computerUse\":{\"environment\":")?;
    output.append(environment)?;
    if let Some(excluded) = excluded {
        output.append(b",\"excludedPredefinedFunctions\":")?;
        output.append(excluded)?;
    }
    output.append(b"}}")
}

fn write_function(output: &mut JsonOutput, function: &[u8]) -> Result<()> {
    let name = member(function, b"name").ok_or(InvalidInput)?;
    let description = member(function, b"description").unwrap_or(b"\"\"");
    let parameters = member(function, b"parameters").ok_or(InvalidInput)?;
    output.append(b"{\"name\":")?;
    output.append(name)?;
    output.append(b",\"description\":")?;
    output.append(description)?;
    output.append(b",\"parameters\":")?;
    write_sanitized_schema(output, parameters, 0)?;
    output.append(b"}")
}
