use crate::KernelError;

mod estimate;
mod json;

pub use estimate::{estimate_json_tokens, estimate_request_tokens, estimate_text_tokens};
pub use json::extract_json;

/// Borrowed JSON facts for the provider usage estimator.
#[derive(Clone, Copy, Debug)]
pub struct ProviderUsageJsonNode<'a> {
    pub kind: i64,
    pub first_child: Option<usize>,
    pub next_sibling: Option<usize>,
    pub parent: Option<usize>,
    pub key: &'a str,
    pub text: &'a str,
    pub raw_start: usize,
    pub raw_length: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ProviderUsagePlan {
    pub input_tokens: Option<u64>,
    pub output_tokens: Option<u64>,
    pub total_tokens: Option<u64>,
}

/// A borrowed SSE data segment or end-of-frame marker.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderUsageSseFrameRecord {
    Data { start: usize, end: usize },
    End,
}

/// Scan strict SSE data fields and end markers for events with data.
pub fn sse_frame_scan(text: &str) -> Result<Vec<ProviderUsageSseFrameRecord>, KernelError> {
    use ProviderUsageSseFrameRecord::{Data, End};
    let mut records = Vec::new();
    let mut push_record = |record| -> Result<(), KernelError> {
        records.try_reserve(1).map_err(|_| KernelError::Capacity)?;
        records.push(record);
        Ok(())
    };
    let mut pending = false;
    let mut offset = 0;
    for line in text.split_inclusive('\n') {
        let line_start = offset;
        offset += line.len();
        let line = match line.strip_suffix('\n') {
            Some(line) => line.strip_suffix('\r').unwrap_or(line),
            None => line,
        };
        if matches!(line, "" | "\r") {
            if pending {
                push_record(End)?;
                pending = false;
            }
        } else if let Some(data) = line.strip_prefix("data:") {
            let data = data.strip_prefix(' ').unwrap_or(data);
            let start = line_start + line.len() - data.len();
            let end = start + data.trim_end_matches('\r').len();
            push_record(Data { start, end })?;
            pending = true;
        }
    }
    if pending {
        push_record(End)?;
    }
    Ok(records)
}

pub fn calculate_cost(
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
    input_rate: Option<u64>,
    output_rate: Option<u64>,
) -> Result<Option<u64>, KernelError> {
    Ok(
        [input_tokens.zip(input_rate), output_tokens.zip(output_rate)]
            .into_iter()
            .flatten()
            .map(|(tokens, rate)| tokens.saturating_mul(rate) / 1_000_000)
            .reduce(u64::saturating_add),
    )
}

pub fn merged_total(
    total_tokens: Option<u64>,
    input_tokens: Option<u64>,
    output_tokens: Option<u64>,
) -> Result<Option<u64>, KernelError> {
    Ok(total_tokens
        .or_else(|| input_tokens.map(|input| input.saturating_add(output_tokens.unwrap_or(0)))))
}

pub fn merge_latest_present(
    previous: ProviderUsagePlan,
    incoming: ProviderUsagePlan,
) -> Result<ProviderUsagePlan, KernelError> {
    Ok(ProviderUsagePlan {
        input_tokens: incoming.input_tokens.or(previous.input_tokens),
        output_tokens: incoming.output_tokens.or(previous.output_tokens),
        total_tokens: incoming.total_tokens.or(previous.total_tokens),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn provider_usage_sse_frames_preserve_crlf_blank_and_multiline_data() {
        use ProviderUsageSseFrameRecord::{Data, End};
        let text = "event:ignored\r\ndata: {\"usage\":{\r\ndata:  \"input_tokens\":12}}\r\n\r\ndata: [DONE]\n\ndata:\ndata: 雪 \r\r\n\n";
        let records = sse_frame_scan(text).unwrap();
        let frames = [
            ["{\"usage\":{", " \"input_tokens\":12}}"].as_slice(),
            ["[DONE]"].as_slice(),
            ["", "雪 "].as_slice(),
        ];
        let mut found = Vec::<Vec<&str>>::new();
        let mut current = Vec::new();
        for record in records {
            match record {
                Data { start, end } => current.push(&text[start..end]),
                End => found.push(std::mem::take(&mut current)),
            }
        }
        assert!(current.is_empty());
        assert_eq!(found, frames);
        assert_eq!(sse_frame_scan(""), Ok(Vec::new()));
        assert_eq!(sse_frame_scan("\n\n"), Ok(Vec::new()));
        assert_eq!(
            sse_frame_scan("data: unclosed"),
            Ok(vec![Data { start: 6, end: 14 }, End]),
        );
        assert_eq!(
            sse_frame_scan("data: \r\r"),
            Ok(vec![Data { start: 6, end: 6 }, End]),
        );
    }

    #[test]
    fn provider_usage_kernel_smoke() {
        assert_eq!(
            extract_json(r#"{"usage":{"input_tokens":10,"output_tokens":20,"total_tokens":30}}"#)
                .unwrap(),
            ProviderUsagePlan {
                input_tokens: Some(10),
                output_tokens: Some(20),
                total_tokens: Some(30),
            }
        );
        assert_eq!(
            extract_json(
                r#"{"usageMetadata":{"promptTokenCount":11,"candidatesTokenCount":22,"totalTokenCount":33}}"#
            )
            .unwrap(),
            ProviderUsagePlan {
                input_tokens: Some(11),
                output_tokens: Some(22),
                total_tokens: Some(33),
            }
        );
        assert_eq!(
            calculate_cost(Some(1_000), Some(2_000), Some(1_000_000), Some(2_000_000)).unwrap(),
            Some(5_000)
        );
        assert_eq!(
            merged_total(None, Some(u64::MAX), Some(1)).unwrap(),
            Some(u64::MAX)
        );
        assert_eq!(merged_total(None, None, Some(1)), Ok(None));
        assert_eq!(
            calculate_cost(Some(u64::MAX), Some(u64::MAX), Some(2), Some(2),),
            Ok(Some(2 * (u64::MAX / 1_000_000)))
        );
    }

    #[test]
    fn provider_usage_latest_present_merge_updates_across_events() {
        let first = merge_latest_present(
            ProviderUsagePlan::default(),
            ProviderUsagePlan {
                input_tokens: Some(10),
                output_tokens: Some(20),
                total_tokens: Some(30),
            },
        )
        .unwrap();
        let second = merge_latest_present(
            first,
            ProviderUsagePlan {
                input_tokens: Some(11),
                output_tokens: None,
                total_tokens: None,
            },
        )
        .unwrap();
        let third = merge_latest_present(
            second,
            ProviderUsagePlan {
                input_tokens: None,
                output_tokens: Some(22),
                total_tokens: Some(33),
            },
        )
        .unwrap();

        assert_eq!(
            third,
            ProviderUsagePlan {
                input_tokens: Some(11),
                output_tokens: Some(22),
                total_tokens: Some(33),
            }
        );
    }
}
