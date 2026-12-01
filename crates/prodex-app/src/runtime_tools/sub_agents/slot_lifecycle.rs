//! Sub-agent slot acquisition, resizing, and launch-boundary validation.

use super::*;
use prodex_cli::HARD_MAX_SUB_AGENT_CONCURRENCY;
use prodex_mojo_core::sub_agent_policy::{
    ConfigUrlState, ConfigValidationAction, config_validation_plan,
};

const SUB_AGENT_LIMIT_EXIT_CODE: i32 = 75;

pub(super) fn reconcile_sub_agent_slots(slot_dir: &Path, limit: u16) -> Result<()> {
    if !(1..=HARD_MAX_SUB_AGENT_CONCURRENCY).contains(&limit) {
        bail!("sub-agent concurrency limit is invalid");
    }
    let mut stale = Vec::new();
    for index in limit..HARD_MAX_SUB_AGENT_CONCURRENCY {
        if let Some(locked) = lock_stale_sub_agent_slot(slot_dir, index)? {
            stale.push(locked);
        }
    }
    remove_stale_sub_agent_slots(&stale)?;
    for index in 0..limit {
        ensure_sub_agent_slot(slot_dir, index)?;
    }
    Ok(())
}

fn lock_stale_sub_agent_slot(slot_dir: &Path, index: u16) -> Result<Option<(PathBuf, File)>> {
    let slot = slot_dir.join(sub_agent_slot_name(index)?);
    let file = match OpenOptions::new().read(true).write(true).open(&slot) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => {
            return Err(error)
                .with_context(|| format!("failed to open stale concurrency slot {index}"));
        }
    };
    match file.try_lock_exclusive() {
        Ok(()) => Ok(Some((slot, file))),
        Err(error) if sub_agent_slot_lock_is_contended(&error) => bail!(
            "cannot reduce sub-agent concurrency while a child holds slot {index}; wait for active children to finish"
        ),
        Err(error) => Err(error).context("failed to inspect stale sub-agent concurrency slot"),
    }
}

fn remove_stale_sub_agent_slots(stale: &[(PathBuf, File)]) -> Result<()> {
    for (slot, _) in stale {
        fs::remove_file(slot).with_context(|| {
            format!("failed to remove stale concurrency slot {}", slot.display())
        })?;
    }
    Ok(())
}

fn ensure_sub_agent_slot(slot_dir: &Path, index: u16) -> Result<()> {
    let slot = slot_dir.join(sub_agent_slot_name(index)?);
    match OpenOptions::new().write(true).create_new(true).open(&slot) {
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error).with_context(|| format!("failed to create {}", slot.display())),
    }
}

pub(super) fn create_private_directory(path: &Path) -> Result<()> {
    fs::create_dir_all(path).with_context(|| format!("failed to create {}", path.display()))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))
            .with_context(|| format!("failed to secure {}", path.display()))?;
    }
    Ok(())
}

pub(super) fn validate_child_launch_spec(spec: &ChildLaunchSpec) -> Result<()> {
    if !spec.executable.is_absolute() {
        bail!("sub-agent executable path must be absolute");
    }
    if spec.recursion_marker != SUB_AGENT_RECURSION_MARKER {
        bail!("sub-agent recursion marker is invalid");
    }
    if !(1..=SUB_AGENT_TASK_MAX_BYTES).contains(&spec.task_max_bytes) {
        bail!("sub-agent task size policy is invalid");
    }
    match provider_url_violation(spec.provider == ProviderId::Local, spec.local_url.is_some()) {
        Some(ProviderUrlViolation::LocalRequiresUrl) => {
            bail!("local child provider requires a URL");
        }
        Some(ProviderUrlViolation::NonLocalRejectsUrl) => {
            bail!("child local URL is valid only for the local provider");
        }
        None => {}
    }
    let parsed_url = spec
        .local_url
        .as_deref()
        .map(prodex_cli::parse_sub_agent_url);
    let url_state = match parsed_url.as_ref() {
        None => ConfigUrlState::Absent,
        Some(Ok(_)) => ConfigUrlState::Valid,
        Some(Err(_)) => ConfigUrlState::Invalid,
    };
    let (model, reasoning) = super::config::provider_model_effort_facts(
        spec.provider,
        spec.model.as_deref(),
        spec.effort,
    );
    let validation = config_validation_plan(
        spec.model.as_deref(),
        reasoning,
        url_state,
        spec.provider == ProviderId::Local,
    );
    match validation {
        ConfigValidationAction::Valid => {}
        ConfigValidationAction::ModelNonempty => {
            bail!("sub-agent model must be nonempty")
        }
        ConfigValidationAction::InvalidReasoningCatalog => {
            bail!("provider model reasoning catalog is invalid")
        }
        ConfigValidationAction::UnsupportedReasoning => {
            let effort = spec
                .effort
                .expect("unsupported child reasoning requires an explicit effort");
            let effort_model = model
                .as_deref()
                .or_else(|| {
                    prodex_provider_core::provider_runtime_metadata(spec.provider)
                        .map(|metadata| metadata.default_model)
                })
                .unwrap_or("unknown");
            bail!(
                "reasoning effort {} is unsupported for {} model {}; choose a catalogued effort or omit the explicit effort",
                effort.as_str(),
                spec.provider.label(),
                effort_model
            );
        }
        ConfigValidationAction::InvalidUrl => {
            let error = parsed_url
                .as_ref()
                .and_then(|result| result.as_ref().err())
                .expect("invalid child URL policy requires a parser error");
            bail!("{error}")
        }
        ConfigValidationAction::LocalRequiresUrl => {
            bail!("local child provider requires a URL")
        }
        ConfigValidationAction::NonLocalRejectsUrl => {
            bail!("child local URL is valid only for the local provider")
        }
    }
    for tool in &spec.required_tools {
        tool.parse::<prodex_optional_tools::OptionalToolId>()
            .map_err(|error| anyhow::anyhow!("invalid required optional tool {tool}: {error}"))?;
    }
    Ok(())
}

#[derive(Debug)]
pub(super) struct SubAgentSlotLease(File);

impl Drop for SubAgentSlotLease {
    fn drop(&mut self) {
        let _ = FileExt::unlock(&self.0);
    }
}

pub(super) fn sub_agent_slot_name(index: u16) -> Result<String> {
    prodex_mojo_core::sub_agent_policy::render_slot_lock_name(index)
        .map_err(|error| anyhow::anyhow!("Mojo sub-agent slot name formatter failed: {error:?}"))
}

pub(super) fn sub_agent_slot_lock_is_contended(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::WouldBlock
        || error
            .raw_os_error()
            .zip(fs2::lock_contended_error().raw_os_error())
            .is_some_and(|(actual, expected)| actual == expected)
}

pub(super) fn acquire_sub_agent_slot(spec: &ChildLaunchSpec) -> Result<SubAgentSlotLease> {
    for index in 0..spec.max_concurrency.get() {
        let path = spec.slot_dir.join(sub_agent_slot_name(index)?);
        let file = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&path)
            .with_context(|| format!("failed to open concurrency slot {index}"))?;
        match file.try_lock_exclusive() {
            Ok(()) => return Ok(SubAgentSlotLease(file)),
            Err(error) if sub_agent_slot_lock_is_contended(&error) => {}
            Err(error) => {
                return Err(error).context("failed to acquire sub-agent concurrency slot");
            }
        }
    }
    Err(crate::command_dispatch::command_exit_error(
        SUB_AGENT_LIMIT_EXIT_CODE,
        "sub-agent concurrency limit reached; wait for an active child to finish before retrying",
    ))
}
