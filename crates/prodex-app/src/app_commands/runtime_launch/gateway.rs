use super::*;

#[derive(Clone, Copy)]
pub(super) struct GatewayProviderLaunch<'a> {
    preset: SuperExternalProvider,
    pub(super) upstream_base_url: &'a str,
}

impl GatewayProviderLaunch<'_> {
    pub(super) fn select(
        self,
        paths: &AppPaths,
        state: &AppState,
        request: &RuntimeLaunchRequest<'_>,
    ) -> Result<RuntimeLaunchSelection> {
        let cli_key = request.external_provider_api_key;
        let profile_name = match self.preset {
            SuperExternalProvider::Anthropic
                if runtime_anthropic_api_keys_from_request_or_env(cli_key)?.is_none() =>
            {
                Some(resolve_anthropic_runtime_launch_profile_name(state, None)?)
            }
            SuperExternalProvider::Copilot
                if runtime_copilot_api_keys_from_request_or_env(cli_key)?.is_none() =>
            {
                Some(resolve_copilot_runtime_launch_profile_name(state, None)?)
            }
            SuperExternalProvider::Kiro => {
                Some(resolve_kiro_runtime_launch_profile_name(state, None)?)
            }
            SuperExternalProvider::Anthropic
            | SuperExternalProvider::Copilot
            | SuperExternalProvider::DeepSeek
            | SuperExternalProvider::Gemini => None,
            SuperExternalProvider::OpenCode => bail!("OpenCode Go is available through prodex s"),
        };
        let Some(profile_name) = profile_name else {
            return Ok(RuntimeLaunchSelection::profileless_local(
                paths,
                Some(CodexModelProviderSetting {
                    provider_id: self.preset.model_provider_id().to_string(),
                    source: CodexModelProviderSource::CliOverride,
                }),
            ));
        };
        anyhow::ensure!(
            state.profiles.get(&profile_name).is_some_and(|profile| {
                runtime_external_provider_matches_profile(self.preset.as_str(), &profile.provider)
            }),
            "gateway provider '{}' requires a matching imported or signed-in profile",
            self.preset.as_str()
        );
        let mut selection = RuntimeLaunchSelection::resolve(
            paths,
            state,
            Some(&profile_name),
            request.model_provider_override,
            request.profile_v2_name,
            request.external_provider,
            cli_key,
        )?;
        selection.explicit_profile_requested = false;
        Ok(selection)
    }
}

pub(crate) fn prepare_gateway_runtime(
    mut request: RuntimeLaunchRequest<'_>,
    preset: Option<SuperExternalProvider>,
    listen_addr: Option<SocketAddr>,
) -> Result<PreparedRuntimeLaunch> {
    let gateway_provider = preset.map(|preset| GatewayProviderLaunch {
        preset,
        upstream_base_url: request
            .base_url
            .unwrap_or_else(|| preset.default_base_url()),
    });
    if let Some(gateway_provider) = gateway_provider {
        validate_credential_free_http_url(
            gateway_provider.upstream_base_url,
            "runtime upstream base URL",
        )?;
        request.model_provider_override = Some(gateway_provider.preset.model_provider_id());
        request.external_provider = Some(gateway_provider.preset.as_str());
    }
    RuntimeLaunchPreparationBuilder::from_request(request, gateway_provider)?
        .build_with_proxy_listen(false, listen_addr, gateway_provider)
}
