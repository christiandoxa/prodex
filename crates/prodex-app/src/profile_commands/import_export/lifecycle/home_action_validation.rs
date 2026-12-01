use anyhow::{Context, Result, bail};
use std::fs;
use std::path::Path;

use super::{
    AppPaths, ProfileLifecycleHomeAction, ProfileLifecyclePromoteRollback, remove_home,
    validate_managed_path, validate_temporary_home_path,
};

pub(super) fn lifecycle_path_exists(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error).with_context(|| format!("failed to inspect {}", path.display())),
    }
}

pub(super) fn validate_home_actions(
    paths: &AppPaths,
    actions: &[ProfileLifecycleHomeAction],
) -> Result<()> {
    for action in actions {
        match action {
            ProfileLifecycleHomeAction::Promote {
                source,
                destination,
                ..
            } => {
                validate_temporary_home_path(paths, Path::new(source), "promote source")?;
                validate_managed_path(paths, Path::new(destination), "promote destination")?;
            }
            ProfileLifecycleHomeAction::Create { path } => {
                validate_managed_path(paths, Path::new(path), "create path")?;
            }
            ProfileLifecycleHomeAction::Cleanup { path } => {
                validate_temporary_home_path(paths, Path::new(path), "cleanup path")?;
            }
            ProfileLifecycleHomeAction::Quarantine { source, quarantine } => {
                validate_managed_path(paths, Path::new(source), "quarantine source")?;
                validate_managed_path(paths, Path::new(quarantine), "quarantine path")?;
                if !Path::new(quarantine)
                    .file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with(".remove-"))
                {
                    bail!(
                        "profile lifecycle quarantine path {} is invalid",
                        quarantine
                    );
                }
            }
        }
    }
    Ok(())
}

pub(super) fn finish_home_actions(
    actions: &[ProfileLifecycleHomeAction],
    committed: bool,
) -> Result<()> {
    for action in actions {
        let (source, destination) = match action {
            ProfileLifecycleHomeAction::Promote {
                source,
                destination,
                ..
            } => (source, destination),
            ProfileLifecycleHomeAction::Create { path }
            | ProfileLifecycleHomeAction::Cleanup { path } => (path, path),
            ProfileLifecycleHomeAction::Quarantine { source, quarantine } => (source, quarantine),
        };
        let source = Path::new(source);
        let destination = Path::new(destination);
        let source_exists = lifecycle_path_exists(source)?;
        let destination_exists = lifecycle_path_exists(destination)?;
        match action {
            ProfileLifecycleHomeAction::Create { .. } if committed => {}
            ProfileLifecycleHomeAction::Create { .. }
            | ProfileLifecycleHomeAction::Cleanup { .. } => remove_home(destination)?,
            ProfileLifecycleHomeAction::Promote { .. } if committed => {
                if source_exists && destination_exists {
                    remove_home(source)?;
                } else if source_exists {
                    promote_home(source, destination)?;
                }
            }
            ProfileLifecycleHomeAction::Promote {
                rollback: ProfileLifecyclePromoteRollback::Remove,
                ..
            } => {
                remove_home(source)?;
                remove_home(destination)?;
            }
            ProfileLifecycleHomeAction::Quarantine { .. } if committed => {
                remove_home(source)?;
                remove_home(destination)?;
            }
            ProfileLifecycleHomeAction::Promote { .. }
            | ProfileLifecycleHomeAction::Quarantine { .. } => {
                if destination_exists {
                    if source_exists {
                        remove_home(destination)?;
                    } else {
                        fs::rename(destination, source).with_context(|| {
                            format!(
                                "failed to restore temporary profile home {}",
                                source.display()
                            )
                        })?;
                    }
                }
            }
        }
    }
    Ok(())
}

fn promote_home(source: &Path, destination: &Path) -> Result<()> {
    if !destination.exists() && source.exists() {
        if let Some(parent) = destination.parent() {
            fs::create_dir_all(parent)
                .with_context(|| format!("failed to create {}", parent.display()))?;
        }
        match fs::rename(source, destination) {
            Ok(()) => {}
            Err(_) => {
                crate::copy_codex_home(source, destination)?;
                remove_home(source)?;
            }
        }
    }
    if source.exists() && destination.exists() {
        remove_home(source)?;
    }
    Ok(())
}
