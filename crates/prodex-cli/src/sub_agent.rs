use prodex_provider_core::ProviderId;
use serde::{Deserialize, Serialize};
use std::fmt;
use std::num::NonZeroU16;
use std::str::FromStr;

pub const SUPER_SUB_AGENT_DEFAULT_PROVIDER: ProviderId = ProviderId::OpenAi;
pub const DEFAULT_SUB_AGENT_MAX_CONCURRENCY: u16 = 4;
pub const HARD_MAX_SUB_AGENT_CONCURRENCY: u16 = 64;
pub const SUB_AGENT_MAX_CONCURRENCY_PRESETS: [u16; 4] = [4, 8, 16, 32];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SubAgentConcurrencySource {
    Default,
    Preset,
    Custom,
}

impl SubAgentConcurrencySource {
    pub const fn label(self) -> &'static str {
        match self {
            Self::Default => "Prodex default",
            Self::Preset => "explicit preset",
            Self::Custom => "custom",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(
    try_from = "SubAgentMaxConcurrencyWire",
    into = "SubAgentMaxConcurrencyWire"
)]
pub struct SubAgentMaxConcurrency {
    value: NonZeroU16,
    source: SubAgentConcurrencySource,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct SubAgentMaxConcurrencyWire {
    value: u16,
    source: SubAgentConcurrencySource,
}

impl SubAgentMaxConcurrency {
    pub fn new(value: u16, source: SubAgentConcurrencySource) -> Result<Self, String> {
        let value = NonZeroU16::new(value)
            .filter(|value| value.get() <= HARD_MAX_SUB_AGENT_CONCURRENCY)
            .ok_or_else(|| format!(
                "maximum active sub-agents must be between 1 and {HARD_MAX_SUB_AGENT_CONCURRENCY}"
            ))?;
        Ok(Self { value, source })
    }

    pub const fn get(self) -> u16 {
        self.value.get()
    }

    pub const fn source(self) -> SubAgentConcurrencySource {
        self.source
    }
}

impl Default for SubAgentMaxConcurrency {
    fn default() -> Self {
        Self::new(
            DEFAULT_SUB_AGENT_MAX_CONCURRENCY,
            SubAgentConcurrencySource::Default,
        )
        .expect("built-in sub-agent concurrency default must be valid")
    }
}

impl FromStr for SubAgentMaxConcurrency {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let value = value.trim();
        if value == "default" {
            return Ok(Self::default());
        }
        // Check every byte first so malformed values keep their syntax error even after overflow.
        if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
            return Err(format!(
                "invalid maximum active sub-agents: expected default or an integer from 1 to {HARD_MAX_SUB_AGENT_CONCURRENCY}"
            ));
        }
        let value = value.parse::<u16>().map_err(|_| format!(
            "invalid maximum active sub-agents: expected an integer from 1 to {HARD_MAX_SUB_AGENT_CONCURRENCY}"
        ))?;
        let source = if SUB_AGENT_MAX_CONCURRENCY_PRESETS.contains(&value) {
            SubAgentConcurrencySource::Preset
        } else {
            SubAgentConcurrencySource::Custom
        };
        Self::new(value, source)
    }
}

impl TryFrom<SubAgentMaxConcurrencyWire> for SubAgentMaxConcurrency {
    type Error = String;

    fn try_from(value: SubAgentMaxConcurrencyWire) -> Result<Self, Self::Error> {
        Self::new(value.value, value.source)
    }
}

impl From<SubAgentMaxConcurrency> for SubAgentMaxConcurrencyWire {
    fn from(value: SubAgentMaxConcurrency) -> Self {
        Self {
            value: value.get(),
            source: value.source(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum SubAgentReasoningEffort {
    None,
    Minimal,
    Low,
    Medium,
    High,
    #[serde(rename = "xhigh")]
    XHigh,
    Max,
    Ultra,
}

impl SubAgentReasoningEffort {
    pub const ALL: [Self; 8] = [
        Self::None,
        Self::Minimal,
        Self::Low,
        Self::Medium,
        Self::High,
        Self::XHigh,
        Self::Max,
        Self::Ultra,
    ];

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::None => "none",
            Self::Minimal => "minimal",
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
            Self::XHigh => "xhigh",
            Self::Max => "max",
            Self::Ultra => "ultra",
        }
    }
}

impl FromStr for SubAgentReasoningEffort {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let value = value.trim();
        Self::ALL.into_iter().find(|effort| value.eq_ignore_ascii_case(effort.as_str()))
            .ok_or_else(|| {
                let other = value.to_ascii_lowercase();
                format!(
                    "invalid sub-agent reasoning effort: expected none, minimal, low, medium, high, xhigh, max, or ultra, got {other:?}"
                )
            })
    }
}

pub type SubAgentModelReasoningEffort = SubAgentReasoningEffort;

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub struct SubAgentConfig {
    pub provider: ProviderId,
    pub model: Option<String>,
    pub model_reasoning_effort: Option<SubAgentReasoningEffort>,
    pub url: Option<String>,
    #[serde(default)]
    pub max_concurrency: SubAgentMaxConcurrency,
}

impl fmt::Debug for SubAgentConfig {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_struct("SubAgentConfig")
            .field("provider", &self.provider)
            .field("model_configured", &self.model.is_some())
            .field("model_reasoning_effort", &self.model_reasoning_effort)
            .field("url_configured", &self.url.is_some())
            .field("max_concurrency", &self.max_concurrency)
            .finish()
    }
}

impl Default for SubAgentConfig {
    fn default() -> Self {
        Self {
            provider: SUPER_SUB_AGENT_DEFAULT_PROVIDER,
            model: None,
            model_reasoning_effort: None,
            url: None,
            max_concurrency: SubAgentMaxConcurrency::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum SubAgentPreference {
    Unspecified,
    Enabled(SubAgentConfig),
    Disabled,
}

pub type SuperSubAgentConfig = SubAgentConfig;
pub type SuperSubAgentPreference = SubAgentPreference;
pub type SuperSubAgentReasoningEffort = SubAgentReasoningEffort;

#[derive(Clone, PartialEq, Eq)]
pub enum SuperLaunchTarget {
    Fresh,
    Exec,
    Resume { session_id: String },
}

pub type SubAgentLaunchTarget = SuperLaunchTarget;

impl fmt::Debug for SuperLaunchTarget {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("SuperLaunchTarget")
            .field(&self.redacted_label())
            .finish()
    }
}

impl SuperLaunchTarget {
    pub fn redacted_label(&self) -> &'static str {
        match self {
            Self::Fresh => "fresh",
            Self::Exec => "exec",
            Self::Resume { .. } => "resume <SESSION_UUID>",
        }
    }
}

pub fn parse_sub_agent_provider(value: &str) -> Result<ProviderId, String> {
    ProviderId::parse(value).ok_or_else(|| {
        let supported = prodex_provider_core::PROVIDER_IMPLEMENTATION_ORDER
            .iter()
            .map(|provider| provider.label())
            .collect::<Vec<_>>()
            .join(", ");
        format!("invalid --sub-agent-provider: supported values are {supported}, got {value:?}")
    })
}

pub fn parse_sub_agent_model(value: &str) -> Result<String, String> {
    (!value.trim().is_empty())
        .then(|| value.to_owned())
        .ok_or_else(|| "--sub-agent-model must be nonempty".to_string())
}

pub fn parse_sub_agent_reasoning_effort(value: &str) -> Result<SubAgentReasoningEffort, String> {
    value.parse()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProviderUrlViolation {
    LocalRequiresUrl,
    NonLocalRejectsUrl,
}

/// Validates the relationship between a sub-agent provider and its endpoint.
pub const fn sub_agent_provider_url_violation(
    provider: Option<ProviderId>,
    url_present: bool,
) -> Option<ProviderUrlViolation> {
    match (provider, url_present) {
        (Some(ProviderId::Local), false) => Some(ProviderUrlViolation::LocalRequiresUrl),
        (Some(ProviderId::Local), true) | (_, false) => None,
        (_, true) => Some(ProviderUrlViolation::NonLocalRejectsUrl),
    }
}

pub fn parse_sub_agent_url(value: &str) -> Result<String, String> {
    crate::runtime_args::validate_credential_free_http_url(value, "--sub-agent-url")?;
    Ok(value.to_owned())
}

pub fn parse_sub_agent_max_concurrency(value: &str) -> Result<SubAgentMaxConcurrency, String> {
    value.parse()
}

impl fmt::Display for SubAgentReasoningEffort {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[cfg(test)]
mod concurrency_tests {
    use super::*;

    #[test]
    fn concurrency_errors_preserve_public_messages() {
        assert_eq!(
            "1e2".parse::<SubAgentMaxConcurrency>().unwrap_err(),
            "invalid maximum active sub-agents: expected default or an integer from 1 to 64"
        );
        assert_eq!(
            "999999999999999999999"
                .parse::<SubAgentMaxConcurrency>()
                .unwrap_err(),
            "invalid maximum active sub-agents: expected an integer from 1 to 64"
        );
        assert_eq!(
            "65".parse::<SubAgentMaxConcurrency>().unwrap_err(),
            "maximum active sub-agents must be between 1 and 64"
        );
        assert_eq!(
            " XHIGH ".parse::<SubAgentReasoningEffort>().unwrap(),
            SubAgentReasoningEffort::XHigh
        );
        assert_eq!(
            " EXTREME ".parse::<SubAgentReasoningEffort>().unwrap_err(),
            r#"invalid sub-agent reasoning effort: expected none, minimal, low, medium, high, xhigh, max, or ultra, got "extreme""#
        );
    }

    #[test]
    fn maximum_active_sub_agents_are_typed_and_bounded() {
        assert_eq!(SubAgentMaxConcurrency::default().get(), 4);
        for value in ["default", "4", "8", "16", "32", "1", "23", "64"] {
            assert!(value.parse::<SubAgentMaxConcurrency>().is_ok(), "{value}");
        }
        for value in [
            "",
            "   ",
            "0",
            "65",
            "-1",
            "1.5",
            "1e2",
            "999999999999999999999",
        ] {
            assert!(value.parse::<SubAgentMaxConcurrency>().is_err(), "{value}");
        }
        assert_eq!(
            "4".parse::<SubAgentMaxConcurrency>().unwrap().source(),
            SubAgentConcurrencySource::Preset
        );
        assert_eq!(
            "23".parse::<SubAgentMaxConcurrency>().unwrap().source(),
            SubAgentConcurrencySource::Custom
        );
    }
}
