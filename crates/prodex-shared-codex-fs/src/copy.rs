use super::*;

/// Directory the Codex installer manages under `CODEX_HOME`. It holds release
/// trees plus a `standalone/current` symlink that points at a directory, so it
/// is neither profile state nor safely copyable as files.
const CODEX_MANAGED_PACKAGES_DIR_NAME: &str = "packages";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum CodexManagedPackages {
    Copy,
    SkipAtRoot,
    SkipChatHistoryAtRoot,
}

pub fn copy_codex_home(source: &Path, destination: &Path) -> Result<()> {
    copy_codex_home_internal(source, destination, CodexManagedPackages::SkipAtRoot)
}

/// Copies CODEX_HOME metadata while leaving chat history for the caller to link or merge.
pub fn copy_codex_home_without_chat_history(source: &Path, destination: &Path) -> Result<()> {
    copy_codex_home_internal(
        source,
        destination,
        CodexManagedPackages::SkipChatHistoryAtRoot,
    )
}

fn copy_codex_home_internal(
    source: &Path,
    destination: &Path,
    managed_packages: CodexManagedPackages,
) -> Result<()> {
    if !source.is_dir() {
        bail!("copy source {} is not a directory", source.display());
    }

    ensure_copy_destination_outside_source(source, destination)?;

    let destination_metadata = load_shared_codex_entry_metadata(destination)?;
    if let Some(metadata) = destination_metadata.as_ref() {
        ensure_shared_codex_directory(destination, metadata)?;
    }
    let destination_existed = destination_metadata.is_some();
    if destination_existed && !dir_is_empty(destination)? {
        bail!(
            "destination {} already exists and is not empty",
            destination.display()
        );
    }

    create_codex_home_if_missing(destination)?;
    let result = copy_directory_contents_under_root(source, source, destination, managed_packages);
    if result.is_err() && !destination_existed {
        let _ = fs::remove_dir_all(destination);
    }
    result
}

pub(super) fn copy_directory_contents(source: &Path, destination: &Path) -> Result<()> {
    ensure_copy_destination_outside_source(source, destination)?;
    copy_directory_contents_under_root(source, source, destination, CodexManagedPackages::Copy)
}

fn ensure_copy_destination_outside_source(source: &Path, destination: &Path) -> Result<()> {
    if prodex_core::path_is_under_root(source, &std::path::absolute(destination)?) {
        bail!("copy destination must be outside the source directory");
    }
    Ok(())
}

fn copy_directory_contents_under_root(
    source_root: &Path,
    source: &Path,
    destination: &Path,
    managed_packages: CodexManagedPackages,
) -> Result<()> {
    if let Some(metadata) = load_shared_codex_entry_metadata(destination)? {
        ensure_shared_codex_directory(destination, &metadata)?;
    }

    for entry in fs::read_dir(source)
        .with_context(|| format!("failed to read directory {}", source.display()))?
    {
        let entry =
            entry.with_context(|| format!("failed to read entry in {}", source.display()))?;
        let skip_root_entry = match managed_packages {
            CodexManagedPackages::Copy => false,
            CodexManagedPackages::SkipAtRoot => {
                entry.file_name() == CODEX_MANAGED_PACKAGES_DIR_NAME
            }
            CodexManagedPackages::SkipChatHistoryAtRoot => {
                entry.file_name() == CODEX_MANAGED_PACKAGES_DIR_NAME
                    || matches!(
                        entry.file_name().to_str(),
                        Some(
                            "history.jsonl"
                                | "sessions"
                                | "archived_sessions"
                                | "attachments"
                                | "image_attachments"
                        )
                    )
            }
        };
        if skip_root_entry {
            continue;
        }
        let source_path = entry.path();
        let destination_path = destination.join(entry.file_name());
        let file_type = entry
            .file_type()
            .with_context(|| format!("failed to read metadata for {}", source_path.display()))?;
        copy_directory_entry(source_root, &source_path, &destination_path, file_type)?;
    }

    Ok(())
}

fn copy_directory_entry(
    source_root: &Path,
    source_path: &Path,
    destination_path: &Path,
    file_type: fs::FileType,
) -> Result<()> {
    if file_type.is_dir() {
        if let Some(metadata) = load_shared_codex_entry_metadata(destination_path)? {
            ensure_shared_codex_directory(destination_path, &metadata)?;
        }
        create_codex_home_if_missing(destination_path)?;
        return copy_directory_contents_under_root(
            source_root,
            source_path,
            destination_path,
            CodexManagedPackages::Copy,
        );
    }

    if file_type.is_file() {
        return match copy_shared_codex_file_replacing_existing(
            source_path,
            destination_path,
            "failed to copy",
        ) {
            Err(error) if source_disappeared(&error) => Ok(()),
            result => result,
        };
    }

    if file_type.is_symlink() {
        return copy_symlinked_file_under_root(source_root, source_path, destination_path);
    }

    Ok(())
}

fn source_disappeared(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<io::Error>()
            .is_some_and(|error| error.kind() == io::ErrorKind::NotFound)
    })
}

fn copy_symlinked_file_under_root(
    source_root: &Path,
    source_path: &Path,
    destination_path: &Path,
) -> Result<()> {
    let source_root = fs::canonicalize(source_root)
        .with_context(|| format!("failed to resolve {}", source_root.display()))?;
    let Ok(target) = fs::canonicalize(source_path) else {
        return Ok(());
    };
    if !target.starts_with(&source_root) {
        return Ok(());
    }
    copy_shared_codex_file_replacing_existing(&target, destination_path, "failed to copy")
}

#[cfg(test)]
#[path = "../tests/src/copy.rs"]
mod tests;
