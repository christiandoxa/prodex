use crate::{MojoError, json_scan::output::JsonOutput};

use super::{DeepSeekKernelInput, DeepSeekKernelOperation};

pub(super) fn write_prompt_message(
    output: &mut JsonOutput,
    input: DeepSeekKernelInput<'_>,
) -> Result<(), MojoError> {
    let role = match input.operation {
        DeepSeekKernelOperation::SystemMessage => "system",
        DeepSeekKernelOperation::UserMessage => "user",
        _ => return Err(MojoError::InvalidInput),
    };
    output.append(br#"{"role":"#)?;
    output.quoted(role)?;
    output.append(br#","content":"#)?;
    output.quoted(input.content.unwrap_or_default())?;
    output.append(b"}")
}

#[cfg(test)]
mod tests {
    use super::super::deepseek_kernel;
    use super::*;

    #[test]
    fn fixed_role_messages_keep_absent_and_literal_null_content() {
        let mut input = DeepSeekKernelInput::new(DeepSeekKernelOperation::SystemMessage);
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"{"role":"system","content":""}"#
        );

        input.operation = DeepSeekKernelOperation::UserMessage;
        input.content = Some("null");
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            br#"{"role":"user","content":"null"}"#
        );

        input.content = Some("雪\n\"text\"\u{0000}");
        assert_eq!(
            deepseek_kernel(input).unwrap(),
            "{\"role\":\"user\",\"content\":\"雪\\n\\\"text\\\"\\u0000\"}".as_bytes(),
        );
    }
}
