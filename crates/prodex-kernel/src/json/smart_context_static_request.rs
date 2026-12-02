//! Exact static prompt field and role classifiers.
use crate::KernelError;

fn validate_static_boundary(text: &str) -> Result<(), KernelError> {
    if text.len() > 64 * 1024 * 1024 {
        return Err(KernelError::InvalidInput);
    }
    Ok(())
}

pub fn smart_context_static_prompt_key(key: &str) -> Result<bool, KernelError> {
    validate_static_boundary(key)?;
    Ok(matches!(key, "instructions" | "system" | "developer"))
}

pub fn smart_context_static_prompt_role(role: &str) -> Result<bool, KernelError> {
    validate_static_boundary(role)?;
    Ok(matches!(role, "system" | "developer"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn static_prompt_boundary_preserves_exact_keys_and_roles() {
        for (value, field, role) in [
            ("instructions", true, false),
            ("system", true, true),
            ("developer", true, true),
            ("user", false, false),
            ("SYSTEM", false, false),
            (" system", false, false),
            ("developer\u{2003}", false, false),
            ("", false, false),
            ("東京🧭", false, false),
        ] {
            assert_eq!(smart_context_static_prompt_key(value), Ok(field), "{value}");
            assert_eq!(smart_context_static_prompt_role(value), Ok(role), "{value}");
        }
    }
}
