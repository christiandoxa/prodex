use crate::ProviderId;
use crate::runtime_metadata::PRODEX_DEEPSEEK_DEFAULT_MODEL;
use crate::surface::{
    PRODEX_ANTHROPIC_DEFAULT_MODEL, PRODEX_COPILOT_DEFAULT_MODEL, PRODEX_KIRO_DEFAULT_MODEL,
};

type FallbackRule = (&'static [&'static str], &'static [&'static str]);

pub(super) fn configured_models(provider: ProviderId, model: &str) -> &'static [&'static str] {
    let rules = match provider {
        ProviderId::Anthropic => ANTHROPIC,
        ProviderId::Copilot => COPILOT,
        ProviderId::DeepSeek => DEEPSEEK,
        ProviderId::Gemini => GEMINI,
        ProviderId::Kiro => KIRO,
        ProviderId::OpenAi | ProviderId::Local | ProviderId::OpenCode => &[],
    };
    rules
        .iter()
        .find(|(aliases, _)| {
            aliases
                .iter()
                .any(|alias| model.eq_ignore_ascii_case(alias))
        })
        .map_or(&[], |(_, candidates)| *candidates)
}

const ANTHROPIC: &[FallbackRule] = &[
    (
        &["", "auto", "default"],
        &[
            PRODEX_ANTHROPIC_DEFAULT_MODEL,
            "claude-opus-5-5",
            "claude-haiku-4-5",
        ],
    ),
    (&["opus", "best"], &["claude-opus-5-5", "claude-sonnet-5-5"]),
    (
        &["sonnet", "pro"],
        &["claude-sonnet-5-5", "claude-opus-5-5"],
    ),
    (
        &["haiku", "flash"],
        &["claude-haiku-4-5", "claude-sonnet-5-5"],
    ),
];

const COPILOT: &[FallbackRule] = &[
    (
        &["", "auto", "default", "codex", "pro"],
        &[PRODEX_COPILOT_DEFAULT_MODEL, "gpt-6.1-sol", "gpt-5.3-codex"],
    ),
    (&["astra"], &["gpt-6-astra", "gpt-6.1-sol", "gpt-6-luna"]),
    (&["sol"], &["gpt-6.1-sol", "gpt-6-sol", "gpt-6-luna"]),
    (&["terra"], &["gpt-6.1-terra", "gpt-6.1-sol"]),
    (&["luna"], &["gpt-6-luna", "gpt-6.1-sol"]),
    (&["gpt-5.5"], &["gpt-5.5", "gpt-6.1-sol", "gpt-5.3-codex"]),
    (&["gpt-5.4"], &["gpt-5.4", "gpt-6.1-sol", "gpt-5.3-codex"]),
    (
        &["gpt-5.3-codex"],
        &["gpt-5.3-codex", "gpt-6.1-sol", "gpt-6-luna"],
    ),
    (
        &["claude", "sonnet"],
        &["claude-sonnet-5.5", "gpt-6.1-sol", "gpt-5.3-codex"],
    ),
    (
        &["gemini"],
        &["gemini-3.8-flash", "gpt-6.1-sol", "gpt-5.3-codex"],
    ),
];

const DEEPSEEK: &[FallbackRule] = &[
    (
        &["", "auto", "pro"],
        &[PRODEX_DEEPSEEK_DEFAULT_MODEL, "deepseek-flash"],
    ),
    (&["flash"], &["deepseek-flash", "deepseek-v4-pro"]),
];

const GEMINI: &[FallbackRule] = &[
    (
        &["", "auto", "auto-gemini-3"],
        &[
            "gemini-3.1-pro-preview",
            "gemini-3.8-flash",
            "gemini-3.7-flash",
            "gemini-3.6-flash",
            "gemini-3.5-flash",
            "gemini-3-flash-preview",
            "gemini-2.5-pro",
            "gemini-2.5-flash",
        ],
    ),
    (
        &["chat-compression-default"],
        &[
            "gemini-3.8-flash",
            "gemini-3.5-flash",
            "gemini-3-flash-preview",
            "gemini-2.5-flash",
        ],
    ),
    (
        &["auto-gemini-2.5"],
        &["gemini-2.5-pro", "gemini-2.5-flash"],
    ),
    (
        &["gemini-3.1-pro-preview-customtools"],
        &[
            "gemini-3.1-pro-preview-customtools",
            "gemini-3.1-pro-preview",
            "gemini-3.8-flash",
            "gemini-3.7-flash",
            "gemini-3.6-flash",
            "gemini-3.5-flash",
            "gemini-2.5-pro",
        ],
    ),
    (
        &["gemini-3.1-pro-preview"],
        &[
            "gemini-3.1-pro-preview",
            "gemini-3.8-flash",
            "gemini-3.7-flash",
            "gemini-3.6-flash",
            "gemini-2.5-pro",
        ],
    ),
    (
        &["gemini-3-pro-preview"],
        &[
            "gemini-3.1-pro-preview",
            "gemini-3.8-flash",
            "gemini-2.5-pro",
        ],
    ),
    (
        &["gemini-3.8-flash"],
        &[
            "gemini-3.8-flash",
            "gemini-3.7-flash",
            "gemini-3.6-flash",
            "gemini-3.5-flash",
            "gemini-2.5-flash",
        ],
    ),
    (
        &["gemini-3.7-flash"],
        &[
            "gemini-3.7-flash",
            "gemini-3.8-flash",
            "gemini-3.6-flash",
            "gemini-3.5-flash",
            "gemini-2.5-flash",
        ],
    ),
    (
        &["gemini-3.6-flash"],
        &[
            "gemini-3.6-flash",
            "gemini-3.7-flash",
            "gemini-3.8-flash",
            "gemini-3.5-flash",
            "gemini-2.5-flash",
        ],
    ),
    (
        &["gemini-3.5-flash"],
        &[
            "gemini-3.5-flash",
            "gemini-3.8-flash",
            "gemini-3.7-flash",
            "gemini-3.6-flash",
            "gemini-2.5-flash",
        ],
    ),
    (
        &["gemini-3-flash-preview"],
        &[
            "gemini-3-flash-preview",
            "gemini-3.8-flash",
            "gemini-3.5-flash",
            "gemini-2.5-flash",
        ],
    ),
    (
        &["gemini-3-flash"],
        &["gemini-3.8-flash", "gemini-3.5-flash", "gemini-2.5-flash"],
    ),
    (&["pro"], &["gemini-3.1-pro-preview", "gemini-2.5-pro"]),
    (
        &["flash"],
        &[
            "gemini-3.8-flash",
            "gemini-3.7-flash",
            "gemini-3.6-flash",
            "gemini-3.5-flash",
            "gemini-3-flash-preview",
            "gemini-2.5-flash",
        ],
    ),
    (
        &["flash-lite"],
        &[
            "gemini-3.5-flash-lite",
            "gemini-3.1-flash-lite",
            "gemini-2.5-flash-lite",
        ],
    ),
    (
        &["gemini-3.1-flash-lite"],
        &[
            "gemini-3.1-flash-lite",
            "gemini-3.5-flash-lite",
            "gemini-2.5-flash-lite",
        ],
    ),
];

const KIRO: &[FallbackRule] = &[(
    &["", "auto", "default", "claude", "sonnet"],
    &[PRODEX_KIRO_DEFAULT_MODEL],
)];
