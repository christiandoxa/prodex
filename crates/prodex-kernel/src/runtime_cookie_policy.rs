use crate::KernelError;
use std::cmp::Reverse;
use std::ops::Range;
use std::time::SystemTime;

const MAX_BYTES: usize = 1_048_576;
const MAX_RELAY_COOKIES: usize = 4_096;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CookiePairPlan {
    pub name: Range<usize>,
    pub value: Range<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CookieAttributePlan {
    Ignore,
    Secure,
    Path(Range<usize>),
    MaxAge(i64),
    Expires(Range<usize>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CookieDefaultPathPlan {
    Root,
    Prefix(usize),
}

/// Borrowed path specificity and cookie name needed to order already
/// security-filtered relay entries; their full values remain host-owned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CookieRelayOrderInput<'a> {
    pub path_length: usize,
    pub name: &'a str,
}

/// Return original indices by descending path length, cookie name, and input order.
pub fn cookie_relay_order(inputs: &[CookieRelayOrderInput<'_>]) -> Result<Vec<usize>, KernelError> {
    if inputs.len() > MAX_RELAY_COOKIES || inputs.iter().any(|input| input.name.len() > MAX_BYTES) {
        return Err(KernelError::InvalidInput);
    }
    let mut indices = Vec::new();
    indices
        .try_reserve_exact(inputs.len())
        .map_err(|_| KernelError::Capacity)?;
    indices.extend(0..inputs.len());
    indices.sort_unstable_by_key(|&index| {
        let input = &inputs[index];
        (Reverse(input.path_length), input.name, index)
    });
    Ok(indices)
}

fn check_text(value: &str) -> Result<(), KernelError> {
    if value.len() > MAX_BYTES {
        return Err(KernelError::InvalidInput);
    }
    Ok(())
}

fn trimmed_range(input: &str, span: Range<usize>) -> Range<usize> {
    let end = span.end;
    let tail = input[span].trim_start();
    let start = end - tail.len();
    start..start + tail.trim_end().len()
}

fn pair_name(input: &str, maximum: usize) -> Result<Option<(Range<usize>, usize)>, KernelError> {
    check_text(input)?;
    i64::try_from(maximum).map_err(|_| KernelError::InvalidInput)?;
    let Some(separator) = input.find('=') else {
        return Ok(None);
    };
    let name = trimmed_range(input, 0..separator);
    if name.is_empty()
        || name.len() > maximum
        || !input[name.clone()].bytes().all(|byte| {
            matches!(byte, b'!' | b'#'..=b'\'' | b'*'..=b'+' | b'-'..=b'.'
            | b'0'..=b'9' | b'A'..=b'Z' | b'^'..=b'z' | b'|' | b'~')
        })
    {
        return Ok(None);
    }
    Ok(Some((name, separator)))
}

pub fn set_cookie_pair(
    input: &str,
    max_name_bytes: usize,
    max_value_bytes: usize,
) -> Result<Option<CookiePairPlan>, KernelError> {
    i64::try_from(max_value_bytes).map_err(|_| KernelError::InvalidInput)?;
    let Some((name, separator)) = pair_name(input, max_name_bytes)? else {
        return Ok(None);
    };
    let value = trimmed_range(input, separator + 1..input.len());
    // Cookie values permit only the unquoted cookie-octet alphabet.
    if value.len() > max_value_bytes
        || !input[value.clone()].bytes().all(
            |byte| matches!(byte, 0x21 | 0x23..=0x2b | 0x2d..=0x3a | 0x3c..=0x5b | 0x5d..=0x7e),
        )
    {
        return Ok(None);
    }
    Ok(Some(CookiePairPlan { name, value }))
}

pub fn caller_cookie_name(
    input: &str,
    max_name_bytes: usize,
) -> Result<Option<Range<usize>>, KernelError> {
    Ok(pair_name(input, max_name_bytes)?.map(|(name, _)| name))
}

pub fn attribute_plan(
    input: &str,
    max_path_bytes: usize,
    max_age_seen: bool,
) -> Result<CookieAttributePlan, KernelError> {
    check_text(input)?;
    i64::try_from(max_path_bytes).map_err(|_| KernelError::InvalidInput)?;
    let whole = trimmed_range(input, 0..input.len());
    if input[whole.clone()].eq_ignore_ascii_case("secure") {
        return Ok(CookieAttributePlan::Secure);
    }
    let Some(separator) = input[whole.clone()]
        .find('=')
        .map(|index| whole.start + index)
    else {
        return Ok(CookieAttributePlan::Ignore);
    };
    let name = &input[trimmed_range(input, whole.start..separator)];
    let value_range = trimmed_range(input, separator + 1..whole.end);
    let value = &input[value_range.clone()];
    if name.eq_ignore_ascii_case("path") {
        if value.len() <= max_path_bytes && value.starts_with('/') && !value.contains(['\r', '\n'])
        {
            return Ok(CookieAttributePlan::Path(value_range));
        }
    } else if name.eq_ignore_ascii_case("max-age") {
        if value
            .strip_prefix('-')
            .unwrap_or(value)
            .bytes()
            .all(|byte| byte.is_ascii_digit())
            && let Ok(seconds) = value.parse()
        {
            return Ok(CookieAttributePlan::MaxAge(seconds));
        }
    } else if !max_age_seen && name.eq_ignore_ascii_case("expires") {
        return Ok(CookieAttributePlan::Expires(value_range));
    }
    Ok(CookieAttributePlan::Ignore)
}

pub fn default_path_plan(path: &str) -> Result<CookieDefaultPathPlan, KernelError> {
    check_text(path)?;
    let Some(end) = path
        .rfind('/')
        .filter(|&end| end > 0 && path.starts_with('/'))
    else {
        return Ok(CookieDefaultPathPlan::Root);
    };
    Ok(CookieDefaultPathPlan::Prefix(end))
}

pub fn path_matches(request_path: &str, cookie_path: &str) -> Result<bool, KernelError> {
    check_text(request_path)?;
    check_text(cookie_path)?;
    Ok(request_path
        .strip_prefix(cookie_path)
        .is_some_and(|remaining| {
            remaining.is_empty() || cookie_path.ends_with('/') || remaining.starts_with('/')
        }))
}

pub fn scheme_is_secure(scheme: &str) -> Result<bool, KernelError> {
    check_text(scheme)?;
    Ok(matches!(scheme, "https" | "wss"))
}

pub fn normalize_host(host: &str) -> Result<Option<String>, KernelError> {
    check_text(host)?;
    let host = host.trim().trim_matches('.');
    Ok((!host.is_empty()).then(|| host.to_ascii_lowercase()))
}

/// Select the oldest timestamp, retaining the first candidate on ties.
pub fn oldest_timestamp_index(timestamps: &[SystemTime]) -> Result<Option<usize>, KernelError> {
    Ok(timestamps
        .iter()
        .enumerate()
        .min_by_key(|(_, time)| *time)
        .map(|(index, _)| index))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::UNIX_EPOCH;

    #[test]
    fn cookie_relay_preserves_path_name_and_stable_precedence() {
        for count in [0, 1, 2, 31, 32, 33, 4096] {
            let inputs = (0..count)
                .map(|index| CookieRelayOrderInput {
                    path_length: [0, 512, 4, usize::MAX][index % 4],
                    name: ["sid", "alpha", "sid", "é", "a", ""][index % 6],
                })
                .collect::<Vec<_>>();
            let mut expected = (0..count).collect::<Vec<_>>();
            expected.sort_by(|&left, &right| {
                inputs[right]
                    .path_length
                    .cmp(&inputs[left].path_length)
                    .then_with(|| inputs[left].name.cmp(inputs[right].name))
            });
            assert_eq!(cookie_relay_order(&inputs), Ok(expected), "count={count}");
        }
        assert_eq!(
            cookie_relay_order(&vec![
                CookieRelayOrderInput {
                    path_length: 1,
                    name: "sid"
                };
                4097
            ]),
            Err(KernelError::InvalidInput)
        );
    }

    #[test]
    fn cookie_eviction_preserves_timestamp_order_and_first_tie() {
        use std::time::Duration;
        let epoch = UNIX_EPOCH;
        assert_eq!(oldest_timestamp_index(&[]), Ok(None));
        assert_eq!(oldest_timestamp_index(&[epoch]), Ok(Some(0)));
        let cases = [
            (
                [
                    epoch + Duration::from_secs(1),
                    epoch,
                    epoch + Duration::from_secs(2),
                ],
                1,
            ),
            ([epoch, epoch, epoch], 0),
            (
                [
                    epoch - Duration::new(2, 100),
                    epoch - Duration::new(2, 200),
                    epoch,
                ],
                1,
            ),
            (
                [
                    epoch + Duration::new(2, 100),
                    epoch + Duration::new(2, 200),
                    epoch,
                ],
                2,
            ),
            (
                [
                    epoch - Duration::from_secs(1),
                    epoch + Duration::from_secs(1),
                    epoch,
                ],
                0,
            ),
        ];
        for (timestamps, expected) in cases {
            assert_eq!(oldest_timestamp_index(&timestamps), Ok(Some(expected)));
        }
    }

    #[test]
    fn cookie_eviction_handles_long_lists_and_ties() {
        use std::time::Duration;
        for count in [1, 32, 33, 129, 4_127, 4_128, 4_129, 8_265] {
            let mut timestamps = (0..count)
                .map(|index| UNIX_EPOCH + Duration::from_nanos((index % 61) as u64))
                .collect::<Vec<_>>();
            // The oldest element deliberately sits at the end of the list.
            timestamps[count - 1] = UNIX_EPOCH - Duration::new(20, 8);
            assert_eq!(
                oldest_timestamp_index(&timestamps),
                Ok(Some(count - 1)),
                "count={count}"
            );
            if count > 2 {
                timestamps[0] = timestamps[count - 1];
                // The first matching timestamp must win on ties.
                assert_eq!(
                    oldest_timestamp_index(&timestamps),
                    Ok(Some(0)),
                    "tie count={count}"
                );
            }
        }
    }

    #[test]
    fn runtime_cookie_text_policy_preserves_parser_contracts() {
        let pair = set_cookie_pair("  sid = token  ", 256, 8192)
            .unwrap()
            .unwrap();
        assert_eq!(&"  sid = token  "[pair.name], "sid");
        assert_eq!(&"  sid = token  "[pair.value], "token");
        assert!(set_cookie_pair("bad name=x", 256, 8192).unwrap().is_none());
        assert_eq!(
            caller_cookie_name(" sid = any value ", 256)
                .unwrap()
                .map(|range| &" sid = any value "[range]),
            Some("sid")
        );

        assert_eq!(
            attribute_plan(" SeCuRe ", 4096, false).unwrap(),
            CookieAttributePlan::Secure
        );
        assert_eq!(
            attribute_plan(" Path = /api ", 4096, false).unwrap(),
            CookieAttributePlan::Path(8..12)
        );
        assert_eq!(
            attribute_plan(" Max-Age = -1 ", 4096, false).unwrap(),
            CookieAttributePlan::MaxAge(-1)
        );
        assert_eq!(
            attribute_plan(" Max-Age = +1 ", 4096, false).unwrap(),
            CookieAttributePlan::Ignore
        );
        assert!(matches!(
            attribute_plan(" Expires = Tue, 01 Jan 2030 00:00:00 GMT ", 4096, false).unwrap(),
            CookieAttributePlan::Expires(_)
        ));
        assert_eq!(
            attribute_plan(" Expires = Tue, 01 Jan 2030 00:00:00 GMT ", 4096, true).unwrap(),
            CookieAttributePlan::Ignore
        );

        assert_eq!(
            default_path_plan("/backend-api/responses").unwrap(),
            CookieDefaultPathPlan::Prefix(12)
        );
        assert_eq!(default_path_plan("/").unwrap(), CookieDefaultPathPlan::Root);
        assert!(path_matches("/api/responses", "/api").unwrap());
        assert!(!path_matches("/apix", "/api").unwrap());
        assert!(scheme_is_secure("https").unwrap());
        assert!(scheme_is_secure("wss").unwrap());
        assert!(!scheme_is_secure("HTTPS").unwrap());
        assert_eq!(
            normalize_host("  .CHATGPT.COM. ").unwrap().as_deref(),
            Some("chatgpt.com")
        );
    }

    #[test]
    fn cookie_parser_retains_empty_value_spans_after_unicode_trim() {
        let pair = "\u{3000}sid = \u{2003}";
        let plan = set_cookie_pair(pair, 3, 0).unwrap().unwrap();
        assert_eq!(&pair[plan.name], "sid");
        assert_eq!(plan.value, pair.len()..pair.len());

        let expires = "  Expires=\u{3000} ";
        let end = expires.find('=').unwrap() + 1;
        assert_eq!(
            attribute_plan(expires, 0, false).unwrap(),
            CookieAttributePlan::Expires(end..end)
        );
        assert_eq!(
            attribute_plan(expires, 0, true).unwrap(),
            CookieAttributePlan::Ignore
        );
    }
}
