use super::*;

fn text<'a>(
    format: OperationalDetailFormat,
    original: &'a str,
    prepared: &'a str,
) -> OperationalDetailText<'a> {
    OperationalDetailText {
        label: "value",
        format,
        original,
        prepared,
    }
}

#[test]
fn detail_renderer_keeps_order_raw_visibility_and_format_specific_sentinels() {
    use OperationalDetailFormat::{Endpoint, Percent, Plain};
    let fields = [
        text(Plain, "raw", "-"),
        text(Percent, "-", "-"),
        text(Endpoint, "raw", "/responses"),
        text(Plain, "a\u{85}b", "hidden"),
        text(Percent, " ", ""),
        text(Plain, "é", "é"),
    ];
    assert_eq!(
        render_operational_details("Event", &fields),
        Ok("Event  value=-% · value=/responses · value=% · value=é".into())
    );
    assert_eq!(
        render_operational_details("Event", &[text(Plain, "", "unused")]),
        Ok("Event".into())
    );
    assert_eq!(render_operational_details("", &[]), Ok(String::new()));
}

#[test]
fn detail_renderer_applies_scalar_limits_without_changing_prepared_text() {
    let unicode = format!("{}e\u{301}", "é".repeat(191));
    let number = "7".repeat(33);
    assert_eq!(
        render_operational_details(
            "Event",
            &[
                text(OperationalDetailFormat::Plain, "raw", &unicode),
                text(OperationalDetailFormat::Percent, "raw", &number),
            ]
        ),
        Ok(format!(
            "Event  value={}e… · value={}…%",
            "é".repeat(191),
            "7".repeat(32)
        ))
    );
    assert_eq!(
        render_operational_details("Event", &[text(OperationalDetailFormat::Plain, " ", " ")]),
        Ok("Event  value= ".into())
    );
}

#[test]
fn detail_renderer_accepts_the_plan_bound_and_rejects_excess_records() {
    let fields: Vec<_> = (0..64)
        .map(|_| text(OperationalDetailFormat::Plain, "", ""))
        .collect();
    assert_eq!(
        render_operational_details("Event", &fields),
        Ok("Event".into())
    );
    let fields: Vec<_> = (0..65)
        .map(|_| text(OperationalDetailFormat::Plain, "", ""))
        .collect();
    assert_eq!(
        render_operational_details("Event", &fields),
        Err(KernelError::InvalidInput)
    );
}
