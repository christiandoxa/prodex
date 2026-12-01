use crate::MojoError;

#[path = "profile_export/copilot.rs"]
mod copilot;
pub use copilot::{
    copilot_models_api_url, copilot_platform_label, copilot_user_api_origin,
    copilot_version_triplet,
};

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct ProfileImportStringView {
    ptr: u64,
    len: u64,
}

impl ProfileImportStringView {
    pub(crate) fn from(value: Option<&str>) -> Result<Self, MojoError> {
        let Some(value) = value else {
            return Ok(Self::default());
        };
        Ok(Self {
            ptr: u64::try_from(value.as_ptr() as usize).map_err(|_| MojoError::InvalidInput)?,
            len: u64::try_from(value.len()).map_err(|_| MojoError::InvalidInput)?,
        })
    }
}
