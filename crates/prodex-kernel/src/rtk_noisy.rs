//! RTK shell classification and insertion.

use crate::KernelError;
use crate::rtk_shell::{ShellRewrite, rewrite};

/// Inserts the RTK prefix at the first noisy command segment.
pub fn wrapped_shell_command(command: &str) -> Result<Option<String>, KernelError> {
    rewrite(command, ShellRewrite::Wrap)
}

/// Prefixes the complete command when any segment is noisy.
pub fn prefixed_noisy_shell_command(command: &str) -> Result<Option<String>, KernelError> {
    rewrite(command, ShellRewrite::Prefix)
}

#[cfg(test)]
mod tests {
    use super::{prefixed_noisy_shell_command, wrapped_shell_command};

    #[test]
    fn kernel_rtk_parser_handles_shell_boundaries_and_quotes() {
        assert_eq!(
            wrapped_shell_command("printf 'a; b' && cargo test").unwrap(),
            Some("printf 'a; b' && rtk cargo test".to_string())
        );
        assert_eq!(wrapped_shell_command("git 'cargo test'").unwrap(), None);
    }

    #[test]
    fn kernel_rtk_parser_preserves_large_shell_command_without_abi_failure() {
        let command = format!("rg {}", "x".repeat(5 * 1024 * 1024));
        let rewritten = wrapped_shell_command(&command).unwrap().unwrap();
        assert_eq!(rewritten, format!("rtk {command}"));
    }

    #[test]
    fn kernel_rtk_parser_skips_oversized_environment_values_before_noisy_command() {
        let command = format!("CACHE={} cargo test", "z".repeat(5000));
        let rewritten = wrapped_shell_command(&command).unwrap().unwrap();
        assert_eq!(rewritten, command.replace(" cargo test", " rtk cargo test"));
    }

    #[test]
    fn kernel_rtk_parser_handles_assignments_unicode_space_and_subcommands() {
        assert_eq!(
            wrapped_shell_command("RUST_LOG=é\u{3000}cargo\u{3000}test").unwrap(),
            Some("RUST_LOG=é\u{3000}rtk cargo\u{3000}test".to_string())
        );
        assert_eq!(wrapped_shell_command("cargo fmt").unwrap(), None);
        assert_eq!(
            prefixed_noisy_shell_command("cd /repo && cargo check").unwrap(),
            Some("rtk cd /repo && cargo check".to_string())
        );
    }
}
