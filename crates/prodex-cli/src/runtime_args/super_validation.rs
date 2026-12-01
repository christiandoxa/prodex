use super::SuperArgs;
use prodex_mojo_core::sub_agent_policy::{self, ProviderUrlViolation};
use prodex_provider_core::ProviderId;

pub(super) fn validate_super_mode_compatibility(args: &SuperArgs) -> Result<(), String> {
    validate_sub_agent_flags(args)?;

    let has_provider = args.provider.is_some() || args.url.is_some();
    let error = if args.auto_rotate && args.no_auto_rotate {
        "--auto-rotate conflicts with --no-auto-rotate"
    } else if args.presidio && args.no_presidio {
        "--presidio conflicts with --no-presidio"
    } else if args.no_presidio
        && args
            .required_tools
            .contains(&prodex_optional_tools::OptionalToolId::Presidio)
    {
        "--no-presidio conflicts with --require-tool presidio"
    } else if args.provider.is_some() && args.url.is_some() {
        "--provider conflicts with --url"
    } else if args.base_url.is_some() && args.url.is_some() {
        "--base-url conflicts with --url"
    } else if args.api_key.is_some() && !has_provider {
        "--api-key requires --provider or --url"
    } else if (args.local_context_window.is_some() || args.local_auto_compact_token_limit.is_some())
        && !has_provider
    {
        "context-window options require --provider or --url"
    } else if args.sub_agent
        && args
            .codex_args
            .first()
            .is_some_and(|argument| argument == "gui")
    {
        "--sub-agent is unsupported with the Codex Desktop frontend"
    } else {
        return Ok(());
    };
    Err(error.into())
}

pub(super) fn validate_sub_agent_flags(args: &SuperArgs) -> Result<(), String> {
    let sub_agent_model_nonempty = args
        .sub_agent_model
        .as_deref()
        .map(sub_agent_policy::model_nonempty)
        .transpose()
        .map_err(|_| "sub-agent model validation failed")?
        .unwrap_or(false);
    let provider_url_violation = sub_agent_policy::provider_url_violation(
        args.sub_agent_provider == Some(ProviderId::Local),
        args.sub_agent_url.is_some(),
    )
    .map_err(|_| "sub-agent provider URL policy failed")?;
    let has_details = args.sub_agent_provider.is_some()
        || args.sub_agent_model.is_some()
        || args.sub_agent_model_reasoning_effort.is_some()
        || args.sub_agent_url.is_some()
        || args.sub_agent_max_concurrency.is_some();

    let error = if args.sub_agent && args.no_sub_agent {
        "--sub-agent conflicts with --no-sub-agent"
    } else if !args.sub_agent && has_details {
        "sub-agent detail flags require explicit --sub-agent"
    } else if args.sub_agent_model.is_some() && !sub_agent_model_nonempty {
        "--sub-agent-model must be nonempty"
    } else {
        match provider_url_violation {
            Some(ProviderUrlViolation::LocalRequiresUrl) => {
                "local sub-agent provider requires --sub-agent-url"
            }
            Some(ProviderUrlViolation::NonLocalRejectsUrl) => {
                "--sub-agent-url requires --sub-agent-provider local"
            }
            None => return Ok(()),
        }
    };
    Err(error.into())
}
