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

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn audit_paths_reject_named_pipes() {
        use std::ffi::CString;
        use std::os::unix::ffi::OsStrExt;
        use std::os::unix::fs::OpenOptionsExt;

        let path = std::env::temp_dir().join(format!(
            "prodex-audit-named-pipe-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let c_path = CString::new(path.as_os_str().as_bytes()).unwrap();
        // SAFETY: the path is a valid NUL-terminated string and the temp directory exists.
        assert_eq!(unsafe { libc::mkfifo(c_path.as_ptr(), 0o600) }, 0);
        let reader = fs::OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&path)
            .unwrap();
        let writer = fs::OpenOptions::new()
            .write(true)
            .custom_flags(libc::O_NONBLOCK)
            .open(&path)
            .unwrap();

        let reader_rejected = open_no_follow_read(&path).is_err();
        let append_rejected = open_private_append_locked(&path).is_err();

        drop(writer);
        drop(reader);
        fs::remove_file(path).unwrap();
        assert!(reader_rejected);
        assert!(append_rejected);
    }
}
