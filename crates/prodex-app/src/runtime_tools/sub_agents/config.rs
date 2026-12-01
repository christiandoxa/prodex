use anyhow::{Result, bail};
use prodex_cli::{
    ProviderUrlViolation, SubAgentConfig, SubAgentReasoningEffort, SuperLaunchTarget,
    sub_agent_provider_url_violation,
};
use prodex_provider_core::{ProviderId, ProviderModelReasoningError, provider_model_spec};

use super::ResolvedSuperSubAgent;

pub(super) fn resolve_sub_agent_model(
    provider: ProviderId,
    model: Option<&str>,
    effort: Option<SubAgentReasoningEffort>,
) -> Result<Option<String>> {
    let model = model.map(|model| {
        provider_model_spec(provider, model)
            .map(|spec| spec.id.to_string())
            .unwrap_or_else(|| model.to_string())
    });
    if let Some(effort) = effort {
        match crate::effective_provider_model_reasoning_resolution(
            provider,
            model.as_deref(),
            Some(effort.as_str()),
        ) {
            Ok(_) => {}
            Err(ProviderModelReasoningError::InvalidCatalog) => {
                bail!("provider model reasoning catalog is invalid");
            }
            Err(ProviderModelReasoningError::UnsupportedEffort) => {
                let effort_model = model
                    .as_deref()
                    .or_else(|| {
                        prodex_provider_core::provider_runtime_metadata(provider)
                            .map(|metadata| metadata.default_model)
                    })
                    .unwrap_or("unknown");
                bail!(
                    "reasoning effort {} is unsupported for {} model {}; choose a catalogued effort or omit the explicit effort",
                    effort.as_str(),
                    provider.label(),
                    effort_model
                );
            }
        }
    }
    Ok(model)
}

pub(crate) fn resolve_super_sub_agent_config(
    config: SubAgentConfig,
    target: SuperLaunchTarget,
) -> Result<ResolvedSuperSubAgent> {
    let provider = config.provider;
    let model_input = config.model.as_deref();
    if model_input.is_some_and(|model| model.trim().is_empty()) {
        bail!("--sub-agent-model must be nonempty");
    }
    let model = resolve_sub_agent_model(provider, model_input, config.model_reasoning_effort)?;
    let url = config
        .url
        .as_deref()
        .map(prodex_cli::parse_sub_agent_url)
        .transpose()
        .map_err(anyhow::Error::msg)?;
    match sub_agent_provider_url_violation(Some(provider), url.is_some()) {
        Some(ProviderUrlViolation::LocalRequiresUrl) => {
            bail!("local sub-agent provider requires --sub-agent-url");
        }
        Some(ProviderUrlViolation::NonLocalRejectsUrl) => {
            bail!("--sub-agent-url is only supported with the local sub-agent provider");
        }
        None => {}
    }

    Ok(ResolvedSuperSubAgent {
        provider,
        model,
        effort: config.model_reasoning_effort,
        url,
        max_concurrency: config.max_concurrency,
        target,
        presidio_enabled: false,
        required_tools: Vec::new(),
        recursion_disabled: true,
    })
}
