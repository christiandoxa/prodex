use super::*;

#[test]
fn concurrency_plan_preserves_menu_order_and_selected_choice_mapping() {
    use SuperExposeConcurrencyChoice::*;

    let presets = [4, 8, 16, 32];
    let (choices, selected) = super_expose_concurrency_plan(4, &presets, 64, None).unwrap();
    assert_eq!(
        choices,
        [
            Default,
            Preset(4),
            Preset(8),
            Preset(16),
            Preset(32),
            Custom
        ]
    );
    assert_eq!(selected, None);

    for (index, expected) in [
        Default,
        Preset(4),
        Preset(8),
        Preset(16),
        Preset(32),
        Custom,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(
            super_expose_concurrency_plan(4, &presets, 64, Some(index))
                .unwrap()
                .1,
            Some(expected)
        );
    }
}

#[test]
fn concurrency_plan_handles_empty_presets_and_rejects_invalid_bounds() {
    use SuperExposeConcurrencyChoice::*;

    assert_eq!(
        super_expose_concurrency_plan(4, &[], 64, Some(1)).unwrap(),
        (vec![Default, Custom], Some(Custom))
    );
    for (default, presets, hard_max, selected) in [
        (0, &[][..], 64, None),
        (8, &[][..], 4, None),
        (4, &[65][..], 64, None),
        (4, &[8, 8][..], 64, None),
        (4, &[][..], 64, Some(2)),
        (4, &[][..], 64, Some(usize::MAX)),
    ] {
        assert_eq!(
            super_expose_concurrency_plan(default, presets, hard_max, selected),
            Err(KernelError::InvalidInput)
        );
    }
    assert_eq!(
        super_expose_concurrency_plan(4, &[1; 33], 64, None),
        Err(KernelError::InvalidInput)
    );
}
