# Runtime Policy Reference

Prodex reads `policy.toml` from the Prodex root, usually `~/.prodex/policy.toml` unless `PRODEX_HOME` is set.
Environment variables override policy values, and unset values fall back to built-in defaults.

The current `prodex-runtime-policy` parser reads only `version`, `[runtime]`,
`[runtime_proxy]`, and `[secrets]`. The enterprise gateway/control-plane
material below records the retired service's configuration and security design.

Runtime and proxy settings are captured in typed startup snapshots. Active
requests and broker polling loops do not re-read those inputs. Configuration
errors report key names without configured values and stop proxy startup before
the listener is bound. Changing these inputs therefore requires a restart.
Legacy lenient environment inputs keep their documented/default behavior and
emit `runtime_config_compatibility_default` with the key name only.

Relative `runtime.log_dir` values are resolved under the Prodex root. `PRODEX_RUNTIME_LOG_DIR` is used as provided.
Live `prodex log stream` and `prodex log upstream` data is published through the authenticated runtime broker and retained only in a bounded in-memory window by default. Raw runtime-log recording is opt-in with `PRODEX_RUNTIME_LOG_RECORD=1`; recorded files remain byte-, count-, total-size-, and age-bounded. `prodex s expose` is the narrow exception: it always records bounded redacted expose activity metadata into the same runtime-log directory so `prodex log` can account for endpoint actions even when raw proxy recording is disabled. Expose audit lines never store the capability URL/token, task or request payload text, environment values, stdin contents, or captured stdout/stderr. Direct `prodex_super_exec` audit events do include a bounded redacted command preview, cwd, argument/environment counts, stdin byte count, timeout, duration, status, and exit metadata so `prodex log` shows what was executed without exposing secret-bearing values.
Use `prodex info` for effective tuning values and `prodex doctor --runtime --json` for the resolved runtime log directory, format, and current `log_path` when recording is enabled.

```bash
prodex doctor --runtime --json
prodex doctor --runtime --json | jq -r '.log_path'
prodex doctor --runtime --json | jq -r '.runtime_logs.directory'
```

## Runtime Keys

Defaults in the active runtime sections are production defaults. Test builds
use smaller timeouts and limits in several places.

| Policy key | Environment override | Default | Meaning |
| --- | --- | --- | --- |
| `runtime.log_dir` | `PRODEX_RUNTIME_LOG_DIR` | OS temp directory, usually `/tmp` on Linux | Directory used for explicit bounded runtime-log recording and legacy-log cleanup. |
| `runtime.log_format` | `PRODEX_RUNTIME_LOG_FORMAT` | `text` | Runtime proxy log format. Valid values: `text`, `json`. |
| `secrets.backend` | `PRODEX_SECRET_BACKEND` | `file` | Backend for Prodex-owned runtime broker capability secrets: `file` or `keyring`. |
| `secrets.keyring_service` | `PRODEX_SECRET_KEYRING_SERVICE` | empty | Exact non-empty, whitespace-free OS-keyring service name, required only when `secrets.backend = "keyring"`. |
| bounded runtime recording | `PRODEX_RUNTIME_LOG_RECORD` | disabled | Explicitly enables bounded raw runtime-log recording. `1`, `true`, `yes`, and `on` enable it; unset or other values keep live telemetry memory/IPC-only. |
| active recorded file | `PRODEX_RUNTIME_LOG_MAX_BYTES` | `64 MiB` | Maximum bytes for one recorded generation; a single complete oversized record is handled without an infinite rotation loop. |
| recorded generations | `PRODEX_RUNTIME_LOG_MAX_FILES` | `5` | Maximum retained recorded log files, including the active generation. |
| recorded directory budget | `PRODEX_RUNTIME_LOG_TOTAL_BYTES` | `256 MiB` | Maximum retained bytes for owned recorded generations. |
| recorded age | `PRODEX_RUNTIME_LOG_MAX_AGE_SECONDS` | `7 days` | Maximum age for inactive recorded generations. |

The file/keyring selector does not change Codex-owned profile `auth.json`, MCP
credentials, or projected secret handling. When keyring is selected, Prodex
lazily migrates an existing runtime broker capability file only after the
keyring write succeeds; keyring account names use a bounded hash instead of the
source path.

## Retained enterprise service-mode design (not active runtime policy)

This section preserves former enterprise security requirements. The current
workspace has no dedicated gateway or control-plane executable, and the current
policy parser does not recognize `service_mode`.

| Policy key | Default | Meaning |
| --- | --- | --- |
| `service_mode` | `gateway` | Typed process role in the former design. `gateway` preserved the data-plane policy contract. `control-plane` was accepted only by a dedicated control-plane entrypoint and required production projected secrets, a projected `role = "admin"` token, shared PostgreSQL or Redis state, and a `required_scope = "control_plane"` workload-identity block as the native mTLS transport identity. Control-plane policies rejected provider, data-plane auth, virtual-key, routing, SSO, outbound observability, request-constraint, and guardrail capabilities. Bank control-plane policies additionally required at least two distinct projected admin principals per explicit tenant. |

The former gateway executable rejected `service_mode = "control-plane"`.
Conversely, `prodex-control-plane serve` required that explicit mode; an absent
policy could not silently start a control-plane listener. The current workspace
does not provide either dedicated executable.

## Retained enterprise gateway settings (not active runtime policy)

The settings and endpoint behavior in this section describe the former enterprise
gateway design. They are retained for security/design traceability only; they are
not read or enforced by the current runtime policy parser or `prodex gateway`.

The former enterprise design used explicit projected gateway credential settings:

| Policy key | Default | Meaning |
| --- | --- | --- |
| `secrets.production` | `false` | When `true`, gateway CLI/environment credential inputs and all gateway `*_env` secret sources are rejected. `gateway.require_auth=true`, `gateway.auth_token_ref` or a referenced virtual key, and `gateway.provider_api_key_ref` are required. |
| `secrets.projected_root` | empty | Read-only directory projected by External Secrets, Secrets Store CSI, or an equivalent workload-identity adapter. Relative paths resolve under the Prodex root. Required with `projected_provider`. |
| `secrets.projected_provider` | empty | Exact provider name that every production `SecretRef.provider` must match. Required with `projected_root`. |

Each `*_ref` in the former gateway design was a TOML object with exact `provider`, `name`, and optional
`version` fields. Resolution happens during gateway startup, before request
serving; secret files are not read on the request hot path.

The current file/keyring selector does not change Codex-owned profile `auth.json`
or MCP credentials; its behavior is documented above under Runtime Keys.

| Policy key | Environment override | Default | Meaning |
| --- | --- | --- | --- |
| `gateway.listen_addr` | none | `127.0.0.1:4000` | Gateway bind address. Non-loopback binds require `--auth-token`, `PRODEX_GATEWAY_TOKEN`, `gateway.auth_token_ref`, or `gateway.virtual_keys`. |
| `gateway.expected_host` | none | Exact loopback listen authority on loopback; required otherwise | Exact HTTP `Host` authority accepted by the control-plane/admin edge. Values are bounded and must not contain a scheme, path, query, userinfo, comma, or whitespace. |
| `gateway.provider` | CLI `--provider` | OpenAI-compatible upstream | Exact provider preset: `anthropic`, `copilot`, `deepseek`, `gemini`, or `kiro`. Unsupported values fail closed instead of falling back to the OpenAI-compatible default. |
| `gateway.harness` | CLI `--harness` | `native` | Model-facing request policy: `native`, `minimal`, or `evaluated`. CLI selection wins; the resolved mode is fixed for the gateway lifetime. |
| `gateway.base_url` | CLI `--base-url`; `OPENAI_BASE_URL` for OpenAI-compatible mode | Provider default, or `https://api.openai.com/v1` | Upstream base URL. Explicit values must be non-empty and whitespace-free. OpenAI-compatible mode appends `/v1` when the URL has no path. |
| OpenAI-compatible upstream API keys | CLI `--api-key`; `OPENAI_API_KEYS`; `OPENAI_API_KEY` | empty unless gateway auth is enabled | Optional upstream provider credentials. Explicit values must resolve to at least one non-empty key; singular `--api-key` and `OPENAI_API_KEY` values must be whitespace-free, while `OPENAI_API_KEYS` may contain comma-, semicolon-, or newline-separated keys. The Mem0 memory gateway applies the same env boundary and treats selected-profile `auth.json` `OPENAI_API_KEY` as an exact singular key. |
| `gateway.require_auth` | none | `false` | Require gateway bearer auth even on loopback. Token value comes from non-empty, whitespace-free `--auth-token`, non-empty, whitespace-free `PRODEX_GATEWAY_TOKEN`, `gateway.auth_token_ref`, or configured virtual keys. |
| `gateway.auth_token_ref` | none | empty | Projected data-plane bearer-token reference. Required in production unless at least one `gateway.virtual_keys[].token_ref` exists. |
| `gateway.provider_api_key_ref` | none | empty | Projected upstream provider API-key reference. Required in production. |
| `gateway.adaptive_routing.enabled` | none | `false` | Enable bounded adaptive recommendations for configured route aliases. At least one `gateway.route_aliases` entry is required. |
| `gateway.adaptive_routing.shadow_mode` | none | `true` | When enabled, compute and log recommendations without changing live selection. When `false`, a recommendation may reorder only fresh pre-commit fallback candidates. |
| `gateway.adaptive_routing.window_size` | none | `128` | Maximum recent outcome/latency observations retained per model, from `1` through `4096`. |
| `gateway.adaptive_routing.min_samples` | none | `8` | Minimum observations required before quality-based recommendation; it cannot exceed `window_size`. |
| `gateway.adaptive_routing.exploration_rate` | none | `0.0` | Deterministic bounded exploration probability from `0.0` through `1.0`. Hard affinity and quota exclusions still win. |
| `gateway.state.backend` | none | `file` | Gateway admin/usage state backend. Valid values: `file`, `sqlite`, `postgres`, `redis`. Governance artifact lifecycle is available only with `sqlite` or `postgres`; file/Redis requests receive the documented `501 governance_policy_operation_unsupported`. `postgres` stores admin-managed virtual keys, cumulative per-key/grouped request counts, token/cost reservations, usage counters, and billing ledger rows in a shared database. `redis` stores compatibility state and is not a durable production accounting backend. |
| `gateway.state.sqlite_path` | none | `gateway-state.sqlite` under the Prodex root when `backend=sqlite` | Optional non-empty SQLite database path for admin-managed virtual keys, usage counters, and schema migrations. Relative paths are resolved under the Prodex root and non-blank values are preserved exactly. |
| `gateway.state.postgres_url_env` | none | empty | Environment variable containing a non-empty, whitespace-free Postgres connection URL. Required when `backend="postgres"`. |
| `gateway.state.postgres_url_ref` | none | empty | Projected Postgres connection-URL reference. Use instead of `postgres_url_env`; required for the production Postgres backend. |
| `gateway.state.postgres_tls_mode` | none | `verify-full` in production; `disable` otherwise | PostgreSQL transport mode. `verify-full` forces TLS plus certificate-chain and hostname verification for pooled, blocking, and migration connections. `disable` is rejected when `secrets.production=true`. |
| `gateway.state.postgres_tls_ca_path` | none | native trust store only | Optional PEM CA bundle added to native roots when `postgres_tls_mode="verify-full"`. Relative paths resolve under the Prodex root. It is invalid with `disable`. |
| `gateway.state.redis_url_env` | none | empty | Environment variable containing a non-empty, whitespace-free Redis connection URL. Required when `backend="redis"`; optional Redis coordination source when `backend="postgres"`. |
| `gateway.state.redis_url_ref` | none | empty | Projected Redis connection-URL reference. Use instead of `redis_url_env` in production; with `backend="postgres"`, configures rebuildable coordination beside durable PostgreSQL state. |
| `gateway.admin_tokens` | env vars named by `token_env` | empty | Additional admin-plane bearer tokens. Each configured `token_env` name must be exact and whitespace-free and resolve to a non-empty, whitespace-free secret. They protect `/v1/prodex/gateway/*` only and do not authorize model traffic. |
| `gateway.admin_tokens[].name` | none | required per token | Exact non-empty admin-token identifier without whitespace. |
| `gateway.admin_tokens[].token_ref` | none | empty | Projected control-plane bearer-token reference. Exactly one of `token_ref` or development-only `token_env` is required. Resolved admin credential values must be distinct so two configured names cannot collapse into one effective principal. |
| `gateway.admin_tokens[].role` | none | `viewer` | Admin-plane role: `admin` can create/update/delete keys; `viewer` can read keys, usage, metrics, and OpenAPI only. |
| `gateway.admin_tokens[].allowed_key_prefixes` | none | empty | Optional virtual-key name prefixes this admin token can see and mutate. Empty means global access. |
| `gateway.admin_tokens[].tenant_id` | none | empty | Optional tenant boundary for this admin token. Tenant-scoped admins only see and mutate keys, SCIM users, usage, ledger rows, summaries, CSV exports, and metrics in that tenant. |
| `gateway.admin_tokens[].team_id` / `project_id` / `user_id` / `budget_id` | none | empty | Optional governance boundaries for this admin token. Scoped admins only see, create, mutate, and export virtual keys, usage, ledger rows, summaries, CSV exports, and metrics matching those dimensions. |
| `gateway.sso.proxy_token_env` | named env var | empty | Enable trusted reverse-proxy SSO for admin endpoints. The env-var name and resolved secret value must be exact and whitespace-free. The proxy must send this shared token in `gateway.sso.token_header`; Prodex then trusts the configured identity headers. |
| `gateway.sso.proxy_token_ref` | none | empty | Projected trusted-proxy token reference. Mutually exclusive with `proxy_token_env`. |
| `gateway.sso.token_header` | none | `x-prodex-sso-token` | Exact whitespace-free header carrying the trusted proxy shared token. |
| `gateway.sso.user_header` | none | `x-prodex-sso-user` | Exact whitespace-free header carrying the authenticated user name/email from the upstream SSO proxy. |
| `gateway.sso.role_header` | none | `x-prodex-sso-role` | Exact whitespace-free optional header carrying `admin` or `viewer`; missing/invalid values fall back to an active matching SCIM user's role, then `viewer`. |
| `gateway.sso.key_prefixes_header` | none | `x-prodex-sso-key-prefixes` | Exact whitespace-free optional comma/semicolon/newline-separated virtual-key prefixes visible to the SSO principal. Empty means global access. |
| `gateway.sso.tenant_header` | none | `x-prodex-sso-tenant` | Exact whitespace-free optional tenant id header from a trusted SSO proxy. Missing values fall back to an active matching SCIM user's tenant. SCIM users can also carry `team_id`, `project_id`, `user_id`, and `budget_id`; SSO/OIDC admin requests inherit those dimensions from the matching active SCIM user. |
| `gateway.sso.require_tenant` | none | `false` | Reject SSO/OIDC admin authentication when no tenant is supplied by the trusted header, OIDC claim, or active SCIM user. Enable for multi-tenant deployments. |
| `gateway.sso.oidc_issuer` | none | empty | Enable native OIDC/JWT admin auth for bearer tokens issued by this exact normalized HTTPS issuer. The bounded URL must include a permitted host and no userinfo, query, or fragment. Requires `oidc_audience`; Prodex discovers JWKS from this issuer when `oidc_jwks_url` is omitted. |
| `gateway.sso.oidc_audience` | none | empty | Exact whitespace-free required audience for OIDC/JWT admin bearer tokens. |
| `gateway.sso.oidc_jwks_url` | none | issuer discovery | Optional exact HTTPS JWKS URL used to verify OIDC/JWT admin bearer token signatures. It must use the issuer origin unless its full origin and effective port appear in `oidc_jwks_origin_allowlist`. |
| `gateway.sso.oidc_jwks_origin_allowlist` | none | empty | Up to 16 exact HTTPS origins permitted for cross-origin JWKS. Entries contain only scheme, normalized host, and optional explicit port; paths, userinfo, queries, fragments, and private/loopback/metadata IP literals are rejected. Redirects remain disabled. |
| `gateway.sso.oidc_user_claim` | none | `email` | Exact whitespace-free claim used as the admin principal name before SCIM lookup. Runtime falls back to `email`, `preferred_username`, then `sub` only when the configured claim is absent from the token. |
| `gateway.sso.oidc_role_claim` | none | `prodex_role` | Exact whitespace-free optional claim carrying `admin` or `viewer`; missing values fall back to an active matching SCIM user's role, then `viewer`, while malformed/unknown explicit values resolve to `viewer`. |
| `gateway.sso.oidc_tenant_claim` | none | `prodex_tenant` | Exact whitespace-free optional claim carrying the admin tenant id; missing values fall back to an active matching SCIM user's tenant. |
| `gateway.sso.oidc_key_prefixes_claim` | none | `prodex_key_prefixes` | Exact whitespace-free optional string or string-array claim carrying visible virtual-key prefixes; missing values fall back to SCIM user prefixes. |
| `gateway.sso.default_role` | none | `viewer` | Compatibility setting retained for existing policy files. Missing or invalid role claims resolve to `viewer`; configure an explicit SSO/OIDC or SCIM admin role instead. |
| `gateway.sso.remote_human` | none | `false` | Declare remote human administration. When enabled, the policy requires the control-plane OIDC scope and complete browser-edge settings. |
| `gateway.sso.required_scope` | none | `control_plane` for human OIDC | Exact credential scope for human OIDC. Values other than `control_plane` fail closed. |
| `gateway.sso.authentication_strength` | none | empty | Optional exact required OIDC `acr`: `mfa` or `phishing_resistant`. Verified values become trusted governance MFA/authentication-strength evidence. |
| `gateway.sso.reauthentication_max_age_seconds` | none | empty | Optional fresh-authentication window from 1 through 86400 seconds. Tokens must carry a valid `auth_time` within this window; browser login sends the matching OIDC `max_age`. Bank mode requires at most 900 seconds. |
| `gateway.sso.browser_flow` | none | `false` | Enable OIDC Authorization Code browser login at `/v1/prodex/gateway/auth/login`, callback, CSRF-protected POST-only logout, and signed POST-only back-channel logout routes. State/session records are bounded in-process for local mode and shared through coordination Redis in the accepted multi-replica topology. State and session cookies are Secure, HttpOnly, and SameSite; the session-bound CSRF cookie is Secure and `SameSite=Strict` but intentionally script-readable so the dashboard can echo it in `x-csrf-token`. Sessions created before CSRF binding must authenticate again. |
| `gateway.sso.pkce_method` | none | required with browser flow | Must be exact `S256`; weaker or missing PKCE fails closed. |
| `gateway.sso.oidc_authorization_url` / `oidc_token_url` | none | required with browser flow | Exact issuer-origin HTTPS endpoints. Redirects, userinfo, query/fragment policy violations, and unsafe origins are rejected. |
| `gateway.sso.oidc_client_id` | none | required with browser flow | Exact non-empty OIDC client identifier. |
| `gateway.sso.oidc_client_secret_ref` | none | empty | Optional projected confidential-client secret. The token exchange uses a bounded no-redirect/no-proxy transport and never places the secret in a URL or log. |
| `gateway.sso.oidc_redirect_uri` | none | required with browser flow | Exact HTTPS callback URI whose path is `/prodex/gateway/auth/callback` or `/v1/prodex/gateway/auth/callback`. |
| `gateway.workload_identity.enabled` | none | `false` | Enable service JWT verification before data-plane authorization. With `service_mode = "control-plane"`, this block is instead a transport-only native mTLS listener identity and does not enable workload JWT authentication. |
| `gateway.workload_identity.issuer` / `audience` | none | required for gateway service identity | Exact permitted HTTPS issuer and whitespace-free audience for data-plane workload tokens. These fields are forbidden in the control-plane transport-only form. |
| `gateway.workload_identity.jwks_url` | none | issuer discovery | Optional exact HTTPS JWKS endpoint; cross-origin keys require the explicit bounded `jwks_origin_allowlist`. Redirects remain disabled. |
| `gateway.workload_identity.subject_claim` / `tenant_claim` / `scope_claim` | none | `sub` / `prodex_tenant` / `scope` | Exact claims used to construct the service principal, tenant, and credential scope. |
| `gateway.workload_identity.required_scope` | none | `data_plane` for gateway | Exact role-scoped value: `data_plane` for the gateway service-identity form or `control_plane` for the dedicated transport-only form. Other combinations fail validation. |
| `gateway.workload_identity.mtls_required` | none | `false` | Require a verified client certificate. Data-plane workload authentication additionally binds the verified leaf to JWT `cnf.x5t#S256`; the control plane uses the certificate as its authenticated transport hop before admin bearer authorization. |
| `gateway.workload_identity.mtls_ca_ref` / `tls_identity_ref` | none | required when mTLS is enabled | Projected client trust bundle and combined server certificate/private-key PEM identity. The Rustls listener verifies the client chain and exposes only the SHA-256 peer-certificate fingerprint where workload JWT authentication is active. Bank gateway mode requires the JWT+mTLS form; bank control-plane mode requires the transport-only form. |
| `gateway.route_aliases` | none | empty | Declarative exact model aliases. Matching request `model` values are rewritten according to each alias `strategy`; alias names and model IDs must be non-empty and whitespace-free. |
| `gateway.route_aliases[].strategy` | none | `fallback` | Routing strategy for the alias: `fallback` rewrites to `combo:...`, `round-robin` selects one target by request id, `least-busy` selects the target with the fewest in-flight gateway requests, `first` always picks the first target. |
| `gateway.route_aliases[].model_metrics` | none | catalog defaults where known | Optional per-model routing hints for metric strategies: cost, latency, RPM limit, and TPM limit. Metric model IDs must exactly match one configured alias model. Policy values override the embedded provider/model catalog. |
| `gateway.request_constraints.enabled` | none | `false` | Enable catalog-backed endpoint, feature, context-window, output-limit, and known reasoning-reserve admission before gateway ranking. Disabled preserves legacy alias selection. |
| `gateway.request_constraints.unknown_context` | none | `allow` | Handling for an unknown context window: `allow`, `safe_window`, or `reject`. Unknown values stay explicit in the decision trace. |
| `gateway.request_constraints.safe_window_tokens` | none | `128000` | Positive admission boundary used only when `unknown_context="safe_window"`. |
| `gateway.request_constraints.oversized_output` | none | `passthrough` | Handling for an explicit output limit above a known model limit: `passthrough`, `reject`, or `clamp_with_notice`. Clamping is never silent. |
| `gateway.virtual_keys` | env vars named by `token_env` | empty | Static virtual gateway keys. Each key can enforce model allowlists, persisted request/spend budgets, RPM, and TPM, and can carry governance dimensions for admin and FinOps reporting. |
| `gateway.virtual_keys[].name` | none | required per key | Exact non-empty virtual-key identifier without whitespace. |
| `gateway.virtual_keys[].token_env` | named env var | required per key | Environment variable containing the bearer token for this virtual key. Missing, empty, or whitespace-bearing env vars are configuration errors. |
| `gateway.virtual_keys[].token_ref` | none | empty | Projected data-plane bearer-token reference. Exactly one of `token_ref` or development-only `token_env` is required. |
| `gateway.virtual_keys[].tenant_id` | none | empty | Optional tenant id assigned to this policy-backed key for tenant-scoped admin visibility. |
| `gateway.virtual_keys[].team_id` / `project_id` / `user_id` / `budget_id` | none | empty | Optional governance dimensions returned by the admin API and SDK for team, project, user, and budget attribution. When multiple virtual keys share a non-empty `budget_id`, `request_budget` and `budget_usd` also act as shared caps for that budget bucket. |
| `gateway.virtual_keys[].allowed_models` | none | empty | Optional model allowlist checked against the request `model` before route alias rewrite. |
| `gateway.virtual_keys[].budget_usd` | none | empty | Optional persisted spend cap for estimated request cost when catalog or policy cost is available. In enforcement modes, authoritative input and output prices are mandatory; requests without an explicit output limit reserve the selected model's full known token ceiling and unknown ceilings fail closed. |
| `gateway.virtual_keys[].request_budget` | none | empty | Optional persisted total request cap for the virtual key name. |
| `gateway.virtual_keys[].rpm_limit` / `gateway.virtual_keys[].tpm_limit` | none | empty | Optional per-minute request/token caps. Personal/observe modes retain the semantic estimator. Enforcement modes use the explicit output limit when present; otherwise they conservatively reserve the selected model's full known token ceiling and fail closed for unknown ceilings. |
| `gateway.observability.sinks` | none | `runtime-log` | Exact whitespace-free enabled gateway observability sinks. `runtime-log` is always enabled; `jsonl` and `http` are enabled automatically when their target fields are set. |
| `gateway.observability.call_id_header` | none | `x-prodex-call-id` | Response header containing a stable per-request UUIDv7 call id such as `prodex-018f2f9a-...`. |
| `gateway.observability.jsonl_path` | none | empty | Optional non-empty JSONL export path for structured `gateway_spend` events. Relative paths are resolved under the Prodex root and preserved exactly. |
| `gateway.observability.http_endpoint` | none | empty | Optional exact HTTP(S) JSON export endpoint with host and no userinfo for structured `gateway_spend` events. |
| `gateway.observability.http_schema` | none | `generic` | Exact HTTP export payload schema: `generic`, `otel`, `datadog`, or `langfuse`. Unsupported values fail closed. |
| `gateway.observability.http_bearer_token_env` | none | empty | Exact whitespace-free environment variable name containing a bearer token for `gateway.observability.http_endpoint`; configured refs must resolve to a non-empty, whitespace-free token. |
| `gateway.observability.http_bearer_token_ref` | none | empty | Projected telemetry-export bearer-token reference. Mutually exclusive with `http_bearer_token_env`. |
| `gateway.guardrails.blocked_keywords` | none | empty | Case-insensitive pre-call keyword blocks applied before upstream send; at most 128 entries and 4096 bytes per entry. |
| `gateway.guardrails.blocked_output_keywords` | none | empty | Case-insensitive output keyword blocks; at most 128 entries and 4096 bytes per entry. Buffered responses are replaced with `403 policy_violation`; streaming responses hold possible match prefixes, then terminate with an error when a keyword is observed. |
| `gateway.guardrails.allowed_models` | none | empty | Optional pre-call allowlist for request `model` values, checked before route alias rewrite. |
| `gateway.guardrails.presidio_redaction` | CLI `--presidio` / `--no-presidio` | `false` | Enable Presidio request-body redaction for gateway traffic. |
| `gateway.guardrails.prompt_injection_detection` | none | `false` | Enable built-in prompt-injection heuristic checks before upstream send. |
| `gateway.guardrails.pii_redaction` | none | `false` | Enable local best-effort request-body redaction for emails, secret-like bearer/API-key values, and long digit groups before upstream send. |
| `gateway.guardrails.webhook_url` | none | empty | Optional external guardrail HTTP endpoint. Prodex sends base64 request/response bodies and expects JSON such as `{"allow": false, "reason": "...", "message": "..."}` to block. |
| `gateway.guardrails.webhook_host_allowlist` | none | empty | Exact bounded DNS host allowlist for the guardrail endpoint. Required with HTTPS in `bank_enforce`; redirects are not followed. |
| `gateway.guardrails.webhook_phases` | none | both phases | External guardrail phases: `pre` for requests before upstream send, `post` for buffered responses before returning to caller. |
| `gateway.guardrails.webhook_bearer_token_env` | none | empty | Exact whitespace-free environment variable name containing a non-empty, whitespace-free bearer token for `gateway.guardrails.webhook_url`. |
| `gateway.guardrails.webhook_bearer_token_ref` | none | empty | Projected webhook bearer-token reference. Mutually exclusive with `webhook_bearer_token_env`. |
| `gateway.guardrails.webhook_fail_closed` | none | `false` | Block when the external guardrail endpoint fails, returns non-2xx, cannot be read, or returns invalid JSON/`allow` schema. Every endpoint failure emits a redacted `gateway_guardrail_webhook_failed` runtime-log marker; an explicit `allow=false` remains a separate policy denial. |

### Route decisions and request constraints

Fresh pre-commit selection emits one schema-versioned `route_decision` event for each decision. Its typed stages are ordered as affinity, model resolution, endpoint capability, request constraints, governance, authentication, quota, circuit/backoff, admission, ranking, and final selection when those stages apply. Schema v1 retains at most 11 stage summaries and 32 candidate records, caps safe identifiers at 96 bytes, and reports every omission or truncation. Candidate identities are trace-local opaque values; traces never contain request bodies, prompts, tool arguments, cookies, bearer values, credentials, tenant secrets, or filesystem paths. Request and configured call-ID correlation stays in log fields and is not added to metric labels.

When `[gateway.request_constraints] enabled = true`, Prodex resolves aliases to concrete upstream models, evaluates each concrete candidate against known endpoint/features, estimated input, output reservation, context window, and provider reasoning reservation, then applies governance and runtime ranking only to eligible candidates. Catalog values remain optional: `unknown_context` controls unknown windows, while unknown output limits are reported rather than guessed. `passthrough` preserves an oversized explicit output request, `reject` returns a pre-commit no-route result, and `clamp_with_notice` rewrites the limit once before the first upstream attempt and records both requested and applied values. The default disabled/passthrough policy does not reject malformed legacy limits or alter existing route selection.

Hard continuation ownership remains authoritative. `previous_response_id`, turn-state, and session-scoped unary ownership are validated only against their owner; constraint failure does not turn a continuation into a fresh request or select a larger alternate. Rotation and output adjustment occur only before commitment. After unary or streaming commitment, Prodex preserves the natural upstream/transport failure and never replays against another provider.

Responses WebSocket transport recovery keeps three clocks separate: upstream
progress/idle time, the original precommit request deadline, and downstream
transport liveness. A compiled Mojo wait plan schedules one-second Ping
control frames while waiting for upstream frames. These heartbeats do not
commit buffered response metadata, generate output, renew upstream progress,
extend the request deadline, reserve extra profile capacity, or change quota
or affinity. Realtime duplex traffic keeps its existing lifecycle.

Before response commitment, connect/send/read/close failures become typed
attempt outcomes for the outer affinity-aware recovery owner, rather than
closing the native client's socket in the transport layer. A turn-state-bound
request with complete reconstructable history and a recoverable Ready
alternative may clear the failed transport binding and retry that full request
on the alternative. This uses the same compiled full-history safety proof as
quota recovery. Delta-only input, a previous-response dependency, and strict
compact-followup ownership cannot cross profiles through this path. A bound
previous response instead uses the existing native full-context retry signal
when eligible. After output commitment, transport failure remains terminal:
no profile rotation, duplicated output, or invented response completion.

Codex 0.170 can switch an oversized Responses request to HTTP when it receives
WebSocket close code `1009` before any upstream text frame. Prodex preserves that
signal without retrying another WebSocket or marking the profile as unhealthy.
It also checks the final serialized upstream request against the optional
`x-codex-websocket-max-message-bytes` handshake limit before sending it. A request
that exceeds the limit receives the same early close signal, including during
prewarming. Missing or invalid limits leave the existing transport behavior in
place. A size close after an upstream text frame follows the ordinary recovery
and commitment rules. Native Codex owns the HTTP fallback; the normal HTTP path
retains configured proxy routing and continuation ownership.

Authenticated `admin` and read-only `viewer` principals can `POST /v1/prodex/gateway/routes/explain` or use **Route Workbench** in `/v1/prodex/gateway/admin`. The bounded JSON response uses the same pure planner as live routing and includes alias resolution, requirements, candidate decisions, adjustments, warnings, and trace truncation. The optional global current-load snapshot is available only to unscoped principals; the dashboard uses the side-effect-free catalog-only view. Explain authenticates and authorizes through the normal admin control-plane boundary and writes only redacted audit metadata. It does not call upstreams, refresh credentials, reserve billing/quota, increment request/model/inflight counters, mutate affinity/round-robin/circuit/prompt-cache state, or persist runtime state. Submitted request JSON is neither logged nor stored by the dashboard. Historical trace storage is not provided; explain results are on-demand and non-durable.

For production multi-replica accounting, set `gateway.state.backend =
"postgres"`, configure `gateway.state.redis_url_ref`, run PostgreSQL migration
v2, set `PRODEX_REQUIRE_MULTI_REPLICA_ACCOUNTING_CHECKS=true`, and set
`PRODEX_GATEWAY_REPLICA_COUNT` to at least `2`. This topology uses PostgreSQL for
atomic cumulative request/token/cost admission and Redis for distributed
RPM/TPM. Production policy defaults PostgreSQL to `verify-full`; set a custom
CA path when the database certificate is issued by a private trust root.

Admin-managed virtual keys and SCIM users default to file state under the Prodex root as `gateway-virtual-keys.json`; request/spend usage defaults to `gateway-virtual-key-usage.json`, and response-reconciled billing ledger records default to `gateway-billing-ledger.jsonl`. Set `[gateway.state] backend = "sqlite"` to store admin-managed keys, SCIM users, usage counters, billing ledger records, and schema migrations in one SQLite database, `backend = "postgres"` with `postgres_url_env` to store the same admin/usage/ledger/SCIM state in a shared Postgres database, or `backend = "redis"` with `redis_url_env` to store gateway state in Redis. New SCIM users receive typed UUIDv7 `PrincipalId` resource IDs, and missing create-time `user_id` defaults to that generated resource ID when no admin user scope supplies one. Stored virtual-key token hashes/names/governance/model scopes and SCIM authentication fields must pass exact validation, file key-store scope fields must be strings when present, active SCIM loads omit malformed persisted authorization rows, file/SQL/Redis key-store budget/rate-limit/timestamp fields and Redis usage hash counters must be exact unsigned integers when present, file key-store `disabled` fields must be JSON booleans when present, SQLite/Redis key-store boolean fields must be exact `0` or `1`, and SQL/Redis key-store JSON array fields must contain non-empty whitespace-free string entries; malformed present fields fail the load instead of silently becoming absent, false, zero, renamed, rescaled, or empty unrestricted policy. The configured gateway admin token from `--auth-token` or `PRODEX_GATEWAY_TOKEN` has admin role and can `GET`/`POST` `/v1/prodex/gateway/keys`, `GET`/`PATCH`/`DELETE` `/v1/prodex/gateway/keys/{name}`, `GET`/`POST` `/v1/prodex/gateway/scim/v2/Users`, `GET`/`PATCH`/`PUT`/`DELETE` `/v1/prodex/gateway/scim/v2/Users/{id}`, read `/v1/prodex/gateway/usage`, read `/v1/prodex/gateway/ledger`, read aggregated billing totals from `/v1/prodex/gateway/ledger/summary`, export billing CSV from `/v1/prodex/gateway/ledger.csv` and `/v1/prodex/gateway/ledger/summary.csv`, scrape Prometheus text metrics from `/v1/prodex/gateway/metrics`, inspect provider adapter contracts through `/v1/prodex/gateway/providers`, inspect active observability and guardrail configuration through `/v1/prodex/gateway/observability` and `/v1/prodex/gateway/guardrails`, fetch `/v1/prodex/gateway/openapi.json`, and use the built-in gateway admin dashboard at `/v1/prodex/gateway/admin`. Prometheus virtual-key metrics are aggregate counters and gauges for the caller's authorized view; they do not expose virtual-key hashes, names, or tenant, team, project, user, or budget identifiers as labels. The same endpoint exports closed-label authentication, authorization, tenant-isolation, policy-lifecycle, and runtime secret-provider counters. Additional `[[gateway.admin_tokens]]` entries can be `admin` or read-only `viewer`, and can set `allowed_key_prefixes`, `tenant_id`, `team_id`, `project_id`, `user_id`, and/or `budget_id` to restrict key list/read/mutation, SCIM user management, usage, ledger, summary, CSV, and metrics visibility. `[gateway.sso]` can trust an authenticated reverse proxy by requiring a shared proxy token header and mapping user, role, tenant, and key-prefix headers to the same admin RBAC model. It can also verify native OIDC/JWT bearer tokens against a configured issuer and audience, using either a configured JWKS URL or the issuer discovery document; role, tenant, key-prefix, and governance dimensions can come from an active matching SCIM user when token/header values are absent. An inactive matching SCIM user is rejected. Virtual-key bearer tokens cannot use these admin endpoints. `POST /keys` returns a generated bearer token once when `token` is omitted, while persisted state stores only its hash. Keys configured by `policy.toml` stay source `policy` and are read-only through the admin API. Admin-managed key create, update, rotate, delete, and SCIM user mutations are recorded as `gateway_admin` events in `prodex audit` without storing bearer token material. Gateway observability emits `gateway_spend` with `phase=request` after upstream response headers and `phase=response` after buffered response completion or streaming EOF/drop. Provider catalog edits should pass `node scripts/catalog/provider-catalog-check.mjs`; runtime catalog numeric overrides such as `model_context_window` and `model_auto_compact_token_limit` must be exact positive integers greater than one.

For the single-node file backend, `gateway-billing-ledger.jsonl` and its
migration baseline together form the accounting source. Usage is rebuilt from
the baseline and idempotent call entries during startup and before applying
a batch. Each changed file is replaced atomically; startup rebuilding recovers
a crash between ledger and usage-snapshot replacement. Any malformed non-empty
ledger line fails closed instead of being silently omitted. When the ledger,
usage snapshot, and baseline are all absent, startup treats that as canonical
zero state and does not materialize them. A ledger path that is a directory or
symlink fails startup without being followed or creating the snapshot or
baseline. New entries preserve `reserved_tokens`; older entries that
lack it remain compatible by using `input_tokens` during rebuild. The
`gateway-virtual-key-usage.ledger-baseline.json` migration baseline preserves
pre-existing counters and binds them to the ordered identities of the migrated
ledger prefix. A shorter, changed, or reordered prefix fails closed, even when
the restored ledger has the same number of entries. Include the baseline with
file-backend backups. The Redis compatibility backend applies the ledger
identity gate, usage increments, and ledger insertion in one Lua operation, so
retry and concurrency cannot count one request twice. Legacy list-form ledgers
are migrated on first access into ordered indexed entries, with a hard limit of
100,000 records. Stop legacy Redis-backed gateway writers before upgrading. If
the legacy usage blob changes during migration, Prodex fails closed and
preserves it for operator recovery. After this failure, never delete only the
`<usage-key>:legacy_usage_migration_v1` key: restore a coherent pre-migration
snapshot, or atomically reconcile the blob, usage index/hashes, migrated-key
set, in-progress key, and completion marker. Redis remains rebuildable
compatibility state, not the durable production accounting authority.

Governance policy conditions can select `group_id` and `department_id`.
Data-plane virtual keys receive those attributes from the Prodex SCIM extension
`urn:prodex:params:scim:schemas:gateway:2.0:User` only when one active SCIM row
matches the key's exact `tenant_id` and `user_id`. Missing, malformed,
cross-tenant, or ambiguous linkage fails closed to empty organization
attributes; the request path uses the preloaded credential cache and performs
no identity-store I/O.

Gateway OIDC discovery/JWKS startup prefetch is bounded by
`PRODEX_GATEWAY_OIDC_PREFETCH_TIMEOUT_MS`, defaulting to 2000 ms. Request-path
OIDC authentication reads only the startup cache and fails closed when the cache
is unavailable. OIDC timing overrides retain their legacy compatibility rule:
valid unsigned values are bounded, HTTP cache TTL and last-known-good may be zero
for diagnostics, and malformed values use the default while logging only the
affected key name. Values are snapshotted before the listener is bound and do
not change until restart.

Dedicated `prodex-gateway serve` and `prodex-control-plane serve` processes can
consume configuration publication continuously from either a replicated file
transport with `--config-publication-transport <PATH>` or the configured
PostgreSQL authority with `--config-publication-postgres`. Supply the consumer
identity with `--config-publication-replica <ID>` or
`PRODEX_CONFIG_PUBLICATION_REPLICA_ID`; every concurrently running process must
have a unique stable ID. Each replica polls once per second, validates and
loads the policy already deployed at its runtime root, constructs a replacement
application, reloads edge/TLS configuration, swaps the live application
atomically, and drains the previous instance. An acknowledgement is persisted
only after all activation steps succeed; failures preserve the active
application and remain eligible for retry. Publication records intentionally
contain revision IDs and targets rather than policy content or credentials, so
deploy the candidate `policy.toml` to every runtime root before publishing its
notification.

Kubernetes consumers must expose `policy.toml` through an updateable directory
projection rather than a ConfigMap `subPath` mount. The tracked manifest mounts
the ConfigMap at `/var/lib/prodex/policy-source` and links the projected file into
the writable Prodex root before startup, so later atomic ConfigMap updates remain
visible when a PostgreSQL publication notification triggers reload.

Example:

```toml
[gateway]
listen_addr = "127.0.0.1:4000"
expected_host = "127.0.0.1:4000"
provider = "gemini"
harness = "minimal"
require_auth = true

[gateway.state]
backend = "sqlite"
sqlite_path = "gateway-state.sqlite"

[[gateway.admin_tokens]]
name = "ops"
token_env = "PRODEX_GATEWAY_OPS_TOKEN"
role = "admin"

[[gateway.admin_tokens]]
name = "auditor"
token_env = "PRODEX_GATEWAY_AUDITOR_TOKEN"
role = "viewer"
allowed_key_prefixes = ["team-a-"]
tenant_id = "tenant-a"
team_id = "platform"
project_id = "codex-gateway"
user_id = "alice@example.com"
budget_id = "budget-platform"

[gateway.sso]
proxy_token_env = "PRODEX_GATEWAY_SSO_PROXY_TOKEN"
user_header = "x-auth-request-email"
role_header = "x-prodex-role"
key_prefixes_header = "x-prodex-key-prefixes"
tenant_header = "x-prodex-tenant"
require_tenant = true
default_role = "viewer"

# Or verify native OIDC/JWT admin bearer tokens directly.
# oidc_issuer = "https://idp.example"
# oidc_audience = "prodex-gateway"
# oidc_jwks_url = "https://idp.example/.well-known/jwks.json" # optional
# oidc_jwks_origin_allowlist = ["https://keys.idp.example:8443"] # only for cross-origin JWKS
# oidc_user_claim = "email"
# oidc_role_claim = "prodex_role"
# oidc_tenant_claim = "prodex_tenant"
# oidc_key_prefixes_claim = "prodex_key_prefixes"

[[gateway.route_aliases]]
alias = "prodex-fast"
models = ["gemini-3-flash", "gemini-2.5-flash"]
strategy = "fallback"

[[gateway.route_aliases.model_metrics]]
model = "gemini-3-flash"
input_cost_per_million_microusd = 100
output_cost_per_million_microusd = 200
latency_ms = 300
rpm_limit = 60
tpm_limit = 100000

[[gateway.virtual_keys]]
name = "team-a"
token_env = "PRODEX_GATEWAY_TEAM_A_TOKEN"
tenant_id = "tenant-a"
team_id = "platform"
project_id = "codex-gateway"
user_id = "alice@example.com"
budget_id = "budget-platform"
allowed_models = ["prodex-fast"]
budget_usd = 10.0
request_budget = 1000
rpm_limit = 60
tpm_limit = 100000

[gateway.observability]
sinks = ["runtime-log", "jsonl", "http"]
call_id_header = "x-prodex-call-id"
jsonl_path = "gateway-spend.jsonl"
http_endpoint = "https://otel-collector.example/v1/events"
http_schema = "otel"
http_bearer_token_env = "PRODEX_GATEWAY_OBSERVABILITY_TOKEN"

[gateway.guardrails]
blocked_keywords = ["secret project"]
blocked_output_keywords = ["do not reveal"]
allowed_models = ["prodex-fast"]
presidio_redaction = true
prompt_injection_detection = true
pii_redaction = true
webhook_url = "https://guardrails.example/check"
webhook_host_allowlist = ["guardrails.example"]
webhook_phases = ["pre", "post"]
webhook_bearer_token_env = "PRODEX_GATEWAY_GUARDRAIL_TOKEN"
webhook_fail_closed = true
```

## Retained enterprise governance authority schemas (not active runtime policy)

The governance policy and storage material in this section is retained as
enterprise design/security evidence. The current runtime policy parser and
workspace do not implement these authority schemas or their database adapters.

`governance.authority_tenants` is the bounded, typed tenant discovery source for
SQLite/PostgreSQL governance refresh. It is merged with tenant IDs on static admin
tokens, is limited to 64 unique UUIDs, and supports OIDC/SCIM deployments that have
no static tenant-bound admin token. `enterprise_enforce` and `bank_enforce` require
an authoritative SQLite or PostgreSQL store and at least one configured authority
tenant.

Enforcing modes also require at least one trusted Ed25519 artifact verifier. Public
keys are raw 32-byte Ed25519 keys encoded with standard or URL-safe base64. Multiple
entries provide a rotation overlap; remove an old key only after every active and
last-known-good artifact has been re-signed with a retained key.

```toml
[[governance.artifact_verifiers]]
key_id = "release-2026-01"
ed25519_public_key_base64 = "AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA="
```

The private signing key remains outside Prodex. The
`POST /v1/prodex/gateway/{resource}/validate` endpoint accepts an optional `revision_id`; when it
is present, the response includes the exact base64 payload that the publisher must
sign. Revision creation then supplies the detached signature:

```json
{
  "revision_id": "00000000-0000-7000-8000-000000000001",
  "artifact": {},
  "authenticity": {
    "key_id": "release-2026-01",
    "signature": "BASE64_ED25519_SIGNATURE"
  }
}
```

The versioned signing payload is domain-separated and length-prefixes the tenant
ID, artifact kind, revision ID, and SHA-256 artifact checksum. This prevents a
valid signature from being replayed across tenants, artifact kinds, revisions, or
payloads. SQLite and PostgreSQL persist the key ID and signature with the immutable
revision and verify them again during activation, startup hydration, refresh, and
last-known-good fallback. Unsigned legacy revisions remain compatible only in
personal and observe modes; enforcing modes reject them before activation or load.

The stored `Policy` artifact is strict JSON using the same schema as
`RuntimePolicyGovernanceSettings`. Local `policy.toml` can configure the equivalent
fields directly. An empty `policy_rules` list keeps the mode baseline. Non-empty
custom rules are added to that baseline; they never replace it. IDs beginning with
`builtin.` are reserved. In particular, the immutable `bank_enforce` baseline keeps
its provider-trust, retention, training, response-inspection, audit, and fallback
obligations even when custom allow rules are present. Custom deny rules can tighten
the result.

```toml
[governance]
mode = "enterprise_observe"
authority_tenants = ["00000000-0000-7000-8000-000000000001"]

[[governance.policy_rules]]
id = "deny-revoked-tool-session"
effect = "deny"
obligations = []
reason_code = "policy.session_revoked"

[governance.policy_rules.condition]
channel = "api"
team_id = "platform"
credential_scope = "data_plane"
session_revoked = true
requested_capability = "tools"
requested_model = "model-a"
requested_tool = "shell"
requested_modality = "audio"
```

Each rule requires `id`, `condition`, `effect`, `obligations`, and `reason_code`.
The strict condition schema supports API channel, principal kind, bounded exact
team/project/user selectors, minimum role, credential scope, action, canonical
route, minimum data classification, inspection coverage, minimum request risk,
network zone, maximum session age/idle time, session revoked/MFA state, minimum
retained classification, minimum authentication strength, environment MFA state,
one requested capability, bounded requested model/tool selectors, route-derived
text/image/audio/file modalities, optional bounded break-glass scope/expiry
context, and quota headroom/reservation flags. Tenant is implicit in the
tenant-bound snapshot. Missing attributes required by any configured selector
fail closed. Virtual-key scope supplies trusted team/project/user values; caller
headers cannot override them. Non-API channel selectors are rejected during file
validation and stored-artifact compilation. Break-glass attributes require a
valid server-supplied unexpired context; the gateway does not trust caller headers
for them. Exhaustive route mapping prevents future file/video routes from silently
defaulting to text. Provider eligibility is expressed through typed obligations
and the separately activated provider registry/routing artifacts, not free-form
policy attributes.

Gateway publication accepts authentication strength from verified OIDC `acr` or
workload identity, MFA from verified human OIDC, and reauthentication only from
a bounded OIDC `auth_time` window. Missing evidence fails the matching selector
or obligation closed. Strength values outside 1 through 3 are rejected. The
public policy schema exposes only action and network-zone selectors backed by
current trustworthy data-plane evidence.

Effects are `allow`, `require_approval`, and `deny`. A deny rule cannot carry
obligations. Typed obligation kinds are `mask_finding`,
`minimum_provider_trust`, `allow_provider`, `deny_provider`,
`require_local_execution`, `prohibit_retention`, `prohibit_training_use`,
`require_region`, `disable_tools`, `allow_tool`, `allow_model`, `allow_modality`,
`max_input_tokens`, `max_output_tokens`, `max_context_tokens`,
`require_response_inspection`, `session_idle_timeout_seconds`,
`session_absolute_timeout_seconds`, `audit_detail`, `require_human_approval`,
`minimum_authentication_strength`, `require_reauthentication`, `require_mfa`,
`retention_seconds`, and `deny_fallback_outside_eligibility`. Rules are limited
to 256 and obligations to 64 per rule. Unknown fields, missing required rule
fields, invalid tokens/selectors, zero positive bounds, and over-limit artifacts
are rejected before activation.

`ClassificationRules` is a separate strict artifact activated through the
`/v1/prodex/gateway/classification-rules` lifecycle. It owns both tenant detector
patterns/revision and the classification rule set used by the PDP; the `Policy`
artifact does not override its classification decision. Example:

```json
{
  "schema_version": 1,
  "detector_revision": "detectors-v1",
  "patterns": [
    {"id": "customer-secret", "pattern": "customer-*secret"}
  ],
  "classification_revision": "classification-v1",
  "classification_checksum": "867cd7a4ceb2c1f0beb5f0662d71c059ce65ff0e2056be7aa7d650e5772cf3d7",
  "unsupported_coverage_floor": "restricted",
  "classification_rules": [
    {"finding_kind": "tenant_sensitive", "classification": "confidential"}
  ]
}
```

The checksum is lowercase SHA-256 over canonical JSON containing
`unsupported_coverage_floor` and the classification rules sorted by finding kind
and classification. A mismatch is rejected. Detector patterns are limited to 16
per tenant, use bounded interior `*` globs, and retain Unicode-safe byte offsets.

The data plane reads immutable per-tenant snapshots only. SQLite/PostgreSQL reads
run at startup and in the bounded background refresher; invalid refreshes retain
the last-known-good snapshot. Enforcing modes have no cross-tenant/default fallback.
Artifact validation, activation, startup load, refresh, and committed swap also
enforce the process deployment-mode floor: `bank_enforce` accepts only bank policy
artifacts, and `enterprise_enforce` cannot be downgraded to observe or personal.

## Runtime Proxy Keys

`runtime_proxy.preset` selects a conservative preset before individual `runtime_proxy` keys are applied.
Valid values are `low`, `default`, `many-terminals`, and `aggressive`; `PRODEX_RUNTIME_PROXY_PRESET` selects the preset from the environment.
Mojo resolves the environment preset over the policy preset, preset defaults, and explicit `runtime_proxy` policy fields as one typed plan. Rust loads configuration and environment, then maps the plan into runtime settings.
Specific environment overrides for individual keys still have highest priority.
Unknown policy preset values are rejected when `policy.toml` is parsed. Unknown environment preset values are ignored so the configured policy or built-in defaults still apply.
The preset changes only local concurrency and admission tuning; transport timeouts remain on their normal defaults unless configured directly.
Runtime proxy numeric environment overrides are exact values: unset means use policy/default tuning, while empty, whitespace-bearing, malformed, or non-positive values for positive-only settings fail closed. Overflow-capacity overrides that explicitly allow zero keep zero as the documented escape hatch.
`PRODEX_RUNTIME_PROXY_MAX_REQUEST_BODY_BYTES` sets an explicit positive-integer HTTP request capture limit; requests above it receive `413`. By default there is no fixed body-size rejection. Captured bodies reserve a process-wide share of available memory, including headroom for inspection, rewriting and retries. A bounded runtime worker refreshes the available-memory estimate; Linux also considers cgroup limits and Windows considers the current job's limits. If memory cannot be reserved, the proxy returns `503 service_unavailable` before contacting upstream. If memory capacity cannot be measured, a conservative 512 MiB memory budget is used. The estimate is not a cross-process reservation: competing processes and operating-system memory pressure can change capacity between samples.

## Interactive session state

Prodex keeps Codex authentication homes isolated while sharing only the
non-secret fresh-session model preference needed across managed account
profiles. The preference file is `model-preferences.json` under the Prodex
root. It is versioned, lock-protected, atomically replaced with a last-good
backup, and stores only digested provider/catalog scopes, model, reasoning
effort, selection revision, and source metadata. It never stores `auth.json`,
tokens, account identifiers, or the managed profile configuration.

An accepted interactive `/model` change is observed from Codex's atomic
configuration write before launch cleanup. An absent effort remains distinct
from the explicit string `none`; unsupported model/effort pairs are ignored
for the next fresh launch and resolved by the active catalog. Fresh launches
resolve one immutable logical provider/catalog scope before runtime transport
arguments are added. The reserved `prodex-openai-governed-http` transport
alias uses the compatible logical `openai` bucket; unrelated providers and
catalogs remain isolated. Existing governed-scope records are copied to the
logical bucket on first valid read without deleting the legacy record.

Remembered model and effort fields are merged independently with explicit
launch fields. Resume launches retain Codex's persisted thread settings and do
not consume or overwrite the fresh-session preference. `max` is durable when
Codex writes it through normal model selection; `ultra` remains an advanced
conversation setting, and `plan_mode_reasoning_effort` is stored separately.
Reading a preference does not advance its revision.

OpenAI runtime launches keep Codex's built-in `openai` provider identity and
route inference through `openai_base_url` at the local proxy. Codex's
`chatgpt_base_url` controls account discovery through the configured upstream
proxy. Responses launches that require HTTP use a transport-local mount whose
WebSocket upgrade receives HTTP 426, allowing native Codex to select HTTP.

Before a local launch, Prodex upgrades the reserved historical
`prodex-openai-governed-http` session identity to `openai`. The transaction
changes the rollout's `session_meta.payload.model_provider` value and the
matching SQLite index identity. It uses shared session maintenance and native
publication locks, a private `.prodex-provider-identity-bak` snapshot, atomic
rollout replacement, and compare-and-swap index updates.

An explicit resume UUID is prioritized, and all eligible indexed legacy identities
are prepared before the native picker opens; an arbitrary first batch must not
leave selectable chats with an unavailable provider. Unindexed discovery still
examines at most 512 active directory entries within a bounded discovery budget.
Provider repair streams plain or compressed history through a private snapshot
and atomic replacement, without a whole-rollout memory/size limit. The metadata
header retains its 1 MiB validation limit. JSON whitespace preserves header
width and native pagination byte offsets. Backups are published atomically
only after a complete durable copy. Existing transcript bytes (decoded
bytes for compressed rollouts), UUIDs, and modification time are preserved.
Busy sessions and conflicting backups are deferred without changing history;
active writer/publication locks are never bypassed. A large unindexed home can
need native backfill to complete before every old chat is discovered.

Resume startup reads the metadata header and at most an 8 MiB complete-record
tail of a plain rollout, rather than repeatedly parsing tool output and images.
An incomplete trailing record is ignored. Compressed launch metadata uses its
header, leaving persisted turn settings to native Codex. Settings absent from a
bounded read are not invented or recovered by an unbounded history scan. The
ordinary session-report API keeps its full-history semantics. Initial workspace
trust and recovery cursors likewise avoid a full transcript replay.

Normal interactive launch and shutdown do not start an auxiliary `app-server`
and do not paginate historical threads. Prodex keeps the normal path bounded to
the exact resumed rollout, or the newest active rollout in the current/recent
date buckets, and uses a fingerprint cache to skip unchanged JSONL reads. The
normal path never scans `archived_sessions`; the cache also retains the thread
identifier needed to repair goal attachment paths without reopening an
unchanged rollout.

When the read-only state/index check finds a missing, stale, or persisted dirty
latest row, Prodex may make one bounded active-only `thread/list` request with
`useStateDbOnly=false` through the same Codex binary. It verifies the target
rollout afterward and retains a small dirty marker when repair is incomplete.
The full active-plus-archived paginated repair remains explicit in
`prodex doctor --repair-session-index`. All repair protocol traffic stays on
private pipes and never reaches interactive or server-mode stdout; a failed
repair does not change the child exit status.

Normal startup is O(1) metadata plus any persisted dirty target; normal
shutdown is O(entries in the two current/recent date buckets) plus the exact or
newest changed rollout. It never scales with older active or archived history;
full repair is O(all active and archived sessions) and is not part of every
invocation.

Codex continuation handling is deliberately owner-bound. A
previous_response_id and its x-codex-turn-state stay on the profile and
transport context that produced them; a committed stream is never rotated to
another profile. For the exact `invalid_request_error` with message
“Invalid `previous_response_id`.”, Prodex invalidates only that stale binding.
On WebSocket, it adds the upstream retryable
`previous_response_not_found` code so Codex reconstructs and sends its own
complete prompt exactly once.

The same Codex-owned replay is used when an owner-bound WebSocket continuation
hits a pre-commit usage limit and another eligible profile exists. Prodex
quarantines the exhausted owner, releases only that continuation's bindings,
and returns `previous_response_not_found`; Codex then reconnects and resends the
full request for normal ready-profile selection. Prodex never forwards the
delta-only continuation to a different account. If no eligible profile remains,
the original usage-limit response is preserved.

If Codex has already exhausted its bounded request retries and records a
terminal structured usage-limit, rate-limit, overload, authentication, or
transient transport error, the launch supervisor continues at the session
boundary. It selects the next model-compatible ready profile through the same
quota policy, releases the old affinity, and resumes the exact persisted thread
with its full history. The original command-line prompt is removed before the
resume, so the recovery layer neither inserts a second copy of accepted input
nor executes tools itself; persisted completed effects remain authoritative.
Failed and replacement profiles are recorded for the recovery round so an unusable
profile is not selected again before the remaining pool is checked. A transient
round with no untried candidate waits five seconds, remains cancellable, and may
retry the failed profile only when the model-aware quota check still reports it
ready; a definitively incompatible or exhausted pool does not wait forever. The
effective model comes from the exact rollout turn context and any official
model-reroute event, with launch configuration as the pre-turn fallback.

The supervisor classifies persisted user input, committed assistant output, and
observed tool results before relaunch. It never re-injects the original prompt
when acceptance is ambiguous or output/effects are committed. A non-goal session
gets a normal continuation prompt; `/goal resume` is reserved for a session with
an actual goal store. Cancellation, policy/request errors, intermediate
stream-retry events, incomplete rollout records, and errors for another session
do not trigger recovery. A control-plane write that is proven rejected before
acceptance is handled separately by the Expose bridge's one bounded retry.

On HTTP, at most one same-profile retry removes the stale id only when the
session metadata, an owner-bound response id, and a reconstructable multi-item
full-history input are all present. The original input, tool results, turn
metadata, and headers remain intact; otherwise the original 400 is forwarded
once. Recovery is independent of the Codex version because it is gated by the
exact error shape and same-profile session ownership. Set
`PRODEX_RUNTIME_RESPONSE_CHAIN_TRACE=true` to record successful continuation
lifecycle events. Raw identifiers are never written to that opt-in trace;
diagnostics use stable redacted hashes plus WebSocket transport and compaction
generations.

The 0.148 x-codex-routing-hint request header is preserved. Codex-owned resume,
fork, archive, restore, compaction, and model/effort semantics remain
upstream-owned; Prodex only supplies profile affinity, provider routing, and
shared-state integration around those operations.

For Guardian reviewer requests with a known parent response and no stronger
continuation binding, Prodex selects the parent's profile for HTTP and
WebSocket. A successful secure ChatGPT WebSocket handshake can also supply a
private routing-cookie snapshot for that response. Reviewer handshakes use the
snapshot only for the same profile, secure origin, and endpoint path. Snapshots
are held in memory, expire with their cookies, and are bounded to 256 recent
responses per process; after eviction or restart, normal cookie relay applies.

## Runtime Proxy Contract

`runtime_proxy` tuning must preserve these invariants:

- Prodex stays a scoped Codex gateway, not a general-purpose LLM SDK.
- Profile selection must be visible through policy, `prodex info`, `prodex doctor`, and runtime logs.
- Pre-commit retry and fallback paths must stay bounded per request.
- The Anthropic, Copilot, DeepSeek, and Gemini HTTP bridges disable automatic upstream redirects.
- Responses `keepalive` events are liveness metadata, not generated output. Both HTTP SSE
  and WebSocket hold these events before commitment, so a later capacity failure can still
  use the existing bounded retry/rotation policy. A heartbeat never resets the request
  deadline, relaxes hard continuation ownership, or makes already-committed output replayable.
- Ingress never waits for worker queue space or upstream I/O. Bounded route queues
  isolate cached WebSocket connections, HTTP responses, unary compaction and metadata.
  Authenticated local control remains reachable under upstream worker saturation.
  A full route queue returns 503 with `Retry-After`; it does not mark other lanes
  overloaded, exhaust an account's quota, or rotate an already-committed response.
  Queue latency metrics measure enqueue-to-dequeue residence, not acceptor blocking.
- Healthy admitted capacity contention waits for a permit instead of consuming an upstream retry.
  The retry clock starts with the first upstream dispatch and pauses during capacity waits;
  waiting never clears failed-profile exclusions or replenishes the actual attempt limit.
  A separate request-local wall-clock watchdog includes ingress queueing, admission,
  standard HTTP and pre-commit recovery. It is carried with queued work and never
  replenished on dequeue or retry. Expired work releases its local capacity without
  marking an account's quota exhausted. The watchdog is detached after WebSocket
  upgrade; each subsequent model message owns a new request-local deadline.
  Exhaustion policy is canonical in Mojo. Selection carries the observed release revision
  into its waiter, and readiness is rechecked even after a missed notification, so a newly
  available profile cannot be mistaken for an exhausted pool.
- An explicit `rate_limit_exceeded` response uses its bounded `Retry-After` signal and remains
  distinct from provider overload. Generic 429 responses pass through unless their structured
  payload proves a retry or quota class; 503 remains overload/service availability, never proof
  that an account bucket is empty. A 503 with the top-level error code
  `policy_capacity_unavailable` passes through for Codex to handle. Hard-affinity and
  post-commit responses are not replayed.
- Fresh requests that exhaust a sweep on retryable upstream overload wait for endpoint
  backoff or an observed profile-readiness/inflight-release notification, then recheck
  eligibility under the bounded recovery budget. A projected cooldown is not an
  unconditional sleep: a newly ready profile must wake recovery before the deadline. Pre-commit transport failures still rotate through the ready pool without
  being converted into quota exhaustion; an exhausted transport pool keeps its bounded local
  failure behavior. A terminal Codex retry-exhaustion event can then hand off to the exact-session
  supervisor described above; the per-request proxy budget is not treated as profile-pool
  exhaustion.
- Runtime hot paths must avoid broad disk reads, quota probes, or blocking state saves.
- Quota, budget, transport, and local pressure signals must stay classified separately.
- An available weekly quota window remains eligible when the 5-hour window is absent or unknown; explicit exhaustion still blocks selection.
- OpenAI `additional_rate_limits` are preserved as independent backend buckets, including their
  explicit `allowed`, `limit_reached`, `ordinaryUsageAllowed`, `normalModelSlug`, and unknown
  future fields. The release-qualified Codex reference currently uses `rust-v0.165.0`; runtime compatibility is capability-based and accepts Codex 0.153.2 or newer when required app-server surfaces are present. That reference exposes backend admission and model
  mapping metadata. Reserve-aware usage reads advertise
  `x-openai-codex-luna-reserve: 1`. Prodex requires `ordinaryUsageAllowed=false`,
  `normalModelSlug=gpt-5.6-luna`, and a usable explicitly mapped `gpt-reserve` bucket before
  routing on that bucket. `rateLimitUpsell.banner_type=luna_reserve` is accepted as a compatibility
  signal when present, but the backend may omit that presentation hint. Account identity must match when the usage
  response supplies it; otherwise the authenticated profile-scoped usage fetch is the authority.
  Sol and Terra never use Reserve. Prodex accepts only `gpt-5.6-luna` from the client and changes
  the final upstream model to hidden `gpt-reserve` after profile selection. The original requested
  model remains unchanged for selection, affinity, and public metadata. WebSocket rewriting is
  limited to fresh pre-commit sends; reused sessions and continuations never switch or replay.
  Reserve does not consume reset credits. If regular and Reserve Luna capacity are unavailable,
  the request follows normal rotation and upstream quota handling without substituting another
  public OpenAI model. A 429/503 or transport error never zeros Reserve capacity without
  authoritative provider evidence.
- `prodex ping openai` is an all-account application-level diagnostic: it snapshots configured
  eligible OpenAI profiles, sends the text `hello` through the normal OpenAI/Codex runtime path
  with each probe pinned to its profile and cross-profile fallback disabled, and records every
  terminal result. Interactive human invocations select the model and reasoning effort first via
  the Ratatui Prodex Ping picker; `--model` and `--effort` can preselect them. `--json` and
  non-terminal invocations must remain non-interactive. The selected effort is validated against
  the OpenAI model catalog and passed to Codex as `model_reasoning_effort`. A valid completed model
  response is sufficient; exact response wording is not a contract. It is not a DNS, TCP, TLS,
  ICMP, `/models`, or server-health probe. The command exits non-zero when any requested profile
  fails while separately reporting whether any profile remains usable.
- OpenAI Secure MCP Tunnel readiness remains layered: local MCP/browser checks and tunnel-client
  `/healthz`/`/readyz` prove local runtime readiness only. Runtime compatibility accepts official
  stable tunnel-client 0.0.13 or newer when its version metadata is self-consistent and the required
  `run` capability probe succeeds; release qualification tracks the latest stable reference rather
  than maintaining an exact runtime allowlist. Prodex must not report ChatGPT
  connector readiness without observed remote connector traffic; workspace association and
  Tunnels Read + Use permissions remain external control-plane requirements.
- Resume launches preserve the session's last model unless the user supplies an explicit model override.
- A fresh successful quota fetch is authoritative over historical authentication-backoff diagnostics.
- Selection, admission, affinity, backoff, and first-chunk events must be structured in runtime logs.
- Upstream HTTP/WebSocket connection reuse should be preserved where it does not change Codex semantics.
- Secrets remain profile-isolated, redacted in diagnostics, and covered by audit events for Prodex-owned mutations.
- Mojo-backed critical-signal grouping receives only synchronous non-secret diagnostic line views;
  it does not log, persist, or retain text, and arbitrary prompts/auth payloads remain Rust-owned.
- Rich Mojo v2 also receives only bounded non-secret identifiers, capability labels, opaque artifact
  references, and route-policy fields. It returns caller-owned structured records; its arena-backed
  context, policy, routing, fallback, and rehydration planners never receive credentials, paths,
  prompts, or provider wire payloads, and a Mojo-enabled error never triggers Rust recomputation.

<!-- BEGIN GENERATED RUNTIME_PROXY_KEYS -->
| Policy key | Environment override | Default | Meaning |
| --- | --- | --- | --- |
| `runtime_proxy.worker_count` | `PRODEX_RUNTIME_PROXY_WORKER_COUNT` | CPU parallelism clamped to `4..12` | Ingress worker count and separate standard HTTP worker count; compaction has `min(worker_count, compact_active_limit)` workers (at least one). |
| `runtime_proxy.long_lived_worker_count` | `PRODEX_RUNTIME_PROXY_LONG_LIVED_WORKER_COUNT` | `parallelism * 2` clamped to `8..24` | Worker count in each of two isolated pools: HTTP responses and WebSocket connections. |
| `runtime_proxy.probe_refresh_worker_count` | `PRODEX_RUNTIME_PROBE_REFRESH_WORKER_COUNT` | CPU parallelism clamped to `2..4` | Background profile probe refresh workers. |
| `runtime_proxy.async_worker_count` | `PRODEX_RUNTIME_PROXY_ASYNC_WORKER_COUNT` | CPU parallelism clamped to `2..4` | Async runtime worker count. |
| `runtime_proxy.long_lived_queue_capacity` | `PRODEX_RUNTIME_PROXY_LONG_LIVED_QUEUE_CAPACITY` | `long_lived_worker_count * 8` clamped to `128..1024` | Bounded queue capacity per worker lane; a full lane fails fast without blocking control or other lanes. |
| `runtime_proxy.active_request_limit` | `PRODEX_RUNTIME_PROXY_ACTIVE_REQUEST_LIMIT` | `worker_count + long_lived_worker_count * 3` clamped to `64..512` | Global local admission cap for fresh runtime proxy requests. |
| `runtime_proxy.responses_active_limit` | `PRODEX_RUNTIME_PROXY_RESPONSES_ACTIVE_LIMIT` | `75%` of global limit, clamped to `4..global` | Lane cap for main Responses traffic. |
| `runtime_proxy.compact_active_limit` | `PRODEX_RUNTIME_PROXY_COMPACT_ACTIVE_LIMIT` | `25%` of global limit, clamped to `2..6` | Lane cap for `/responses/compact`. |
| `runtime_proxy.websocket_active_limit` | `PRODEX_RUNTIME_PROXY_WEBSOCKET_ACTIVE_LIMIT` | `long_lived_worker_count` clamped to `2..global` | Lane cap for websocket transport. |
| `runtime_proxy.standard_active_limit` | `PRODEX_RUNTIME_PROXY_STANDARD_ACTIVE_LIMIT` | `worker_count / 2` clamped to `2..8` | Lane cap for other unary proxy traffic. |
| `runtime_proxy.profile_inflight_soft_limit` | `PRODEX_RUNTIME_PROXY_PROFILE_INFLIGHT_SOFT_LIMIT` | `4` | Fresh selection starts penalizing profiles above this in-flight count. |
| `runtime_proxy.profile_inflight_hard_limit` | `PRODEX_RUNTIME_PROXY_PROFILE_INFLIGHT_HARD_LIMIT` | `8` | Fresh selection avoids profiles whose next weighted admission would exceed this count; a route always admits one request, and hard affinity still wins. |
| `runtime_proxy.admission_wait_budget_ms` | `PRODEX_RUNTIME_PROXY_ADMISSION_WAIT_BUDGET_MS` | `750` | Normal wait budget for local admission pressure. |
| `runtime_proxy.pressure_admission_wait_budget_ms` | `PRODEX_RUNTIME_PROXY_PRESSURE_ADMISSION_WAIT_BUDGET_MS` | `200` | Shorter admission wait budget when proxy is already under pressure. |
| `runtime_proxy.long_lived_queue_wait_budget_ms` | `PRODEX_RUNTIME_PROXY_LONG_LIVED_QUEUE_WAIT_BUDGET_MS` | `750` | Legacy compatibility setting; ingress queue admission no longer sleeps. |
| `runtime_proxy.pressure_long_lived_queue_wait_budget_ms` | `PRODEX_RUNTIME_PROXY_PRESSURE_LONG_LIVED_QUEUE_WAIT_BUDGET_MS` | `200` | Legacy compatibility setting; full ingress queues return retryable 503 immediately. |
| `runtime_proxy.http_connect_timeout_ms` | `PRODEX_RUNTIME_PROXY_HTTP_CONNECT_TIMEOUT_MS` | `5000` | Upstream HTTP connect timeout. |
| `runtime_proxy.stream_idle_timeout_ms` | `PRODEX_RUNTIME_PROXY_STREAM_IDLE_TIMEOUT_MS` | `300000` | Responses stream idle timeout, aligned with Codex behavior. |
| `runtime_proxy.compact_request_timeout_ms` | `PRODEX_RUNTIME_PROXY_COMPACT_REQUEST_TIMEOUT_MS` | `90000` | Total request timeout for unary remote compact calls before Codex can observe failure and retry. |
| `runtime_proxy.sse_lookahead_timeout_ms` | `PRODEX_RUNTIME_PROXY_SSE_LOOKAHEAD_TIMEOUT_MS` | `1000` | Pre-commit SSE lookahead timeout. |
| `runtime_proxy.prefetch_backpressure_retry_ms` | `PRODEX_RUNTIME_PROXY_PREFETCH_BACKPRESSURE_RETRY_MS` | `10` | Retry delay while stream prefetch is backpressured. |
| `runtime_proxy.prefetch_backpressure_timeout_ms` | `PRODEX_RUNTIME_PROXY_PREFETCH_BACKPRESSURE_TIMEOUT_MS` | `1000` | Max wait for stream prefetch backpressure to clear. |
| `runtime_proxy.prefetch_max_buffered_bytes` | `PRODEX_RUNTIME_PROXY_PREFETCH_MAX_BUFFERED_BYTES` | `786432` | Max buffered prefetch bytes before backpressure. |
| `runtime_proxy.websocket_connect_timeout_ms` | `PRODEX_RUNTIME_PROXY_WEBSOCKET_CONNECT_TIMEOUT_MS` | `15000` | Upstream websocket connect timeout. |
| `runtime_proxy.websocket_happy_eyeballs_delay_ms` | `PRODEX_RUNTIME_PROXY_WEBSOCKET_HAPPY_EYEBALLS_DELAY_MS` | `200` | Delay before alternate websocket TCP connect attempt. |
| `runtime_proxy.websocket_precommit_progress_timeout_ms` | `PRODEX_RUNTIME_PROXY_WEBSOCKET_PRECOMMIT_PROGRESS_TIMEOUT_MS` | `8000` | Websocket pre-commit progress timeout. |
| `runtime_proxy.websocket_connect_worker_count` | `PRODEX_RUNTIME_WEBSOCKET_CONNECT_WORKER_COUNT` | CPU parallelism clamped to `4..16` | Worker count for bounded websocket TCP connect executor. |
| `runtime_proxy.websocket_connect_queue_capacity` | `PRODEX_RUNTIME_WEBSOCKET_CONNECT_QUEUE_CAPACITY` | `websocket_connect_worker_count * 8` clamped to `32..128` | Bounded queue capacity for websocket TCP connect work; effective value is at least the worker count. |
| `runtime_proxy.websocket_connect_overflow_capacity` | `PRODEX_RUNTIME_WEBSOCKET_CONNECT_OVERFLOW_CAPACITY` | `websocket_connect_queue_capacity * 4` clamped to `32..512` | Overflow queue capacity for websocket TCP connect work after the bounded queue fills; `0` disables overflow buffering. |
| `runtime_proxy.websocket_dns_worker_count` | `PRODEX_RUNTIME_WEBSOCKET_DNS_WORKER_COUNT` | CPU parallelism clamped to `2..8` | Worker count for bounded websocket DNS resolution executor. |
| `runtime_proxy.websocket_dns_queue_capacity` | `PRODEX_RUNTIME_WEBSOCKET_DNS_QUEUE_CAPACITY` | `websocket_dns_worker_count * 4` clamped to `16..64` | Bounded queue capacity for websocket DNS resolution work; effective value is at least the worker count. |
| `runtime_proxy.websocket_dns_overflow_capacity` | `PRODEX_RUNTIME_WEBSOCKET_DNS_OVERFLOW_CAPACITY` | `websocket_dns_queue_capacity * 2` clamped to `16..128` | Overflow queue capacity for websocket DNS resolution work after the bounded queue fills; `0` disables overflow buffering. |
| `runtime_proxy.websocket_previous_response_reuse_stale_ms` | `PRODEX_RUNTIME_PROXY_WEBSOCKET_PREVIOUS_RESPONSE_REUSE_STALE_MS` | `60000` | Window for reusing a websocket previous-response binding before treating it as stale. |
| `runtime_proxy.broker_ready_timeout_ms` | `PRODEX_RUNTIME_BROKER_READY_TIMEOUT_MS` | `15000` | Startup wait for the runtime broker to become ready. |
| `runtime_proxy.broker_health_connect_timeout_ms` | `PRODEX_RUNTIME_BROKER_HEALTH_CONNECT_TIMEOUT_MS` | `750` | Broker health check connect timeout. |
| `runtime_proxy.broker_health_read_timeout_ms` | `PRODEX_RUNTIME_BROKER_HEALTH_READ_TIMEOUT_MS` | `1500` | Broker health check read timeout. |
| `runtime_proxy.sync_probe_pressure_pause_ms` | `PRODEX_RUNTIME_PROXY_SYNC_PROBE_PRESSURE_PAUSE_MS` | `5` | Pause before synchronous probe work when local pressure is detected. |
| `runtime_proxy.responses_critical_floor_percent` | `PRODEX_RUNTIME_PROXY_RESPONSES_CRITICAL_FLOOR_PERCENT` | `1` | Responses quota pressure classification hint for ordering/observability; positive remaining quota is never hard-blocked, and valid values are `1..10`. |
| `runtime_proxy.startup_sync_probe_warm_limit` | `PRODEX_RUNTIME_STARTUP_SYNC_PROBE_WARM_LIMIT` | `1` | Startup synchronous quota probe warm-up limit, capped internally at `3`. |
<!-- END GENERATED RUNTIME_PROXY_KEYS -->

Positive integer values are required for numeric policy keys, except websocket overflow capacity keys, which may be `0`, and `responses_critical_floor_percent`, which must be between `1` and `10`. The Responses floor is advisory: only authoritative exhausted-window evidence blocks a pre-commit request.
Some effective values are clamped after env or policy resolution to protect runtime bounds.

## Example

```toml
version = 1

[runtime]
log_format = "json"
log_dir = "runtime-logs"

[runtime_proxy]
preset = "many-terminals"
worker_count = 16
active_request_limit = 128
responses_active_limit = 96
profile_inflight_soft_limit = 6
profile_inflight_hard_limit = 10
```


### Native recovery root identity

The launch-local recovery marker tracks canonical native `SessionStart.session_id`,
not an arbitrary completing `notify.thread-id`. A legacy notification cannot replace
an established different root. Repeated hooks for the same root preserve the unread
rollout cursor instead of seeking past a terminal error. A genuine new SessionStart
can switch roots; the existing app-server still verifies identity, workspace,
persistence, quiescence and goal policy before any in-place continuation RPC.

Legacy first-notification bootstrap resolves persisted parent ancestry before
publishing the marker. Resolution reads only the initial rollout metadata;
plain-file recovery offsets use file length rather than parsing conversation
history inside the hook deadline. Compressed rollout selectors use the same
compound-extension policy as session discovery. Ancestry is limited to 32
headers and rejects cycles, conflicting roots, and missing parents.

Local interactive `prodex s <uuid>` resolves a parent-owned V2 worker to its
conversation root before provider/model and recovery selection. The native
`/resume` picker continues to select user-resumable roots. Only the identified
session argument changes; prompts, explicit overrides, independent forks, V1
resume behavior, and remote session namespaces are preserved. Exit guidance
also validates old markers against persisted ancestry without rewriting it.


### Quota-aware continuation handoff

Before a new Responses HTTP request or WebSocket message is sent, a cached,
model-aware quota observation can identify an exhausted owner. When another
compatible account has usable quota and native full-history recovery is proven
safe, Prodex asks Codex to reconstruct the complete request before contacting
that owner. It never sends an opaque continuation delta to another account.
The original upstream 429 and its potentially long retry delay are therefore
avoided for this known-empty-owner case; no synthetic quota failure is invented.

A quota-positive alternative can be recoverable while temporarily busy or in
transport cooldown. HTTP and WebSocket recovery use this distinction consistently,
without bypassing real admission limits, account quarantine, authentication,
model compatibility, cancellation or the original request deadline. Known
five-hour or weekly exhaustion is not treated as unknown quota or as an eligible
fallback. Unknown quota and a healthy continuation owner do not trigger this
preflight handoff. If no safe alternative exists, the existing owner and upstream
failure semantics remain authoritative. Post-commit output is never replayed or
rotated, and reset credits are not consumed by this preflight path.

### Native recovery without progress

An accepted native continuation RPC confirms only control-plane acceptance, not
successful model execution. Repeated terminal failures without new persisted
assistant output, tool results, or completed compaction use Mojo-owned retry
delays of 5, 10, 20, 40, then at most 60 seconds. The first recovery is immediate.
Each new failed turn starts its own delay: a 96-second upstream timeout cannot
consume the cooldown for that failure. Repeated control-transport failures also
back off without requiring another terminal event.

Automatic goal updates, task-start records and synthetic continuation input do
not reset this schedule. Genuine progress or a different root session does.
Recovery continues to verify ownership, quiescence, cancellation and goal budgets;
it neither restarts the frontend nor replays the original prompt. Diagnostics
include `attempts_without_progress`, `retry_wait_ms` and
`control_ack_is_progress=false` rather than treating an RPC acknowledgment as
workflow recovery.

### WebSocket readiness and transport liveness

The Responses read loop consumes buffered TLS/WebSocket bytes with a
nonblocking read, then waits for OS readability only when the library reports
`WouldBlock`. A bounded readiness poll, not a blocking receive timeout, wakes
the Mojo liveness/deadline planner. This distinction is required on Windows:
Microsoft documents a blocking `SO_RCVTIMEO` expiry as leaving the connection
in an indeterminate state. Real I/O timeouts still reach transport recovery;
they are not swallowed as successful polls. Normal blocking mode is restored
before host writes, frame dispatch, and cached upstream reuse.

Buffered response frames are consumed before checking the upstream idle
clock: time spent applying a previous frame or persisting state must not
cause an already-available terminal frame to be discarded as an idle timeout.
This does not weaken the absolute precommit watchdog, which is checked before
and after every nonblocking read, and does not extend idle time on empty polls.
