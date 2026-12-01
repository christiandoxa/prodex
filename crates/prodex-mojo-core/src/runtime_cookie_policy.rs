use crate::MojoError;
use std::cmp::Reverse;
use std::ops::Range;
use std::time::SystemTime;

const ABI_VERSION: i64 = 1;
const PAIR_SET_COOKIE: i64 = 0;
const PAIR_CALLER_NAME: i64 = 1;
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

unsafe extern "C" {
    fn prodex_runtime_cookie_pair_plan_v1(
        abi_version: i64,
        mode: i64,
        input_address: u64,
        input_length: i64,
        max_name_bytes: i64,
        max_value_bytes: i64,
        output_address: u64,
    ) -> i64;
    fn prodex_runtime_cookie_attribute_plan_v1(
        abi_version: i64,
        input_address: u64,
        input_length: i64,
        max_path_bytes: i64,
        max_age_seen: i64,
        output_address: u64,
    ) -> i64;
}

fn status(value: i64) -> Result<(), MojoError> {
    match value {
        0 => Ok(()),
        1 => Err(MojoError::InvalidInput),
        4 => Err(MojoError::AbiMismatch),
        _ => Err(MojoError::InvalidOutput),
    }
}

/// Borrowed path specificity and cookie name needed to order already
/// security-filtered relay entries; their full values remain host-owned.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CookieRelayOrderInput<'a> {
    pub path_length: usize,
    pub name: &'a str,
}

/// Return original indices by descending path length, cookie name, and input order.
pub fn cookie_relay_order(inputs: &[CookieRelayOrderInput<'_>]) -> Result<Vec<usize>, MojoError> {
    if inputs.len() > MAX_RELAY_COOKIES || inputs.iter().any(|input| input.name.len() > MAX_BYTES) {
        return Err(MojoError::InvalidInput);
    }
    let mut indices = Vec::new();
    indices
        .try_reserve_exact(inputs.len())
        .map_err(|_| MojoError::Capacity)?;
    indices.extend(0..inputs.len());
    indices.sort_unstable_by_key(|&index| {
        let input = &inputs[index];
        (Reverse(input.path_length), input.name, index)
    });
    Ok(indices)
}

fn check_text(value: &str) -> Result<(), MojoError> {
    if value.len() > MAX_BYTES {
        return Err(MojoError::InvalidInput);
    }
    Ok(())
}

fn text_args(value: &str) -> Result<(u64, i64), MojoError> {
    Ok((
        value.as_ptr() as usize as u64,
        i64::try_from(value.len()).map_err(|_| MojoError::InvalidInput)?,
    ))
}

fn range(input: &str, start: i64, end: i64) -> Result<Range<usize>, MojoError> {
    let start = usize::try_from(start).map_err(|_| MojoError::InvalidOutput)?;
    let end = usize::try_from(end).map_err(|_| MojoError::InvalidOutput)?;
    if start > end
        || end > input.len()
        || !input.is_char_boundary(start)
        || !input.is_char_boundary(end)
    {
        return Err(MojoError::InvalidOutput);
    }
    Ok(start..end)
}

fn pair_output(
    mode: i64,
    input: &str,
    max_name_bytes: usize,
    max_value_bytes: usize,
) -> Result<Option<[i64; 5]>, MojoError> {
    let (address, length) = text_args(input)?;
    let mut output = [0_i64; 5];
    status(unsafe {
        prodex_runtime_cookie_pair_plan_v1(
            ABI_VERSION,
            mode,
            address,
            length,
            i64::try_from(max_name_bytes).map_err(|_| MojoError::InvalidInput)?,
            i64::try_from(max_value_bytes).map_err(|_| MojoError::InvalidInput)?,
            output.as_mut_ptr() as usize as u64,
        )
    })?;
    match output[0] {
        0 => Ok(None),
        1 => Ok(Some(output)),
        _ => Err(MojoError::InvalidOutput),
    }
}

pub fn set_cookie_pair(
    input: &str,
    max_name_bytes: usize,
    max_value_bytes: usize,
) -> Result<Option<CookiePairPlan>, MojoError> {
    let Some(output) = pair_output(PAIR_SET_COOKIE, input, max_name_bytes, max_value_bytes)? else {
        return Ok(None);
    };
    Ok(Some(CookiePairPlan {
        name: range(input, output[1], output[2])?,
        value: range(input, output[3], output[4])?,
    }))
}

pub fn caller_cookie_name(
    input: &str,
    max_name_bytes: usize,
) -> Result<Option<Range<usize>>, MojoError> {
    let Some(output) = pair_output(PAIR_CALLER_NAME, input, max_name_bytes, 0)? else {
        return Ok(None);
    };
    Ok(Some(range(input, output[1], output[2])?))
}

pub fn attribute_plan(
    input: &str,
    max_path_bytes: usize,
    max_age_seen: bool,
) -> Result<CookieAttributePlan, MojoError> {
    let (address, length) = text_args(input)?;
    let mut output = [0_i64; 4];
    status(unsafe {
        prodex_runtime_cookie_attribute_plan_v1(
            ABI_VERSION,
            address,
            length,
            i64::try_from(max_path_bytes).map_err(|_| MojoError::InvalidInput)?,
            i64::from(max_age_seen),
            output.as_mut_ptr() as usize as u64,
        )
    })?;
    match output[0] {
        0 => Ok(CookieAttributePlan::Ignore),
        1 => Ok(CookieAttributePlan::Secure),
        2 => Ok(CookieAttributePlan::Path(range(
            input, output[1], output[2],
        )?)),
        3 => Ok(CookieAttributePlan::MaxAge(output[3])),
        4 => Ok(CookieAttributePlan::Expires(range(
            input, output[1], output[2],
        )?)),
        _ => Err(MojoError::InvalidOutput),
    }
}

pub fn default_path_plan(path: &str) -> Result<CookieDefaultPathPlan, MojoError> {
    check_text(path)?;
    let Some(end) = path
        .rfind('/')
        .filter(|&end| end > 0 && path.starts_with('/'))
    else {
        return Ok(CookieDefaultPathPlan::Root);
    };
    Ok(CookieDefaultPathPlan::Prefix(end))
}

pub fn path_matches(request_path: &str, cookie_path: &str) -> Result<bool, MojoError> {
    check_text(request_path)?;
    check_text(cookie_path)?;
    Ok(request_path
        .strip_prefix(cookie_path)
        .is_some_and(|remaining| {
            remaining.is_empty() || cookie_path.ends_with('/') || remaining.starts_with('/')
        }))
}

pub fn scheme_is_secure(scheme: &str) -> Result<bool, MojoError> {
    check_text(scheme)?;
    Ok(matches!(scheme, "https" | "wss"))
}

pub fn normalize_host(host: &str) -> Result<Option<String>, MojoError> {
    check_text(host)?;
    let host = host.trim().trim_matches('.');
    Ok((!host.is_empty()).then(|| host.to_ascii_lowercase()))
}

/// Select the oldest timestamp, retaining the first candidate on ties.
pub fn oldest_timestamp_index(timestamps: &[SystemTime]) -> Result<Option<usize>, MojoError> {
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
            Err(MojoError::InvalidInput)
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
}
