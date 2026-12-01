#![cfg(feature = "mojo-runtime")]

use prodex_mojo_core::profile_export::{
    ProfileImportProviderTransition, profile_import_journal_order, profile_import_lifecycle_order,
    profile_import_provider_transition,
};

#[test]
fn profile_import_lifecycle_abi_is_real_mojo_and_bounded() {
    const { assert!(prodex_mojo_core::MOJO_ACTIVE) }

    assert_eq!(
        profile_import_lifecycle_order(&["重复", "alpha", "重复"])
            .unwrap()
            .profile_indices,
        vec![1, 0]
    );
    assert_eq!(
        profile_import_journal_order(
            &["2026-10-10T00:00:00Z", "2026-10-10T00:00:01Z"],
            &["a", "b"],
        )
        .unwrap(),
        vec![1, 0]
    );
    assert_eq!(
        profile_import_provider_transition("openai", "openai").unwrap(),
        ProfileImportProviderTransition::Compatible
    );
    assert_eq!(
        profile_import_provider_transition("openai", "anthropic").unwrap(),
        ProfileImportProviderTransition::Mismatch
    );
    assert!(profile_import_provider_transition("", "openai").is_err());
    let error = profile_import_provider_transition("bearer-secret", "openai").unwrap_err();
    assert!(!format!("{error:?}").contains("bearer-secret"));
}
