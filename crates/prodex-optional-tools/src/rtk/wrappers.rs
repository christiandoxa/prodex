use anyhow::{Result, ensure};

const MAX_INPUT_BYTES: usize = 1_048_576;
const MAX_ARGUMENTS: usize = 4_096;

#[derive(Clone, Copy)]
pub(super) enum WrapperPlatform {
    Posix,
    Windows,
}

#[derive(Clone, Copy)]
pub(super) enum WrapperScript<'a> {
    Command {
        rtk: &'a str,
        command: &'a str,
        subcommands: &'a [&'a str],
    },
    Shell {
        command: &'a str,
        arguments: &'a [&'a str],
    },
    Unavailable {
        command: &'a str,
    },
}

pub(super) fn render_rtk_wrapper(
    platform: WrapperPlatform,
    wrapper: WrapperScript<'_>,
    state_paths: Option<[&str; 3]>,
) -> Result<String> {
    let (rtk, command, arguments) = match wrapper {
        WrapperScript::Command {
            rtk,
            command,
            subcommands,
        } => (Some(rtk), command, subcommands),
        WrapperScript::Shell { command, arguments } => (None, command, arguments),
        WrapperScript::Unavailable { command } => (None, command, &[][..]),
    };
    ensure!(
        arguments.len() <= MAX_ARGUMENTS,
        "RTK wrapper supports at most {MAX_ARGUMENTS} arguments"
    );
    let total = rtk
        .into_iter()
        .chain(std::iter::once(command))
        .chain(arguments.iter().copied())
        .chain(state_paths.into_iter().flatten())
        .try_fold(0_usize, |total, value| total.checked_add(value.len()));
    ensure!(
        total.is_some_and(|total| total <= MAX_INPUT_BYTES),
        "RTK wrapper inputs exceed the 1 MiB limit"
    );
    Ok(match wrapper {
        WrapperScript::Command {
            rtk,
            command,
            subcommands,
        } => render_command(platform, rtk, command, subcommands, state_paths),
        WrapperScript::Shell { command, arguments } => {
            render_shell(platform, command, arguments, state_paths)
        }
        WrapperScript::Unavailable { command } => {
            let message = format!(
                "prodex: {command} requested but '{command}' is not installed or not on PATH"
            );
            match platform {
                WrapperPlatform::Posix => {
                    let message = platform.quote(&message);
                    format!("#!/usr/bin/env sh\necho {message} >&2\nexit 127\n")
                }
                WrapperPlatform::Windows => {
                    let message = platform.escape(&message);
                    format!("@echo off\r\n>&2 echo {message}\r\nexit /b 127\r\n")
                }
            }
        }
    })
}

fn render_command(
    platform: WrapperPlatform,
    rtk: &str,
    command: &str,
    subcommands: &[&str],
    state_paths: Option<[&str; 3]>,
) -> String {
    let rtk = platform.quote(rtk);
    let command = platform.quote(command);
    let state = platform.state_exports(state_paths);
    match platform {
        WrapperPlatform::Posix => {
            let routing = if subcommands.is_empty() {
                format!("export PRODEX_RTK_AUTO_WRAP_DEPTH=1\n{state}exec {rtk} {command} \"$@\"\n")
            } else {
                let pattern = subcommands
                    .iter()
                    .map(|subcommand| subcommand.replace('|', "\\|"))
                    .collect::<Vec<_>>()
                    .join("|");
                format!(
                    "for prodex_rtk_arg in \"$@\"; do\n  case \"$prodex_rtk_arg\" in\n    {pattern})\n      export PRODEX_RTK_AUTO_WRAP_DEPTH=1\n      {state}exec {rtk} {command} \"$@\"\n      ;;\n  esac\ndone\nexec {command} \"$@\"\n",
                )
            };
            format!(
                "#!/usr/bin/env sh\nif [ \"${{PRODEX_RTK_DISABLE_AUTO_WRAP:-}}\" = \"1\" ] || [ -n \"${{PRODEX_RTK_AUTO_WRAP_DEPTH:-}}\" ]; then\n  exec {command} \"$@\"\nfi\n{routing}",
            )
        }
        WrapperPlatform::Windows => {
            let checks = if subcommands.is_empty() {
                String::new()
            } else {
                let checks = subcommands
                    .iter()
                    .map(|subcommand| {
                        let subcommand = platform.escape(subcommand);
                        format!("if /I \"%~1\"==\"{subcommand}\" goto prodex_rtk_wrap\r\n")
                    })
                    .collect::<String>();
                format!(
                    ":prodex_rtk_scan\r\nif \"%~1\"==\"\" goto prodex_rtk_raw\r\n{checks}shift\r\ngoto prodex_rtk_scan\r\n:prodex_rtk_wrap\r\n",
                )
            };
            format!(
                "@echo off\r\nif \"%PRODEX_RTK_DISABLE_AUTO_WRAP%\"==\"1\" goto prodex_rtk_raw\r\nif defined PRODEX_RTK_AUTO_WRAP_DEPTH goto prodex_rtk_raw\r\n{checks}set \"PRODEX_RTK_AUTO_WRAP_DEPTH=1\"\r\n{state}{rtk} {command} %*\r\nexit /b %ERRORLEVEL%\r\n:prodex_rtk_raw\r\n{command} %*\r\nexit /b %ERRORLEVEL%\r\n",
            )
        }
    }
}

fn render_shell(
    platform: WrapperPlatform,
    command: &str,
    arguments: &[&str],
    state_paths: Option<[&str; 3]>,
) -> String {
    let state = platform.state_exports(state_paths);
    let command = platform.quote(command);
    let arguments = arguments
        .iter()
        .map(|argument| format!(" {}", platform.quote(argument)))
        .collect::<String>();
    match platform {
        WrapperPlatform::Posix => {
            format!("#!/usr/bin/env sh\n{state}exec {command}{arguments} \"$@\"\n")
        }
        WrapperPlatform::Windows => {
            format!("@echo off\r\n{state}{command}{arguments} %*\r\nexit /b %ERRORLEVEL%\r\n")
        }
    }
}

impl WrapperPlatform {
    fn escape(self, value: &str) -> String {
        match self {
            Self::Posix => value.replace('\'', "'\\''"),
            Self::Windows => value.replace('%', "%%"),
        }
    }

    fn quote(self, value: &str) -> String {
        let quote = match self {
            Self::Posix => '\'',
            Self::Windows => '"',
        };
        format!("{quote}{}{quote}", self.escape(value))
    }

    fn state_exports(self, paths: Option<[&str; 3]>) -> String {
        let Some(paths) = paths else {
            return String::new();
        };
        ["RTK_DB_PATH", "RTK_TEE_DIR", "RTK_AUDIT_DIR"]
            .into_iter()
            .zip(paths)
            .map(|(key, value)| match self {
                Self::Posix => format!("export {key}={}\n", self.quote(value)),
                Self::Windows => format!("set \"{key}={}\"\r\n", self.escape(value)),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_wrapper_preserves_literal_percent_and_batch_line_endings() {
        let script = render_rtk_wrapper(
            WrapperPlatform::Windows,
            WrapperScript::Shell {
                command: r"C:\test-user\tool 100%.exe",
                arguments: &["100%", "two words"],
            },
            Some([r"C:\test-user\history 100%.db", r"C:\tee", r"C:\audit"]),
        )
        .unwrap();
        assert_eq!(
            script,
            concat!(
                "@echo off\r\n",
                "set \"RTK_DB_PATH=C:\\test-user\\history 100%%.db\"\r\n",
                "set \"RTK_TEE_DIR=C:\\tee\"\r\n",
                "set \"RTK_AUDIT_DIR=C:\\audit\"\r\n",
                "\"C:\\test-user\\tool 100%%.exe\" \"100%%\" \"two words\" %*\r\n",
                "exit /b %ERRORLEVEL%\r\n",
            )
        );
    }

    #[test]
    fn wrapper_limits_apply_to_total_input_bytes_and_argument_count() {
        let large = "x".repeat(MAX_INPUT_BYTES - "rtk".len());
        let arguments = vec![""; MAX_ARGUMENTS + 1];
        for (arguments, states, valid) in [
            (&[large.as_str()][..], None, true),
            (&[large.as_str()][..], Some(["", "", "x"]), false),
            (&arguments[..MAX_ARGUMENTS], None, true),
            (&arguments[..], None, false),
        ] {
            assert_eq!(
                render_rtk_wrapper(
                    WrapperPlatform::Posix,
                    WrapperScript::Shell {
                        command: "rtk",
                        arguments,
                    },
                    states,
                )
                .is_ok(),
                valid
            );
        }
    }
}
