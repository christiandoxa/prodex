use clap::{Parser, Subcommand};
use std::ffi::OsString;

mod help;
mod ping;
mod presidio;
mod profile;
mod runtime_args;
mod runtime_features;
mod session_context;
mod sub_agent;
pub(crate) mod super_provider_limits;

pub use help::RUNTIME_PROXY_DOCTOR_TAIL_BYTES;
use help::*;
pub use ping::*;
pub use presidio::*;
pub use profile::*;
pub use runtime_args::*;
pub use runtime_features::*;
pub use session_context::*;
pub use sub_agent::*;
pub use super_provider_limits::{
    SUPER_COPILOT_DEFAULT_AUTO_COMPACT_LIMIT, SUPER_COPILOT_DEFAULT_CONTEXT_WINDOW,
    super_copilot_prompt_token_limit_for_model,
};

#[derive(Parser, Debug)]
#[command(
    name = "prodex",
    version,
    about = "Manage multiple Codex account profiles with profile-local auth and shared Codex state.",
    after_help = CLI_TOP_LEVEL_AFTER_HELP
)]
pub struct Cli {
    #[command(subcommand)]
    pub command: Commands,
}

#[derive(Subcommand, Debug)]
pub enum Commands {
    #[command(
        subcommand,
        about = "Add, inspect, remove, and activate managed profiles.",
        after_help = CLI_PROFILE_AFTER_HELP
    )]
    Profile(ProfileCommands),
    #[command(
        name = "use",
        about = "Set the active profile used by commands that omit --profile."
    )]
    UseProfile(ProfileSelector),
    #[command(about = "Show the active profile and its CODEX_HOME details.")]
    Current,
    #[command(
        about = "Summarize Prodex version, profiles, runtime policy, logs, and secret backend."
    )]
    Info(InfoArgs),
    #[command(
        about = "Monitor profiles, quota resets, token efficiency, and Prodex resource usage."
    )]
    Status(StatusArgs),
    #[command(
        about = "Follow redacted Prodex runtime logs.",
        after_help = "Examples:
  prodex log
  prodex log last
  prodex log upstream
  prodex log --json"
    )]
    Log(LogArgs),
    #[command(
        subcommand,
        about = "Inspect shared Codex session metadata.",
        after_help = CLI_SESSION_AFTER_HELP
    )]
    Session(SessionCommands),
    #[command(
        about = "Inspect local state, Codex resolution, quota readiness, and runtime logs.",
        after_help = CLI_DOCTOR_AFTER_HELP
    )]
    Doctor(DoctorArgs),
    #[command(
        trailing_var_arg = true,
        about = "Run provider login flows, using Prodex profiles where supported.",
        after_help = CLI_LOGIN_AFTER_HELP
    )]
    Login(CodexPassthroughArgs),
    #[command(about = "Run codex logout for the selected or active profile.")]
    Logout(LogoutArgs),
    #[command(about = "Update Prodex from the latest verified GitHub release binary.")]
    Update(ProdexUpdateArgs),
    #[command(
        about = "Inspect live quota for one profile or the whole profile pool.",
        after_help = CLI_QUOTA_AFTER_HELP
    )]
    Quota(QuotaArgs),
    #[command(
        about = "Redeem one reset credit manually for a named OpenAI/Codex profile.",
        after_help = CLI_REDEEM_AFTER_HELP
    )]
    Redeem(RedeemArgs),
    #[command(
        subcommand,
        about = "Send lightweight prompt checks through ready profiles."
    )]
    Ping(PingCommands),
    #[command(
        trailing_var_arg = true,
        about = "Run codex through prodex with quota preflight and eligible pre-commit rotation.",
        after_help = CLI_RUN_AFTER_HELP
    )]
    Run(RunArgs),
    #[command(
        trailing_var_arg = true,
        visible_alias = "s",
        about = "YOLO shortcut for the Super tool stack with opt-in Presidio.",
        after_help = CLI_SUPER_AFTER_HELP
    )]
    Super(Box<SuperArgs>),
    #[command(about = "Run a lean OpenAI-compatible provider gateway.")]
    Gateway(GatewayArgs),
    #[command(name = "__super-expose", hide = true)]
    SuperExpose(Box<SuperExposeArgs>),
    #[command(name = "__runtime-broker", hide = true)]
    RuntimeBroker(RuntimeBrokerArgs),
    #[command(name = "__mcp-jsonl-bridge", hide = true)]
    McpJsonlBridge(McpJsonlBridgeArgs),
    #[command(name = "__sub-agent-exec", hide = true)]
    SubAgentExec(SubAgentExecArgs),
}

impl Commands {
    pub fn launches_runtime(&self) -> bool {
        matches!(
            self,
            Self::Run(_)
                | Self::Super(_)
                | Self::Gateway(_)
                | Self::SuperExpose(_)
                | Self::RuntimeBroker(_)
        )
    }

    pub fn process_label(&self) -> &'static str {
        match self {
            Self::Profile(_) => "profile",
            Self::UseProfile(_) => "use",
            Self::Current => "current",
            Self::Info(_) => "info",
            Self::Status(_) => "status",
            Self::Log(_) => "log",
            Self::Session(_) => "session",
            Self::Doctor(_) => "doctor",
            Self::Login(_) => "login",
            Self::Logout(_) => "logout",
            Self::Update(_) => "update",
            Self::Quota(_) => "quota",
            Self::Redeem(_) => "redeem",
            Self::Ping(_) => "ping",
            Self::Run(_) => "run",
            Self::Super(_) => "super",
            Self::Gateway(_) => "gateway",
            Self::SuperExpose(_) => "super-expose",
            Self::RuntimeBroker(_) => "__runtime-broker",
            Self::McpJsonlBridge(_) => "__mcp-jsonl-bridge",
            Self::SubAgentExec(_) => "__sub-agent-exec",
        }
    }
}

pub fn parse_cli_command_from<I, T>(args: I) -> std::result::Result<Commands, clap::Error>
where
    I: IntoIterator<Item = T>,
    T: Into<OsString>,
{
    let raw_args = args.into_iter().map(Into::into).collect::<Vec<_>>();
    let raw_args = reassemble_super_expose_alias(&raw_args)?;
    let raw_args = rewrite_super_compat_args(raw_args);
    let parse_args = if should_default_cli_invocation_to_run(&raw_args) {
        rewrite_cli_args_as_run(&raw_args)
    } else {
        raw_args
    };
    let command = Cli::try_parse_from(parse_args.clone())?.command;
    let mut command = rewrite_positioned_super_alias(&parse_args, command);
    restore_super_literal_boundary(&parse_args, &mut command);
    if let Commands::Quota(args) = &mut command
        && !args.all
        && args.profile.is_none()
        && !args.raw
    {
        args.all = true;
        args.detail = true;
    }
    Ok(command)
}

fn reassemble_super_expose_alias(args: &[OsString]) -> Result<Vec<OsString>, clap::Error> {
    let argument_views = args.iter().map(|arg| arg.to_str()).collect::<Vec<_>>();
    let expose_index = prodex_mojo_core::launch::find_super_expose_alias_index(&argument_views)
        .map_err(|error| {
            clap::Error::raw(
                clap::error::ErrorKind::ValueValidation,
                format!("failed to scan super expose alias: {error:?}"),
            )
        })?;
    let Some(expose_index) = expose_index else {
        return Ok(args.to_vec());
    };

    let mut rewritten = Vec::with_capacity(args.len().saturating_sub(1));
    rewritten.push(args[0].clone());
    rewritten.push(OsString::from("__super-expose"));
    rewritten.extend(
        args.iter()
            .enumerate()
            .skip(1)
            .filter(|(position, _)| *position != 1 && *position != expose_index)
            .map(|(_, arg)| arg.clone()),
    );
    Ok(rewritten)
}

fn rewrite_positioned_super_alias(args: &[OsString], mut command: Commands) -> Commands {
    if super_literal_boundary(args).is_none()
        && let Commands::Super(super_args) = &mut command
        && super_args.provider.is_none()
        && super_args.url.is_none()
        && let Some(provider) = super_provider_alias(super_args.codex_args.first())
    {
        super_args.provider = Some(provider);
        super_args.codex_args.remove(0);
    }
    command
}

fn super_provider_alias(argument: Option<&OsString>) -> Option<SuperExternalProvider> {
    match argument.and_then(|arg| arg.to_str()) {
        Some("gemini") => Some(SuperExternalProvider::Gemini),
        Some("deepseek") => Some(SuperExternalProvider::DeepSeek),
        _ => None,
    }
}

fn is_super_invocation(args: &[OsString]) -> bool {
    matches!(
        args.get(1).and_then(|arg| arg.to_str()),
        Some("super" | "s")
    )
}

fn super_literal_boundary(args: &[OsString]) -> Option<usize> {
    if !is_super_invocation(args) {
        return None;
    }
    args.iter()
        .enumerate()
        .skip(2)
        .find_map(|(index, arg)| (arg == "--").then_some(index))
}

fn restore_super_literal_boundary(args: &[OsString], command: &mut Commands) {
    let Some(boundary_index) = super_literal_boundary(args) else {
        return;
    };
    let Commands::Super(super_args) = command else {
        return;
    };
    if super_args.codex_args.contains(&OsString::from("--")) {
        return;
    }

    let suffix = &args[(boundary_index + 1)..];
    let insertion_index = super_args.codex_args.len().saturating_sub(suffix.len());
    if super_args.codex_args[insertion_index..] == *suffix {
        super_args
            .codex_args
            .insert(insertion_index, OsString::from("--"));
    }
}

fn rewrite_super_compat_args(mut args: Vec<OsString>) -> Vec<OsString> {
    if is_super_invocation(&args) && super_provider_alias(args.get(2)).is_some() {
        args.insert(2, "--provider".into());
    }
    args
}

pub fn should_default_cli_invocation_to_run(args: &[OsString]) -> bool {
    !matches!(
        args.get(1).and_then(|arg| arg.to_str()),
        Some(
            "-h" | "--help"
                | "-V"
                | "--version"
                | "profile"
                | "use"
                | "current"
                | "info"
                | "status"
                | "log"
                | "session"
                | "doctor"
                | "login"
                | "logout"
                | "update"
                | "quota"
                | "redeem"
                | "ping"
                | "run"
                | "super"
                | "s"
                | "gateway"
                | "gui"
                | "dashboard"
                | "claude"
                | "help"
                | "__super-expose"
                | "__runtime-broker"
                | "__mcp-jsonl-bridge"
                | "__sub-agent-exec"
        )
    )
}

pub fn is_codex_command_server_subcommand(args: &[OsString]) -> bool {
    matches!(
        args.first().and_then(|arg| arg.to_str()),
        Some("mcp-server" | "app-server" | "exec-server")
    )
}

pub fn rewrite_cli_args_as_run(args: &[OsString]) -> Vec<OsString> {
    let mut rewritten = Vec::with_capacity(args.len() + 1);
    rewritten.push(
        args.first()
            .cloned()
            .unwrap_or_else(|| OsString::from("prodex")),
    );
    rewritten.push(OsString::from("run"));
    rewritten.extend(args.iter().skip(1).cloned());
    rewritten
}

#[cfg(test)]
#[path = "../tests/src/lib.rs"]
mod tests;
