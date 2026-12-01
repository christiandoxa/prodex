use super::*;

#[test]
fn token_output_rate_requires_tokens_and_generation_time() {
    assert_eq!(token_output_rate(0, 1000), None);
    assert_eq!(token_output_rate(100, 0), None);
    assert_eq!(token_output_rate(100, 2000), Some(50.0));
}

#[test]
fn token_number_policy_preserves_text_and_json_event_values() {
    let expected = InfoTokenUsageEvent {
        timestamp: "fixture".to_string(),
        request: Some(0),
        profile: "pool beta".to_string(),
        transport: String::new(),
        source: "unknown".to_string(),
        input_tokens: u64::MAX,
        cached_input_tokens: 0,
        output_tokens: 15,
        reasoning_tokens: 0,
        generation_ms: Some(1000),
        output_tokens_per_second: Some(15.0),
    };
    let text = "[fixture] token_usage input_tokens=+18446744073709551615 cached_input_tokens=18446744073709551616 output_tokens=+15 reasoning_tokens=-1 request=+0 generation_ms=1000 output_tokens_per_second=.1 profile=\"pool beta\" transport=\"\"";
    let json = serde_json::json!({"timestamp": "fixture", "event": "token_usage", "fields": {
        "input_tokens": u64::MAX, "cached_input_tokens": "18446744073709551616", "output_tokens": "+15",
        "reasoning_tokens": false, "request": "+0", "generation_ms": 1000,
        "output_tokens_per_second": ".1", "profile": "pool beta", "transport": ""
    }}).to_string();
    for line in [text, &json] {
        assert_eq!(
            info_token_usage_event_from_line(line),
            Some(expected.clone())
        );
    }
}

#[test]
fn token_number_policy_distinguishes_completed_and_progress_requirements() {
    for line in [
        "token_usage",
        "token_usage input_tokens=bad",
        "token_usage input_tokens=1 output_tokens=bad",
    ] {
        assert_eq!(info_token_usage_event_from_line(line), None);
    }
    let expected = InfoTokenUsageEvent {
        profile: "unknown".into(),
        transport: "unknown".into(),
        source: "unknown".into(),
        input_tokens: 1,
        ..InfoTokenUsageEvent::default()
    };
    assert_eq!(
        info_token_usage_event_from_line("token_usage input_tokens=1"),
        Some(expected)
    );
    for input in ["", " input_tokens=bad"] {
        let line = format!("token_usage_progress{input} output_tokens=0 generation_ms=1");
        assert_eq!(
            info_token_usage_progress_event_from_line(&line),
            Some(InfoTokenUsageEvent {
                profile: "unknown".into(),
                transport: "unknown".into(),
                source: "unknown".into(),
                generation_ms: Some(1),
                ..InfoTokenUsageEvent::default()
            })
        );
    }
    for line in [
        "token_usage_progress input_tokens=1",
        "token_usage_progress output_tokens=bad",
    ] {
        assert_eq!(info_token_usage_progress_event_from_line(line), None);
    }
}

#[test]
fn token_number_policy_preserves_rate_rounding_at_the_event_boundary() {
    for (text, valid) in [
        (".1", true),
        ("+1.", true),
        ("1e+308", true),
        ("5e-324", true),
        ("1e-324", false),
        ("2.4703282292062327e-324", false),
        ("2.4703282292062328e-324", true),
        ("1.7976931348623158e308", true),
        ("1.7976931348623159e308", false),
        ("1e-99999999999999999", false),
        ("1e99999999999999999", false),
        ("0e99999", false),
        ("+0", false),
        ("-0", false),
        ("-1", false),
        ("1_0", false),
        (" 1", false),
        ("1 ", false),
        ("1\0", false),
        ("NaN", false),
        ("infinity", false),
        ("0x1p0", false),
        ("1e+", false),
        ("1..0", false),
    ] {
        let event = event_with_reported_output_rate(text);
        assert_eq!(event.generation_ms, valid.then_some(1000), "{text:?}");
        assert_eq!(
            event.output_tokens_per_second,
            valid.then_some(15.0),
            "{text:?}"
        );
    }
    let zeros = "0".repeat(2048);
    for text in [format!("1{zeros}e-2048"), format!(".{zeros}1e2049")] {
        let event = event_with_reported_output_rate(&text);
        assert_eq!(event.output_tokens_per_second, Some(15.0));
    }
}

#[test]
fn token_number_policy_preserves_exact_rounding_thresholds() {
    let zero_tie_digits = concat!(
        "24703282292062327208828439643411068618252990130716238221279284125033775363510437",
        "59326499181808179961898982823477228588654633283551779698981993873980053909390631",
        "50356595155702263922908583924491051844359318028499365361525003193704576782492193",
        "65623669863658480757001585769269903706311928279558551332927834338409351978015531",
        "24659726357957462276646527282722005637400648549997709659947045402082816622623785",
        "73934507363390079677619305775067401763246736009689513405355374585166611342237666",
        "78604162159680461914467291840300530057530849048765391711386591646239524912623653",
        "88187963623937328042389101867234849766823508986338858792562830275599565752445550",
        "72551893136908362547791869486679949683240497058210285131854513962138377228261454",
        "3769341253209859132766723632812",
    );
    let infinity_tie_digits = concat!(
        "17976931348623158079372897140530341507993413271003782693617377898044496829276475",
        "09466490179775872070963302864166928879109465555478519404026306574886715058206819",
        "08902000708383676273854845817711531764475730270069855571366959622842914819860834",
        "93647529271907416844436551070434271155969950809304288017790417449779",
    );
    for (digits, suffix, expected) in [
        (zero_tie_digits, "4e-1075", None),
        (zero_tie_digits, "5e-1075", None),
        (zero_tie_digits, "6e-1075", Some(15.0)),
        (infinity_tie_digits, "1", Some(15.0)),
        (infinity_tie_digits, "2", None),
        (infinity_tie_digits, "3", None),
    ] {
        let event = event_with_reported_output_rate(&format!("{digits}{suffix}"));
        assert_eq!(event.output_tokens_per_second, expected, "{suffix}");
    }
}

fn event_with_reported_output_rate(rate: &str) -> InfoTokenUsageEvent {
    let line = serde_json::json!({"event": "token_usage", "fields": {
        "input_tokens": 1, "output_tokens": 15, "generation_ms": 1000, "output_tokens_per_second": rate,
    }}).to_string();
    info_token_usage_event_from_line(&line).unwrap()
}
