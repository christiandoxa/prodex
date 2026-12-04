use anyhow::{Context, Result};
use std::fs::{self, OpenOptions};
use std::path::Path;

pub(super) fn open_private_append_locked(path: &Path) -> Result<fs::File> {
    let mut options = OpenOptions::new();
    options.create(true).append(true).read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;

        options.mode(0o600);
    }
    let file = prodex_core::open_regular_file_with_options_no_follow(path, &mut options)
        .with_context(|| format!("failed to open {}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;

        file.set_permissions(fs::Permissions::from_mode(0o600))
            .with_context(|| format!("failed to secure {}", path.display()))?;
    }

    file.lock()
        .with_context(|| format!("failed to lock {}", path.display()))?;
    Ok(file)
}

pub(super) fn open_no_follow_read(path: &Path) -> Result<fs::File> {
    let file = prodex_core::open_regular_file_no_follow(path)
        .with_context(|| format!("failed to open {}", path.display()))?;

    file.lock_shared()
        .with_context(|| format!("failed to lock {} for reading", path.display()))?;
    Ok(file)
}
