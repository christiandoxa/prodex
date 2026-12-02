use super::*;

fn part<'a>(keys: &'a [&'a str]) -> GeminiSimplePartInput<'a> {
    GeminiSimplePartInput {
        keys: Some(keys),
        text_present: false,
        text_is_string: false,
        thought: false,
        function_call_present: false,
        function_call_is_object: false,
        function_name: None,
    }
}

#[test]
fn simple_response_plan_distinguishes_shortcuts_ordered_calls_and_late_rejection() {
    assert_eq!(
        plan_gemini_simple_response(&[]),
        Ok(GeminiSimpleResponsePlan::MessageOnly)
    );
    let keys = ["text", "thought"];
    let mut text = part(&keys);
    text.text_present = true;
    text.text_is_string = true;
    assert_eq!(
        plan_gemini_simple_response(&[text]),
        Ok(GeminiSimpleResponsePlan::MessageOnly)
    );
    let call_keys = ["functionCall"];
    let extra_keys = ["functionCall", "extra"];
    let mut call = part(&call_keys);
    call.function_call_present = true;
    call.function_call_is_object = true;
    call.function_name = Some("\u{2003}tool\u{a0}");
    let mut extra = part(&extra_keys);
    extra.function_call_present = true;
    extra.function_call_is_object = true;
    extra.function_name = Some("other");
    assert_eq!(
        plan_gemini_simple_response(&[call, extra]),
        Ok(GeminiSimpleResponsePlan::CheckParts(vec![
            GeminiSimplePartAction::CheckCall,
            GeminiSimplePartAction::CheckCallThenReject,
        ]))
    );
    let mut empty_name = part(&call_keys);
    empty_name.function_call_present = true;
    empty_name.function_call_is_object = true;
    empty_name.function_name = Some("\u{2003}\u{a0}");
    assert_eq!(
        plan_gemini_simple_response(&[empty_name]),
        Ok(GeminiSimpleResponsePlan::CheckParts(vec![
            GeminiSimplePartAction::Reject
        ]))
    );
}

#[test]
fn simple_response_plan_rejects_inconsistent_part_facts() {
    let keys = ["functionCall"];
    for invalid in [
        GeminiSimplePartInput {
            keys: None,
            thought: true,
            ..part(&keys)
        },
        GeminiSimplePartInput {
            text_is_string: true,
            ..part(&keys)
        },
        GeminiSimplePartInput {
            function_call_is_object: true,
            ..part(&keys)
        },
        GeminiSimplePartInput {
            function_name: Some("tool"),
            ..part(&keys)
        },
    ] {
        assert_eq!(
            plan_gemini_simple_response(&[part(&keys), invalid]),
            Err(KernelError::InvalidInput)
        );
    }
}

#[test]
fn simple_response_plan_handles_large_part_batches_without_a_new_count_cap() {
    let keys = ["functionCall"];
    let inputs = (0..65_537)
        .map(|_| {
            let mut call = part(&keys);
            call.function_call_present = true;
            call.function_call_is_object = true;
            call.function_name = Some("tool");
            call
        })
        .collect::<Vec<_>>();
    assert_eq!(
        plan_gemini_simple_response(&inputs),
        Ok(GeminiSimpleResponsePlan::CheckParts(
            vec![GeminiSimplePartAction::CheckCall; 65_537]
        ))
    );
}
