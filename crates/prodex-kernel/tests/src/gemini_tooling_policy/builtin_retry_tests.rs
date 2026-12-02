use super::*;

#[test]
fn gemini_builtin_retry_chooses_priority_and_exhausts() {
    for (rejected, attempted, expected) in [
        (0, 0, None),
        (0b1111, 0, Some(0)),
        (0b1111, 0b0001, Some(1)),
        (0b1111, 0b0011, Some(2)),
        (0b1111, 0b0111, Some(3)),
        (0b1111, 0b1111, None),
        (0b1010, 0, Some(1)),
        (0b1010, 0b0010, Some(3)),
        (0b1010, 0b1010, None),
        (0b1000, 0b0111, Some(3)),
    ] {
        assert_eq!(
            gemini_unsupported_tool_retry_choice(rejected, attempted).unwrap(),
            expected,
            "{rejected:04b}/{attempted:04b}"
        );
    }
}

#[test]
fn gemini_builtin_retry_rejects_invalid_masks() {
    assert!(matches!(
        gemini_unsupported_tool_retry_choice(0b10000, 0),
        Err(KernelError::InvalidInput),
    ));
    assert!(matches!(
        gemini_unsupported_tool_retry_choice(0, 0b10000),
        Err(KernelError::InvalidInput),
    ));
}
