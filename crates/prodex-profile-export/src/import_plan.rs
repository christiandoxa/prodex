use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use anyhow::{Result, bail};

use crate::{
    PROFILE_EXPORT_MAX_PROFILES, ProfileImportAuthUpdatePlan, ProfileImportIdentity,
    ProfileImportPlan, ProfileImportPlanAction, ProfileImportPlanInput,
};

pub fn plan_profile_import(
    profiles: &[ProfileImportPlanInput],
    existing_profile_supports_codex_runtime: impl Fn(&str) -> Option<bool>,
    mut find_existing_profile_by_identity: impl FnMut(&ProfileImportIdentity) -> Result<Option<String>>,
) -> Result<ProfileImportPlan> {
    let identity_keys = profiles
        .iter()
        .map(|profile| {
            prodex_mojo_core::profile_identity::canonical_profile_identity_key(
                profile.identity.account_id.as_deref(),
                profile.identity.email.as_deref(),
            )
            .map_err(|error| anyhow::anyhow!("Mojo profile-import identity failed: {error:?}"))
        })
        .collect::<Result<Vec<_>>>()?;
    let existing_profiles = profiles
        .iter()
        .map(|profile| existing_profile_supports_codex_runtime(&profile.profile_name))
        .collect::<Vec<_>>();
    if profiles.is_empty() {
        bail!("profile export bundle does not contain any profiles");
    }
    if profiles.len() > PROFILE_EXPORT_MAX_PROFILES {
        bail!("profile import planner supports at most {PROFILE_EXPORT_MAX_PROFILES} profiles");
    }
    if profiles
        .iter()
        .any(|profile| profile.profile_name.is_empty())
        || identity_keys.iter().flatten().any(String::is_empty)
    {
        bail!("profile import requires nonempty profile names and identity keys");
    }

    let mut seen_names = BTreeSet::new();
    let mut identity_targets = BTreeMap::new();
    let mut staged_count = 0;
    let mut plan = ProfileImportPlan {
        actions: Vec::with_capacity(profiles.len()),
        resolved_profile_names: BTreeMap::new(),
    };
    for (source_index, profile) in profiles.iter().enumerate() {
        let name = profile.profile_name.as_str();
        if !seen_names.insert(name) {
            bail!("profile export bundle contains duplicate profile '{name}'");
        }
        let identity_key = identity_keys[source_index].as_deref();
        let runtime_key = identity_key.filter(|_| profile.supports_codex_runtime);
        let update_existing = |target: &str| ProfileImportPlanAction::UpdateExisting {
            source_index,
            target_profile_name: target.to_owned(),
        };
        let (action, target_name) = if let Some(existing_support) = existing_profiles[source_index]
        {
            if existing_support != profile.supports_codex_runtime {
                bail!("profile '{name}' already exists with an incompatible provider");
            }
            // Named updates supersede any earlier identity target from this bundle.
            if let Some(key) = identity_key {
                identity_targets.insert(key, ImportIdentityTarget::Existing(name.to_owned()));
            }
            (update_existing(name), name.to_owned())
        } else if let Some(target) = runtime_key.and_then(|key| identity_targets.get(key)) {
            match target {
                ImportIdentityTarget::Existing(target) => (update_existing(target), target.clone()),
                ImportIdentityTarget::Staged { name, staged_index } => (
                    ProfileImportPlanAction::RewriteStagedAuth {
                        source_index,
                        staged_index: *staged_index,
                    },
                    (*name).to_owned(),
                ),
            }
        } else {
            let existing_match = match runtime_key {
                Some(key) => find_existing_profile_by_identity(&profile.identity)?
                    .map(|target_name| (key, target_name)),
                None => None,
            };
            if let Some((key, target_name)) = existing_match {
                if target_name.is_empty() {
                    bail!("profile import identity lookup returned an empty profile name");
                }
                identity_targets.insert(key, ImportIdentityTarget::Existing(target_name.clone()));
                (update_existing(&target_name), target_name)
            } else {
                let staged_index = staged_count;
                staged_count += 1;
                if let Some(key) = runtime_key {
                    identity_targets
                        .insert(key, ImportIdentityTarget::Staged { name, staged_index });
                }
                (
                    ProfileImportPlanAction::StageNew {
                        source_index,
                        staged_index,
                    },
                    name.to_owned(),
                )
            }
        };
        plan.actions.push(action);
        plan.resolved_profile_names
            .insert(name.to_owned(), target_name);
    }
    Ok(plan)
}

enum ImportIdentityTarget<'a> {
    Existing(String),
    Staged { name: &'a str, staged_index: usize },
}

pub fn profile_import_identity_target_key(identity: &ProfileImportIdentity) -> Option<String> {
    identity.target_key()
}

pub fn profile_import_identity_parts_target_key(
    account_id: Option<&str>,
    email: Option<&str>,
) -> Option<String> {
    prodex_mojo_core::profile_identity::canonical_profile_identity_key(account_id, email)
        .expect("Mojo profile-import identity-key policy returned invalid output")
}

pub fn validate_profile_import_source_names<'a>(
    profile_names: impl IntoIterator<Item = &'a str>,
) -> Result<()> {
    let profile_names = profile_names.into_iter().collect::<Vec<_>>();
    if profile_names.len() > PROFILE_EXPORT_MAX_PROFILES {
        bail!(
            "profile import name validation supports at most {PROFILE_EXPORT_MAX_PROFILES} profiles"
        );
    }
    if profile_names.iter().any(|name| name.is_empty()) {
        bail!("profile import requires nonempty profile names");
    }
    let mut seen_names = BTreeSet::new();
    for name in profile_names {
        if !seen_names.insert(name) {
            bail!("profile export bundle contains duplicate profile '{name}'");
        }
    }
    Ok(())
}

pub fn resolve_profile_import_identity(
    mut auth_identity: ProfileImportIdentity,
    fallback_email: Option<&str>,
) -> ProfileImportIdentity {
    auth_identity.email = prodex_mojo_core::profile_identity::profile_import_email(
        auth_identity.email.as_deref(),
        fallback_email,
    )
    .expect("Mojo profile-import identity resolution returned invalid output");
    auth_identity
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProfileImportAuthUpdateError {
    TooManyPendingUpdates,
    EmptyProfileName,
}

impl fmt::Display for ProfileImportAuthUpdateError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyPendingUpdates => write!(
                formatter,
                "profile import cannot inspect more than {PROFILE_EXPORT_MAX_PROFILES} pending auth updates"
            ),
            Self::EmptyProfileName => {
                formatter.write_str("profile import auth update names must not be empty")
            }
        }
    }
}

impl std::error::Error for ProfileImportAuthUpdateError {}

/// Add or update the first pending auth update for this profile name.
pub fn queue_profile_import_auth_update(
    auth_updates: &mut Vec<ProfileImportAuthUpdatePlan>,
    target_profile_name: &str,
    email: Option<String>,
    auth_json: String,
) -> Result<(), ProfileImportAuthUpdateError> {
    if auth_updates.len() > PROFILE_EXPORT_MAX_PROFILES {
        return Err(ProfileImportAuthUpdateError::TooManyPendingUpdates);
    }
    if target_profile_name.is_empty()
        || auth_updates
            .iter()
            .any(|update| update.target_profile_name.is_empty())
    {
        return Err(ProfileImportAuthUpdateError::EmptyProfileName);
    }

    if let Some(existing) = auth_updates
        .iter_mut()
        .find(|update| update.target_profile_name == target_profile_name)
    {
        existing.auth_json = auth_json;
        if email.is_some() {
            existing.email = email;
        }
    } else {
        auth_updates.push(ProfileImportAuthUpdatePlan {
            target_profile_name: target_profile_name.to_string(),
            email,
            auth_json,
        });
    }
    Ok(())
}
