use super::*;
use std::borrow::Cow;
use std::fmt;
use std::io::{Read, Write};
use std::ops::Range;

#[path = "image_attachments/goal_file.rs"]
mod goal_file;
pub(crate) use goal_file::persist_codex_goal_objective_attachments;

mod image_tags;
use image_tags::{ImageTagScan, image_tag_path_ranges};
mod inline_path;
use inline_path::InlinePath;

#[cfg(any(windows, test))]
mod path_codec;

const CODEX_SESSION_ATTACHMENT_REWRITE_MAX_BYTES: u64 = 64 * 1024 * 1024;

const SESSION_IMAGE_ATTACHMENT_DIR: &str = "image_attachments";
const SESSION_ATTACHMENT_DIR: &str = "attachments";

pub fn persist_codex_session_image_attachments(codex_home: &Path) -> Result<()> {
    let Some(_maintenance_lock) = try_lock_codex_session_maintenance(codex_home)? else {
        return Ok(());
    };
    persist_codex_session_image_attachments_in_dir(codex_home, &codex_home.join("sessions"))?;
    persist_codex_session_image_attachments_in_dir(
        codex_home,
        &codex_home.join("archived_sessions"),
    )
}

fn persist_codex_session_image_attachments_in_dir(
    codex_home: &Path,
    sessions_dir: &Path,
) -> Result<()> {
    if !sessions_dir.is_dir() {
        return Ok(());
    }

    for entry in fs::read_dir(sessions_dir).context("failed to read codex sessions directory")? {
        let entry = entry.context("failed to read codex sessions directory entry")?;
        let path = entry.path();
        let file_type = entry
            .file_type()
            .context("failed to read codex session entry metadata")?;
        if file_type.is_dir() {
            persist_codex_session_image_attachments_in_dir(codex_home, &path)?;
        } else if file_type.is_file() && is_codex_session_rollout_file(&path) {
            let _ = persist_codex_session_file_image_attachments(codex_home, &path)?;
        }
    }

    Ok(())
}

pub(super) fn is_codex_session_rollout_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.ends_with(".jsonl") || name.ends_with(".jsonl.zst"))
}

pub(crate) fn persist_codex_session_file_image_attachments(
    codex_home: &Path,
    session_file: &Path,
) -> Result<Option<String>> {
    let Some(contents) = read_codex_session_attachment_file(session_file)? else {
        return Ok(None);
    };
    match rewrite_codex_persisted_attachment_paths(codex_home, &contents) {
        Ok(Cow::Owned(rewritten)) if rewritten != contents => {
            write_codex_session_attachment_file(session_file, &rewritten)?;
            Ok(Some(rewritten))
        }
        Ok(_) => Ok(Some(contents)),
        Err(error) if error.is::<AttachmentRewriteTooLarge>() => Ok(None),
        Err(error) => Err(error),
    }
}

fn read_codex_session_attachment_file(path: &Path) -> Result<Option<String>> {
    let metadata = fs::symlink_metadata(path).context("failed to read codex session file")?;
    if metadata.file_type().is_symlink() {
        bail!("refusing to read codex session file through symlink");
    }
    if !metadata.file_type().is_file() {
        bail!("codex session path is not a file");
    }
    if metadata.len() > CODEX_SESSION_ATTACHMENT_REWRITE_MAX_BYTES {
        return Ok(None);
    }
    let file = prodex_core::open_regular_file_no_follow(path)
        .context("failed to read codex session file")?;
    if !prodex_core::opened_file_matches_path(&metadata, path, &file)
        .context("failed to read codex session file metadata")?
    {
        bail!("codex session file changed while opening");
    }
    let mut input: Box<dyn Read> = if is_compressed_session_file(path) {
        Box::new(zstd::stream::read::Decoder::new(file)?)
    } else {
        Box::new(file)
    };
    let mut bytes = Vec::new();
    input
        .by_ref()
        .take(CODEX_SESSION_ATTACHMENT_REWRITE_MAX_BYTES.saturating_add(1))
        .read_to_end(&mut bytes)
        .context("failed to read codex session file")?;
    if bytes.len() as u64 > CODEX_SESSION_ATTACHMENT_REWRITE_MAX_BYTES {
        return Ok(None);
    }
    String::from_utf8(bytes)
        .map(Some)
        .context("failed to decode codex session file")
}

fn write_codex_session_attachment_file(path: &Path, contents: &str) -> Result<()> {
    check_rewritten_session_size(contents.len())?;
    let temp_path = path.with_extension(format!(
        "{}.prodex-attachments-tmp-{}",
        path.extension()
            .and_then(|extension| extension.to_str())
            .unwrap_or("jsonl"),
        std::process::id()
    ));
    let _ = fs::remove_file(&temp_path);
    let mut options = fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        options.mode(
            fs::metadata(path)
                .context("failed to read codex session file permissions")?
                .permissions()
                .mode(),
        );
    }
    let mut file = options
        .open(&temp_path)
        .context("failed to write codex session file")?;
    if is_compressed_session_file(path) {
        zstd::stream::copy_encode(contents.as_bytes(), &mut file, 3)
    } else {
        file.write_all(contents.as_bytes())
    }
    .context("failed to write codex session file")?;
    file.sync_all()
        .context("failed to sync codex session file")?;
    fs::rename(&temp_path, path).context("failed to write codex session file")?;
    #[cfg(unix)]
    fs::File::open(path.parent().unwrap_or_else(|| Path::new(".")))
        .and_then(|directory| directory.sync_all())
        .context("failed to sync codex session directory")?;
    Ok(())
}

fn is_compressed_session_file(path: &Path) -> bool {
    path.file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.ends_with(".jsonl.zst"))
}

pub(crate) fn codex_session_image_attachments_are_stable(
    codex_home: &Path,
    contents: &str,
) -> bool {
    let stable_image_dir = codex_home.join(SESSION_IMAGE_ATTACHMENT_DIR);
    let stable_attachment_dir = codex_home.join(SESSION_ATTACHMENT_DIR);
    for range in image_tag_path_ranges(contents, ImageTagScan::WholeTags)
        .expect("bounded session image-tag scan failed")
    {
        let raw_path = &contents[range.start..range.end];
        let decoded_path = decode_codex_session_path(raw_path);
        let path = Path::new(decoded_path.as_ref());
        let is_clipboard_path = path
            .file_name()
            .and_then(|name| name.to_str())
            .is_some_and(codex_clipboard_file_name);
        if path.is_absolute() && is_clipboard_path && !path.starts_with(&stable_image_dir) {
            return false;
        }
    }

    for range in InlinePath::Clipboard.ranges(contents) {
        let decoded_path = decode_codex_session_path(&contents[range]);
        let path = Path::new(decoded_path.as_ref());
        if path.is_absolute() && !path.starts_with(&stable_image_dir) {
            return false;
        }
    }

    for range in InlinePath::Attachment.ranges(contents) {
        let decoded_path = decode_codex_session_path(&contents[range]);
        let path = Path::new(decoded_path.as_ref());
        if path.is_absolute()
            && codex_attachment_path_suffix(path).is_some()
            && !path.starts_with(&stable_attachment_dir)
        {
            return false;
        }
    }

    true
}

pub(crate) fn codex_session_persisted_attachment_paths(contents: &str) -> Vec<PathBuf> {
    let mut paths = Vec::new();
    let mut add_path = |path: &Path| {
        if !paths.iter().any(|known| known == path) {
            paths.push(path.to_path_buf());
        }
    };

    for range in image_tag_path_ranges(contents, ImageTagScan::WholeTags)
        .expect("bounded session image-tag scan failed")
    {
        let decoded_path = decode_codex_session_path(&contents[range.start..range.end]);
        let path = Path::new(decoded_path.as_ref());
        if path.is_absolute()
            && path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(codex_clipboard_file_name)
        {
            add_path(path);
        }
    }

    for range in InlinePath::Clipboard.ranges(contents) {
        let decoded_path = decode_codex_session_path(&contents[range]);
        let path = Path::new(decoded_path.as_ref());
        if path.is_absolute() {
            add_path(path);
        }
    }

    for range in InlinePath::Attachment.ranges(contents) {
        let decoded_path = decode_codex_session_path(&contents[range]);
        let path = Path::new(decoded_path.as_ref());
        if path.is_absolute() && codex_attachment_path_suffix(path).is_some() {
            add_path(path);
        }
    }

    paths
}

pub(crate) fn rewrite_codex_persisted_attachment_paths<'a>(
    codex_home: &Path,
    contents: &'a str,
) -> Result<Cow<'a, str>> {
    let image_ranges =
        image_tag_path_ranges(contents, ImageTagScan::RewritePaths).map_err(|error| {
            anyhow::anyhow!("failed to plan codex session image attachment paths: {error:?}")
        })?;
    let mut output = rewrite_attachment_ranges(contents, image_ranges, |path| {
        stable_codex_session_image_path(codex_home, path)
    })?;

    for kind in [InlinePath::Clipboard, InlinePath::Attachment] {
        let input = output.as_deref().unwrap_or(contents);
        let rewrite = match kind {
            InlinePath::Clipboard => stable_codex_session_image_path,
            InlinePath::Attachment => stable_codex_session_attachment_path,
        };
        if let Some(rewritten) =
            rewrite_attachment_ranges(input, kind.ranges(input), |path| rewrite(codex_home, path))?
        {
            output = Some(rewritten);
        }
    }
    Ok(output.map_or(Cow::Borrowed(contents), Cow::Owned))
}

fn rewrite_attachment_ranges(
    contents: &str,
    ranges: impl IntoIterator<Item = Range<usize>>,
    mut rewrite: impl FnMut(&str) -> Result<Option<String>>,
) -> Result<Option<String>> {
    let mut output = None;
    let mut cursor = 0;
    for range in ranges {
        let path = &contents[range.clone()];
        let Some(replacement) = rewrite(path)?.filter(|replacement| replacement != path) else {
            continue;
        };
        let buffer = output.get_or_insert_with(|| String::with_capacity(contents.len()));
        let prefix = &contents[cursor..range.start];
        check_rewritten_session_size(buffer.len() + prefix.len() + replacement.len())?;
        buffer.push_str(prefix);
        buffer.push_str(&replacement);
        cursor = range.end;
    }
    if let Some(buffer) = &mut output {
        let suffix = &contents[cursor..];
        check_rewritten_session_size(buffer.len() + suffix.len())?;
        buffer.push_str(suffix);
    }
    Ok(output)
}

#[derive(Debug)]
struct AttachmentRewriteTooLarge;

impl fmt::Display for AttachmentRewriteTooLarge {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "rewritten codex session exceeds safe size limit ({CODEX_SESSION_ATTACHMENT_REWRITE_MAX_BYTES} bytes)"
        )
    }
}

impl std::error::Error for AttachmentRewriteTooLarge {}

fn check_rewritten_session_size(bytes: usize) -> Result<()> {
    anyhow::ensure!(
        bytes as u64 <= CODEX_SESSION_ATTACHMENT_REWRITE_MAX_BYTES,
        AttachmentRewriteTooLarge
    );
    Ok(())
}

fn codex_clipboard_file_name(file_name: &str) -> bool {
    file_name.starts_with("codex-clipboard-")
}

fn stable_codex_session_image_path(codex_home: &Path, raw_path: &str) -> Result<Option<String>> {
    let decoded_source = decode_codex_session_path(raw_path);
    let source = Path::new(decoded_source.as_ref());
    if !source.is_absolute() {
        return Ok(None);
    }
    let Some(file_name) = source.file_name().and_then(|name| name.to_str()) else {
        return Ok(None);
    };
    if !codex_clipboard_file_name(file_name) {
        return Ok(None);
    }

    let destination = codex_home
        .join(SESSION_IMAGE_ATTACHMENT_DIR)
        .join(file_name);
    if !path_is_regular_file(&destination)? {
        if !codex_clipboard_source_is_persistable(source) || !path_is_regular_file(source)? {
            return Ok(None);
        }
        copy_shared_codex_file(source, &destination)?;
    }
    Ok(Some(render_codex_session_path(&destination, raw_path)))
}

fn stable_codex_session_attachment_path(
    codex_home: &Path,
    raw_path: &str,
) -> Result<Option<String>> {
    let decoded_source = decode_codex_session_path(raw_path);
    let source = Path::new(decoded_source.as_ref());
    if !source.is_absolute() {
        return Ok(None);
    }
    let Some(relative_attachment_path) = codex_attachment_path_suffix(source) else {
        return Ok(None);
    };
    let destination = codex_home
        .join(SESSION_ATTACHMENT_DIR)
        .join(relative_attachment_path);
    if !path_is_regular_file(&destination)? {
        if !path_is_regular_file(source)? {
            return Ok(None);
        }
        copy_shared_codex_file(source, &destination)?;
    }
    Ok(Some(render_codex_session_path(&destination, raw_path)))
}

fn render_codex_session_path(path: &Path, raw_path: &str) -> String {
    let rendered = path.display().to_string();
    #[cfg(windows)]
    {
        path_codec::render_session_path(&rendered, raw_path).expect("session path rendering failed")
    }
    #[cfg(not(windows))]
    {
        let _ = raw_path;
        rendered
    }
}

fn decode_codex_session_path(raw_path: &str) -> Cow<'_, str> {
    #[cfg(windows)]
    {
        Cow::Owned(path_codec::decode_session_path(raw_path).expect("session path decoding failed"))
    }
    #[cfg(not(windows))]
    {
        Cow::Borrowed(raw_path)
    }
}

#[cfg(test)]
#[path = "../tests/src/image_attachments/path_codec.rs"]
mod path_codec_tests;

fn codex_attachment_path_suffix(path: &Path) -> Option<PathBuf> {
    let components: Vec<_> = path.components().collect();
    let attachment_index = components
        .iter()
        .position(|component| component.as_os_str().to_str() == Some(SESSION_ATTACHMENT_DIR))?;
    let id_component = components.get(attachment_index + 1)?;
    let file_component = components.get(attachment_index + 2)?;
    if components.get(attachment_index + 3).is_some() {
        return None;
    }
    let id = id_component.as_os_str().to_str()?;
    if id.trim().is_empty() || id.contains(std::path::MAIN_SEPARATOR) || id == "." || id == ".." {
        return None;
    }
    let file_name = file_component.as_os_str().to_str()?;
    if file_name.trim().is_empty()
        || file_name.contains(std::path::MAIN_SEPARATOR)
        || file_name == "."
        || file_name == ".."
        || !codex_attachment_file_name_is_persistable(file_name)
    {
        return None;
    }
    Some(PathBuf::from(id_component.as_os_str()).join(file_component.as_os_str()))
}

fn codex_attachment_file_name_is_persistable(file_name: &str) -> bool {
    file_name.starts_with("pasted-text-")
        || file_name.starts_with("image-")
        || file_name == goal_file::GOAL_OBJECTIVE_FILE_NAME
}

fn codex_clipboard_source_is_persistable(source: &Path) -> bool {
    prodex_core::path_is_under_root(&env::temp_dir(), source)
}

fn path_is_regular_file(path: &Path) -> Result<bool> {
    match fs::symlink_metadata(path) {
        Ok(metadata) => Ok(metadata.file_type().is_file()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(err) => Err(err).with_context(|| format!("failed to inspect {}", path.display())),
    }
}

#[cfg(test)]
mod compressed_tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn compressed_rollout_attachment_is_rewritten_and_persisted() {
        let root = env::temp_dir().join(format!(
            "prodex-compressed-attachment-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(root.join("sessions")).unwrap();
        let source = env::temp_dir().join(format!("codex-clipboard-{}.png", std::process::id()));
        fs::write(&source, b"image").unwrap();
        let session = root.join("sessions/rollout-00000000-0000-0000-0000-000000000001.jsonl.zst");
        let contents = format!("<image path=\"{}\">\n", source.display());
        fs::write(
            &session,
            zstd::stream::encode_all(contents.as_bytes(), 3).unwrap(),
        )
        .unwrap();
        let rewritten = persist_codex_session_file_image_attachments(&root, &session)
            .unwrap()
            .unwrap();
        assert!(rewritten.contains("image_attachments"));
        assert_eq!(
            fs::read(
                root.join("image_attachments")
                    .join(source.file_name().unwrap())
            )
            .unwrap(),
            b"image"
        );
        let _ = fs::remove_file(source);
        let _ = fs::remove_dir_all(root);
    }
}

#[cfg(test)]
#[path = "../tests/src/image_attachments.rs"]
mod tests;
