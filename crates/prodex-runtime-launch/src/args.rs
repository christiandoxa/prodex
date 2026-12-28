use crate::RuntimeProxyCodexEndpoint;
use runtime_proxy_crate as runtime_proxy;
use std::ffi::{OsStr, OsString};
use std::net::SocketAddr;

pub fn runtime_proxy_codex_passthrough_args(
    runtime_proxy: Option<RuntimeProxyCodexEndpoint<'_>>,
    user_args: &[OsString],
) -> Vec<OsString> {
    runtime_proxy
        .map(|proxy| {
            let args = if let Some(local_provider_id) = proxy.local_model_provider_id {
                runtime_proxy_local_model_provider_codex_args(
                    proxy.listen_addr,
                    proxy.openai_mount_path,
                    local_provider_id,
                    user_args,
                )
            } else if proxy.force_http_responses {
                runtime_proxy_governed_http_codex_args(
                    proxy.listen_addr,
                    proxy.openai_mount_path,
                    user_args,
                )
            } else if proxy.openai_mount_path == runtime_proxy::RUNTIME_PROXY_OPENAI_MOUNT_PATH {
                runtime_proxy_codex_args(proxy.listen_addr, user_args)
            } else {
                runtime_proxy_codex_args_with_mount_path(
                    proxy.listen_addr,
                    proxy.openai_mount_path,
                    user_args,
                )
            };
            runtime_proxy_realtime_codex_args(
                proxy.realtime_ws_base_url,
                proxy.realtime_ws_model,
                &args,
            )
        })
        .unwrap_or_else(|| user_args.to_vec())
}

fn runtime_proxy_governed_http_codex_args(
    listen_addr: SocketAddr,
    openai_mount_path: &str,
    user_args: &[OsString],
) -> Vec<OsString> {
    runtime_proxy_openai_provider_codex_args(
        listen_addr,
        openai_mount_path,
        user_args,
        /*force_http_responses*/ true,
    )
}

fn governed_http_config_insertion_index(args: &[OsString]) -> usize {
    let Some(first) = first_codex_positional(args, 0) else {
        return args.len();
    };
    if is_codex_exec_command(&args[first]) {
        let nested = first_codex_positional(args, first + 1);
        if let Some(resume) = nested.filter(|&index| args[index] == "resume") {
            return first_codex_positional(args, resume + 1).unwrap_or(args.len());
        }
        nested.unwrap_or(args.len())
    } else if args[first] == "resume" {
        first_codex_positional(args, first + 1).unwrap_or(args.len())
    } else {
        first
    }
}

pub fn normalize_run_codex_args(args: &[OsString]) -> Vec<OsString> {
    normalize_run(args.to_vec())
}

fn normalize_run(mut args: Vec<OsString>) -> Vec<OsString> {
    let Some(first) = first_codex_positional(&args, 0)
        .filter(|&index| args[index].to_str().is_some_and(is_hyphenated_session_id))
    else {
        return args;
    };
    let tail = args.split_off(first);
    let mut output = Vec::with_capacity(first + tail.len() + 1);
    append_without_thread_source(&mut output, &args, false);
    output.push("resume".into());
    output.extend(tail);
    output
}

fn is_hyphenated_session_id(value: &str) -> bool {
    value.len() == 36
        && value.bytes().enumerate().all(|(index, byte)| {
            if matches!(index, 8 | 13 | 18 | 23) {
                byte == b'-'
            } else {
                byte.is_ascii_hexdigit()
            }
        })
}

pub fn codex_resume_session_id(args: &[OsString]) -> Option<&str> {
    codex_resume_session_argument(args).map(|(_, session)| session)
}

pub fn codex_resume_requested(args: &[OsString]) -> bool {
    codex_resume_command(args).is_some()
}

/// Return the exact argument slot and value selected by an explicit resume command.
pub fn codex_resume_session_argument(args: &[OsString]) -> Option<(usize, &str)> {
    let start = codex_resume_command(args)? + 1;
    let index = first_codex_positional(args, start)?;
    let session = args[index].to_str()?;
    (!args[start..index].iter().any(|arg| arg == "--last")).then_some((index, session))
}

fn codex_resume_command(args: &[OsString]) -> Option<usize> {
    let first = first_codex_positional(args, 0)?;
    if args[first] == "resume" {
        Some(first)
    } else if is_codex_exec_command(&args[first]) {
        first_codex_positional(args, first + 1).filter(|&index| args[index] == "resume")
    } else {
        None
    }
}

fn first_codex_positional(args: &[OsString], mut index: usize) -> Option<usize> {
    while let Some(argument) = args.get(index) {
        match argument.to_str() {
            Some("--") => return None,
            Some("-") | None => return Some(index),
            Some(flag) if codex_option_takes_value(flag) => index += 2,
            Some(flag) if flag.starts_with('-') => index += 1,
            Some(_) => return Some(index),
        }
    }
    None
}

fn codex_option_takes_value(flag: &str) -> bool {
    matches!(
        flag,
        "-c" | "--config"
            | "-i"
            | "--image"
            | "-m"
            | "--model"
            | "--local-provider"
            | "-p"
            | "--profile"
            | "--profile-v2"
            | "-P"
            | "-s"
            | "--sandbox"
            | "-C"
            | "--cd"
            | "--add-dir"
            | "-a"
            | "--ask-for-approval"
            | "--enable"
            | "--disable"
            | "--remote"
            | "--env"
            | "--remote-auth-token-env"
            | "--output-schema"
            | "-o"
            | "--output-last-message"
            | "--color"
            | "--thread-source"
            | "--cyber-access-program"
    )
}

pub fn retarget_codex_tui_resume_args(args: &[OsString], session_id: &str) -> Vec<OsString> {
    retarget_resume(args, session_id, false)
}

pub fn retarget_codex_exec_resume_args(args: &[OsString], session_id: &str) -> Vec<OsString> {
    retarget_resume(args, session_id, true)
}

fn retarget_resume(args: &[OsString], session_id: &str, exec: bool) -> Vec<OsString> {
    let command = first_codex_positional(args, 0);
    let prefix_end = command.unwrap_or_else(|| literal_tail_start(args));
    let mut output = Vec::with_capacity(args.len() + 3);
    append_without_thread_source(&mut output, &args[..prefix_end], exec);
    if exec {
        output.push("exec".into());
    }
    output.extend([OsString::from("resume"), session_id.into()]);
    if let Some(command) = command {
        let tail = &args[command + 1..];
        let options = &tail[..literal_tail_start(tail)];
        let mut start = 0;
        while let Some(positional) = first_codex_positional(options, start) {
            append_without_thread_source(&mut output, &options[start..positional], exec);
            start = positional + 1;
        }
        append_without_thread_source(&mut output, &options[start..], exec);
    }
    output
}

fn append_without_thread_source(output: &mut Vec<OsString>, args: &[OsString], drop_last: bool) {
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == "--thread-source" {
            args.next();
        } else if !(drop_last && arg == "--last")
            && !arg
                .to_str()
                .is_some_and(|arg| arg.starts_with("--thread-source="))
        {
            output.push(arg.clone());
        }
    }
}

fn literal_tail_start(args: &[OsString]) -> usize {
    args.iter()
        .position(|arg| arg == "--")
        .unwrap_or(args.len())
}

/// Detect an explicit native Cloud launch without interpreting option values or literal text.
pub fn codex_cloud_requested(args: &[OsString]) -> bool {
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--cloud") => return true,
            Some("--") => break,
            Some(option) if codex_option_takes_value(option) => {
                args.next();
            }
            _ => {}
        }
    }
    false
}

pub fn is_codex_exec_invocation(args: &[OsString]) -> bool {
    first_codex_positional(args, 0).is_some_and(|first| is_codex_exec_command(&args[first]))
}

fn is_codex_exec_command(arg: &OsStr) -> bool {
    matches!(arg.to_str(), Some("exec" | "e"))
}

/// Resolve the workspace for an interactive Codex session. Ignore option
/// values and the literal prompt tail when interpreting the command.
pub fn codex_tui_workspace(args: &[OsString], cwd: &std::path::Path) -> Option<std::path::PathBuf> {
    let args = &args[..literal_tail_start(args)];
    let command = first_codex_positional(args, 0).and_then(|i| args[i].to_str());
    if matches!(
        command,
        Some(
            "exec"
                | "e"
                | "review"
                | "login"
                | "logout"
                | "mcp"
                | "plugin"
                | "app-server"
                | "remote-control"
                | "app"
                | "completion"
                | "update"
                | "doctor"
                | "sandbox"
                | "debug"
                | "queue"
                | "archive"
                | "delete"
                | "migrate-rollouts"
                | "migrate-nfs-db"
                | "unarchive"
                | "exec-server"
                | "mcp-server"
                | "features"
                | "help"
        )
    ) {
        return None;
    }
    let mut workspace = cwd.to_path_buf();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        match arg.to_str() {
            Some("-C" | "--cd") => workspace = cwd.join(iter.next()?),
            Some("--ephemeral" | "--cloud" | "--help" | "-h" | "-V" | "--version") => return None,
            Some(flag) if codex_option_takes_value(flag) => {
                iter.next()?;
            }
            Some(flag) => {
                if let Some(path) = flag.strip_prefix("--cd=").or_else(|| {
                    flag.strip_prefix("-C")
                        .map(|v| v.strip_prefix('=').unwrap_or(v))
                }) {
                    workspace = cwd.join(path);
                }
            }
            None => {}
        }
    }
    Some(workspace)
}

pub fn runtime_launch_cli_model(args: &[OsString]) -> Option<String> {
    let mut arguments = args[..literal_tail_start(args)].iter();
    while let Some(argument) = arguments.next() {
        let Some(argument) = argument.to_str() else {
            continue;
        };
        let model = match argument {
            "--model" | "-m" => arguments.next().and_then(|value| value.to_str()),
            option if codex_option_takes_value(option) => {
                arguments.next();
                None
            }
            value => value.strip_prefix("--model=").or_else(|| {
                value
                    .strip_prefix("-m")
                    .map(|value| value.trim_start_matches('='))
            }),
        };
        if let Some(model) = model.filter(|value| !value.trim().is_empty()) {
            return Some(model.to_owned());
        }
    }
    None
}

pub fn runtime_proxy_codex_args(listen_addr: SocketAddr, user_args: &[OsString]) -> Vec<OsString> {
    runtime_proxy_codex_args_with_mount_path(
        listen_addr,
        runtime_proxy::RUNTIME_PROXY_OPENAI_MOUNT_PATH,
        user_args,
    )
}

pub fn runtime_proxy_codex_args_with_mount_path(
    listen_addr: SocketAddr,
    openai_mount_path: &str,
    user_args: &[OsString],
) -> Vec<OsString> {
    runtime_proxy_openai_provider_codex_args(
        listen_addr,
        openai_mount_path,
        user_args,
        /*force_http_responses*/ false,
    )
}

fn runtime_proxy_openai_provider_codex_args(
    listen_addr: SocketAddr,
    openai_mount_path: &str,
    user_args: &[OsString],
    force_http_responses: bool,
) -> Vec<OsString> {
    // Keep the native OpenAI identity for resume and its HTTPS account bootstrap.
    // The local mount controls Responses transport while retaining that identity.
    let args = scope_codex_exec_config_args(user_args);
    let transport_prefix = if force_http_responses {
        runtime_proxy::RUNTIME_PROXY_HTTP_ONLY_PREFIX
    } else {
        ""
    };
    let proxy_openai_base = format!(
        "http://{listen_addr}{transport_prefix}{}",
        normalize_mount_path(openai_mount_path)
    );
    let overrides = [
        ("model_provider".to_string(), toml_string_literal("openai")),
        (
            "openai_base_url".to_string(),
            toml_string_literal(&proxy_openai_base),
        ),
    ];
    // Rewrite scoped overrides in place so resume flags retain the governed endpoint.
    let (mut args, replaced) = rewrite_codex_config_overrides(&args, &overrides);
    for (index, (key, value)) in overrides.iter().enumerate() {
        if !replaced[index] {
            let insert_at = governed_http_config_insertion_index(&args);
            args.splice(
                insert_at..insert_at,
                [
                    OsString::from("-c"),
                    OsString::from(format!("{key}={value}")),
                ],
            );
        }
    }
    args
}

pub fn runtime_proxy_local_model_provider_codex_args(
    listen_addr: SocketAddr,
    mount_path: &str,
    local_provider_id: &str,
    user_args: &[OsString],
) -> Vec<OsString> {
    let proxy_base = format!("http://{listen_addr}{}", normalize_mount_path(mount_path));
    let provider_base_key = format!("model_providers.{local_provider_id}.base_url");
    let overrides = [(provider_base_key, toml_string_literal(&proxy_base))];
    let (mut args, replaced) = rewrite_codex_config_overrides(user_args, &overrides);
    if !replaced[0] {
        let insert_at = codex_config_override_insertion_index(&args);
        args.splice(
            insert_at..insert_at,
            [
                OsString::from("-c"),
                OsString::from(format!("{}={}", overrides[0].0, overrides[0].1)),
            ],
        );
    }
    args
}

fn runtime_proxy_realtime_codex_args(
    realtime_ws_base_url: Option<&str>,
    realtime_ws_model: Option<&str>,
    user_args: &[OsString],
) -> Vec<OsString> {
    let mut overrides = Vec::new();
    if let Some(base_url) = realtime_ws_base_url.filter(|value| !value.trim().is_empty()) {
        overrides.push((
            "experimental_realtime_ws_base_url".to_string(),
            toml_string_literal(base_url),
        ));
    }
    if let Some(model) = realtime_ws_model.filter(|value| !value.trim().is_empty()) {
        overrides.push((
            "experimental_realtime_ws_model".to_string(),
            toml_string_literal(model),
        ));
    }
    if overrides.is_empty() {
        return user_args.to_vec();
    }

    let (mut args, replaced) = rewrite_codex_config_overrides(user_args, &overrides);

    for (index, (key, value)) in overrides.iter().enumerate() {
        if !replaced[index] {
            let insert_at = codex_config_override_insertion_index(&args);
            args.splice(
                insert_at..insert_at,
                [
                    OsString::from("-c"),
                    OsString::from(format!("{key}={value}")),
                ],
            );
        }
    }
    args
}

fn rewrite_codex_config_overrides(
    user_args: &[OsString],
    overrides: &[(String, String)],
) -> (Vec<OsString>, Vec<bool>) {
    let mut output = user_args.to_vec();
    let mut replaced = vec![false; overrides.len()];
    let mut arguments = user_args.iter().enumerate();
    while let Some((position, argument)) = arguments.next() {
        let Some(argument) = argument.to_str() else {
            continue;
        };
        let (position, prefix, assignment) = match argument {
            "--" => break,
            "-c" | "--config" => {
                let Some((position, value)) = arguments.next() else {
                    break;
                };
                (position, "", value.to_str())
            }
            argument => match argument.strip_prefix("--config=") {
                Some(value) => (position, "--config=", Some(value)),
                None => (position, "-c", argument.strip_prefix("-c")),
            },
        };
        let Some((key, _)) = assignment.and_then(|value| value.split_once('=')) else {
            continue;
        };
        let key = key.trim();
        if key.is_empty() {
            continue;
        }
        if let Some(index) = overrides.iter().position(|(name, _)| name == key) {
            let value = &overrides[index].1;
            output[position] = OsString::from(format!("{prefix}{key}={value}"));
            replaced[index] = true;
        }
    }
    (output, replaced)
}

#[cfg(test)]
#[test]
fn config_rewrite_uses_first_override_and_preserves_literal_tail() {
    let args = ["-c", "--", "--config=x=old", "--", "-cx=literal"].map(OsString::from);
    let overrides = [("x".into(), "first".into()), ("x".into(), "second".into())];
    let expected = ["-c", "--", "--config=x=first", "--", "-cx=literal"].map(OsString::from);
    assert_eq!(
        rewrite_codex_config_overrides(&args, &overrides),
        (expected.to_vec(), vec![true, false])
    );
    assert_eq!(
        rewrite_codex_config_overrides(&args, &[]),
        (args.to_vec(), vec![])
    );
}

fn codex_config_override_insertion_index(args: &[OsString]) -> usize {
    first_codex_positional(args, 0)
        .or_else(|| args.iter().position(|arg| arg == "--"))
        .unwrap_or(args.len())
}

fn normalize_mount_path(mount_path: &str) -> String {
    prodex_kernel::rich::runtime_proxy_mount_path(mount_path)
        .expect("kernel runtime proxy mount-path policy returned invalid output")
}

pub fn prepare_codex_launch_args(
    args: &[OsString],
    full_access_requested: bool,
) -> (Vec<OsString>, bool) {
    let (options, tail) = args.split_at(literal_tail_start(args));
    let mut full_access = full_access_requested;
    let mut normalized = Vec::with_capacity(args.len());
    for arg in options {
        if arg == "--full-access" {
            full_access = true;
        } else {
            normalized.push(normalize_profile_arg(arg));
        }
    }
    normalized.extend_from_slice(tail);
    let mut output = normalize_run(normalized);
    if full_access {
        output.insert(0, "--dangerously-bypass-approvals-and-sandbox".into());
    }
    let review = is_review_invocation(&output);
    (output, review)
}

pub fn scope_codex_exec_config_args(args: &[OsString]) -> Vec<OsString> {
    let Some(exec) =
        first_codex_positional(args, 0).filter(|&index| is_codex_exec_command(&args[index]))
    else {
        return args.to_vec();
    };
    let scoped = scope_config_segment(args, 0, exec);
    let Some(exec) = first_codex_positional(&scoped, 0) else {
        return scoped;
    };
    let start = exec + 1;
    match first_codex_positional(&scoped, start) {
        Some(index) if scoped[index] == "resume" => scope_config_segment(&scoped, start, index),
        _ => scoped,
    }
}

fn scope_config_segment(args: &[OsString], start: usize, command: usize) -> Vec<OsString> {
    let mut output = Vec::with_capacity(args.len());
    output.extend_from_slice(&args[..start]);
    let mut configs = Vec::new();
    let mut index = start;
    while index < command {
        let arg = &args[index];
        let pair = (arg == "-c" || arg == "--config") && index + 1 < command;
        let end = index + if pair { 2 } else { 1 };
        let inline = arg.to_str().is_some_and(|arg| {
            arg.strip_prefix("--config=")
                .or_else(|| arg.strip_prefix("-c"))
                .is_some_and(|value| value.contains('='))
        });
        if pair || inline {
            configs.extend_from_slice(&args[index..end]);
        } else {
            output.extend_from_slice(&args[index..end]);
        }
        index = end;
    }
    output.push(args[command].clone());
    output.extend(configs);
    output.extend_from_slice(&args[command + 1..]);
    output
}

pub fn normalize_codex_profile_args(args: &[OsString]) -> Vec<OsString> {
    let (options, tail) = args.split_at(literal_tail_start(args));
    options
        .iter()
        .map(normalize_profile_arg)
        .chain(tail.iter().cloned())
        .collect()
}

fn normalize_profile_arg(arg: &OsString) -> OsString {
    if arg == "--profile-v2" {
        "--profile".into()
    } else if let Some(profile) = arg
        .to_str()
        .and_then(|arg| arg.strip_prefix("--profile-v2="))
    {
        format!("--profile={profile}").into()
    } else {
        arg.clone()
    }
}

pub fn extract_prodex_dry_run_flag(args: &[OsString]) -> (bool, Vec<OsString>) {
    let (options, tail) = args.split_at(literal_tail_start(args));
    let mut output = Vec::with_capacity(args.len());
    output.extend(options.iter().filter(|&arg| arg != "--dry-run").cloned());
    let requested = output.len() != options.len();
    output.extend_from_slice(tail);
    (requested, output)
}

pub fn prodex_dry_run_requested(args: &[OsString]) -> bool {
    args.iter()
        .take_while(|&arg| arg != "--")
        .any(|arg| arg == "--dry-run")
}

pub fn is_review_invocation(args: &[OsString]) -> bool {
    let Some(command) = first_codex_positional(args, 0) else {
        return false;
    };
    args[command] == "review"
        || (is_codex_exec_command(&args[command])
            && first_codex_positional(args, command + 1).is_some_and(|arg| args[arg] == "review"))
}

fn toml_string_literal(value: &str) -> String {
    prodex_kernel::super_provider_config::toml_string_literal(value)
        .expect("kernel TOML string serializer returned invalid output")
}
