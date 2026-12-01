# Prodex Architecture Map

Prodex is a Rust workspace with focused crates under `crates/` plus the root `prodex` package.
The root package builds the workspace's single CLI binary and its compatibility library facade.

## Command Path

Normal command flow:

```text
argv
  -> src/main.rs
  -> prodex::main_entry (re-exported from prodex-app)
  -> prodex-app::startup
  -> prodex-cli parsing
  -> prodex-app command_dispatch
  -> prodex-app command handler
  -> focused helper crates
  -> prodex-app reports / prodex-terminal-ui for human output
```

The `prodex gateway` command is dispatched through `prodex-app` and starts the
OpenAI-compatible provider bridge. Keep dependency direction inward. Pure policy and identity
decisions belong in `prodex-domain`, reusable provider/proxy/state helpers belong in their existing
focused crates, and live composition stays in `prodex-app`. Focused crates must not depend back on
`prodex-app`.

Gateway compatibility surfaces include the provider bridge and the runtime broker registry.

- `prodex gateway` and its OpenAI-compatible provider bridge are part of the CLI contract.
- The runtime broker still derives the legacy `/backend-api/prodex/v<version>` mount path when an
  older registry record lacks an explicit path.
- `npm/prodex-gateway-sdk` contains client methods for admin and billing. Verify a matching
  server implementation before documenting endpoint support.

Key crates and files:

- `prodex-cli`: clap argument model, help text, and default `prodex <args>` to `prodex run <args>` rewrite.
- `prodex-app`: orchestration layer. `command_dispatch.rs` routes parsed commands to handler modules.
- `prodex-app::reports`: report models/rendering used only by app-owned screens.
- `prodex-terminal-ui`: terminal width/layout helpers. Keep it generic; it should not know app or runtime proxy internals.

Common command edit points:

- `prodex session`: `crates/prodex-app/src/app_commands/session.rs`, `crates/prodex-session-store`, `crates/prodex-app/src/reports/session.rs`.
- `prodex quota`: `crates/prodex-app/src/app_commands/quota.rs`, `crates/prodex-app/src/quota_support`, `prodex-quota`, `prodex-runtime-quota`, `crates/prodex-app/src/reports`.
- `prodex doctor`: `crates/prodex-app/src/app_commands/doctor.rs`, `crates/prodex-app/src/runtime_doctor`, `prodex-runtime-doctor`, `prodex-runtime-broker-log`.
- Profile commands: `crates/prodex-app/src/profile_commands`, `prodex-profile-identity`, `prodex-profile-export`, `prodex-shared-codex-fs`.
- Release metadata: root `Cargo.toml`, crate manifests, lockfile, npm manifests, and versioned docs snippets. Parent release flow wires those together; avoid touching release metadata unless assigned.

## ChatGPT Expose Composition

The supported expose product is `prodex s expose` with local loopback access or
an explicit OpenAI Secure MCP Tunnel. Retired Cloudflare/public expose,
standalone `prodex expose`, and legacy optimizer command paths are not part of
this architecture.

## Runtime Proxy Hot Path

Runtime launch and proxy flow:

```text
prodex run / prodex super
  -> prodex-app runtime_launch
  -> prodex-runtime-launch plans child process and env
  -> prodex-app runtime_proxy owns live transport orchestration
  -> prodex-runtime-proxy supplies side-effect-free classifiers, boundary types, and helpers
  -> upstream Codex / ChatGPT / Claude-compatible runtime
```

Hot path invariants:

- Preserve hard affinity: `previous_response_id -> profile`, `x-codex-turn-state -> profile`, and session-scoped `session_id -> profile`.
- An owner-bound WebSocket continuation may release affinity after a pre-commit usage limit only by asking Codex to replay full context; its delta request is never sent to another profile.
- Rotate only before commit: before first accepted unary response, before first committed stream response, or before returning quota/overload to Codex.
- Do not rotate mid-stream after model output starts.
- Pass through upstream status/body/stream payloads unless the proxy failed before any upstream response existed.
- Keep request and stream commit paths non-blocking. Avoid disk I/O, broad reads, unbounded thread spawn, and terminal output while Codex TUI runs.
- Keep endpoint health scoped where possible: `responses`, `/responses/compact`, websocket, and other lanes should not poison each other without a deliberate reason.
- Reload runtime policy only from publication consumers or other bounded background paths. Validate the candidate before atomically replacing the normalized per-root cache entry; failed reloads leave the previous entry untouched.

Local Responses WebSockets park in a bounded connection cache between messages.
A fixed executor owns the socket, parser fragments and upstream lineage exclusively
while handling a message; idle connections do not reserve an executor or active
request admission. A separate expiry worker removes expired WebSocket handshakes
without waiting for inference work to finish. Only non-executing cached connections
are evicted when that cache is full; quota and continuation ownership remain intact.

`response.interrupt` is a connection-bound control, not a new inference request.
Live interrupts are forwarded alongside upstream output on the owning socket.
Both acknowledgement/completion orders preserve the actual acknowledgement and
exactly-once output. Late interrupts may use the matching cached transport, but
missing or replaced owners fail closed without opening a connection, rotating an
account, fabricating an acknowledgement, or replaying a committed response.

Runtime proxy edit points:

- Live orchestration: `crates/prodex-app/src/runtime_proxy`.
- Side-effect-free proxy helpers, the bounded route-decision trace, and gateway request-constraint planning: `crates/prodex-runtime-proxy`.
- Provider catalog limits, request-requirement parsing, token estimation, and pure model constraint evaluation: `crates/prodex-provider-core`.
- Gateway startup and provider translation: `crates/prodex-app/src/app_commands/gateway.rs`,
  `crates/prodex-app/src/runtime_launch`, and `crates/prodex-app/src/runtime_launch/proxy_startup`.
- Launch planning: `crates/prodex-app/src/runtime_launch`, `prodex-runtime-launch`.
- Policy and tuning: `prodex-runtime-policy`, `prodex-runtime-tuning`,
  `crates/prodex-app/src/runtime_policy.rs`, and the [runtime policy reference](runtime-policy.md).
- Benchmark support: `prodex-bench-support`, root `benches/`.

For fresh profile selection, start in `crates/prodex-app/src/runtime_proxy/selection/next.rs`. Its
`prepare` module reads current quota and load from the selection catalog. The app's
`selection_plan.rs` builds inputs for `prodex-runtime-proxy`, which calls the Mojo candidate
planner. The app walks the returned candidates and owns retries and transport effects.

## State And Persistence

State flow:

```text
prodex-app runtime/profile/session handlers
  -> prodex-state / prodex-runtime-state data models
  -> prodex-runtime-store / prodex-session-store merge and compaction helpers
  -> prodex-app runtime_persistence for process integration
```

Key crates:

- `prodex-state`: profile and app state models.
- `prodex-runtime-state`: runtime lane counters, bindings, snapshots, and scheduled-save models.
- `prodex-runtime-store`: merge and compaction helpers for persisted runtime state.
- `prodex-session-store`: persisted shared Codex session metadata helpers.
- `prodex-secret-store`: profile secret storage and reusable bounded, read-only
  projected secret resolution. The external provider design is recorded in
  [ADR 0009](enterprise-governance/adrs/0009-external-secret-vault.md).
- `prodex-profile-export`: encrypted import/export envelopes.

Persistence rules:

- Cross-process saves must remain merge-safe for active profile, last-run timestamps, response bindings, and session bindings.
- Runtime state saves must not block request/stream commit paths.
- Graceful proxy shutdown closes save admission and advances the proxy's queued state and continuation
  journal writes. The proxy waits up to 500 ms for accepted saves. A save still in flight can retain the
  runtime owner lock until it finishes or the process exits.
- Add merge/persistence regression tests when changing state shape or save behavior.

## Quota, Doctor, Observability

Quota and diagnostics path:

```text
prodex-app command handler
  -> prodex-quota / prodex-runtime-quota / prodex-runtime-doctor
  -> prodex-app reports / prodex-terminal-ui
  -> terminal for Prodex-owned screens only
```

Key crates:

- `prodex-quota`: quota API models, auth helpers, and quota rendering helpers.
- `prodex-runtime-quota`: runtime quota snapshots and summaries; Mojo owns scoring, scheduling,
  provider order, and profile rotation while Rust retains state and time normalization.
- `prodex-runtime-doctor`: runtime diagnostics parsing, summaries, suggestions, and rendering.
- `prodex-runtime-log`: runtime log path and marker helpers.
- `prodex-runtime-broker`, `prodex-runtime-broker-log`, and `prodex-observability`: broker registry DTOs, log parsing, and telemetry attributes.
- `prodex-audit-log`: append/query/render helpers for structured audit events.
- `prodex-redaction`: shared diagnostic redaction helpers.

Observability rules:

- Prodex-owned screens may print before launching Codex or in standalone commands.
- Runtime notices while Codex TUI runs go to log files only.
- If runtime stalls, inspect latest runtime log markers before changing selection or transport behavior.
- `prodex-observability` owns `TelemetryAttribute`; its `mojo` feature routes `as_metric_label` through a bounded Mojo privacy validator. Rust retains the strings; Mojo receives borrowed bytes and returns only a validation tag. Feature-off Rust builds use the separate compatibility implementation, never a runtime fallback after a Mojo error.
- `prodex log` is the canonical short form of `prodex log stream`; both use one live handler.
  `prodex log upstream` remains the explicit upstream-payload mode. All three share the human TUI
  title `Prodex Log`. Their right-aligned t/s field is output tokens per active generation second,
  sourced from existing token-usage timing; prompt/cache tokens, payload bytes, TTFT, and unrelated
  processes are not included. After a valid measurement the latest numeric rate remains visible
  as `last N t/s` while idle; before any measurement the field is `— t/s`. The human stream view coalesces
  repeated low-signal profile-load observations into bounded episodes with occurrence/run counts;
  `--json` remains an individual-event output path. Bounded live-buffer or oversized-line loss is
  surfaced as a `runtime_log_gap` event instead of advancing the subscriber cursor silently. The
  local receive-to-render fixture uses 128 mixed events and requires p95 at or below 250 ms; live
  viewers poll at 100 ms without a busy loop.

## Session, Profile, And Shared Codex FS

Profile and filesystem flow:

```text
profile/session command
  -> prodex-app profile/session handler
  -> prodex-core path discovery
  -> prodex-shared-codex-fs for shared Codex file operations
  -> prodex-state / prodex-session-store for persisted metadata
```

Key crates:

- `prodex-core`: path discovery and common filesystem helpers.
- `prodex-shared-codex-fs`: shared Codex home file operations.
- `prodex-profile-identity`: account identity parsing and profile-name normalization.
- `prodex-codex-config`: Codex config parsing helpers.
- `prodex-optional-tools`: side-effect-free optional-tool discovery and validation plus temporary-overlay activation.
- `prodex-housekeeping`: cleanup and duplicate-detection helpers.
- `prodex-context`: context audit and compression helpers. Rust owns filesystem/process
  collection, ANSI/line normalization, Unicode trim compatibility, and diagnostic classifiers;
  the Mojo-enabled build owns bounded UTF-8 duplicate grouping and critical-signal row planning
  through `prodex-mojo-core`.

Provider-aware Super model choices use one `prodex-app::runtime_tools::sub_agent_catalog`
effective-catalog loader. It assembles existing local sources (OpenAI cache, imported profile
snapshots, and provider runtime catalogs), reports bounded degraded state without source errors,
and leaves identity normalization, canonical ordering, deduplication, aliases, and known-model
reasoning metadata to `prodex-provider-core`. Main-agent and sub-agent pickers consume this same
source path; picker rendering never performs provider network discovery.
The active OpenAI profile cache takes precedence over the shared cache; snapshots
from different accounts are not unioned. Main-agent and sub-agent reasoning
validation uses the same compiled account-metadata resolver, with canonical API
metadata only when an account supplies no effort information. API-key access
does not inherit ChatGPT-only catalog restrictions.

A usable account catalog is authoritative for picker membership: offline models
are not unioned back into it, and a remembered bundled model absent from it is
not reinserted. Missing/malformed catalogs retain a bounded offline fallback;
explicit unknown custom IDs remain available. Lifecycle facts are separately
reviewed per provider and authentication surface in
`crates/prodex-provider-core/catalog/retired-models.json`, with exact identity
matching delegated to the compiled Mojo catalog owner. They also filter imported
snapshots and generated provider runtime catalogs, so stale files cannot revive
published retirements. Deprecation alone, future retirement dates and another
provider's retirement are not removal evidence.

Codex ChatGPT sign-in uses its own retirement scope. API-key authentication does
not consume the shared ChatGPT entitlement cache or inherit its retirements;
GPT-5.4, for example, remains valid on the API. Local/custom endpoints are not
classified using hosted-provider lifecycle lists. Picker reads never rewrite
user config, credentials, cached catalogs, or already-running sessions. Generic
explicit CLI/custom model execution is not silently retargeted by this cleanup.

The rich Mojo core is an additive ABI v6 boundary for deterministic domain work. The active
context, provider fallback, route-alias policy, provider-routing, and Smart Context planning
paths pass bounded non-secret UTF-8 views and caller-owned record/output arenas to Mojo. Mojo
constructs typed diagnostic, identifier, policy, route-candidate, and context-item values,
performs normalization/parsing/grouping/ranking, and returns validated structured records. Rust
retains the external Serde/TOML/JSON boundaries, tenant/security checks, credentials, IO,
transport, persistence, and public presentation. A Mojo-enabled result error is hard failure;
hard-replaced operations have no feature-off Rust implementation or test oracle. Smart Context
static-item ordering and volatile metadata classification use the Mojo planning and normalization
kernels in every feature mode.

The Rust ABI declarations in `crates/prodex-mojo-core/src/` and paired exports in
`mojo/prodex_core/` define the active signatures, layouts, and per-operation versions. Rust owns
input/output storage; Mojo borrows it only for the synchronous call and retains no pointers.
Adapters validate versions, status tags, record counts, offsets, and capacities before applying
results. ABI changes must keep both sides and their caller tests aligned. Shared heap objects
and runtime Rust fallback recomputation are outside this contract.

The versioned `sub_agent_policy` ABI renders the sub-agent overlay rules and enabled/disabled
dry-run report templates. Rust prepares display DTOs, redacts model/UUID values, quotes and
sanitizes platform paths and launcher commands, and performs overlay filesystem writes; renderer
errors propagate without a Rust text-template fallback.

Login credential commits use structural shared-home preparation only. They retain
private auth files, validated shared links, atomic state persistence, and lifecycle
journals, but do not scan historical rollouts or repair goal attachments under the
profile lifecycle lock. Runtime launch and explicit maintenance still own those
repairs. OpenAI account matching prefers identity from local auth and cached email;
legacy network identity discovery during automatic login runs outside the global
lifecycle lock. Before committing, login reloads state and rechecks both profile
entries and local account identities; a changing snapshot is retried at most three
times rather than overwriting another account. Concurrent quota commands can read
state while that network lookup waits. Named-profile interactive authentication
retains its existing lifecycle exclusion against remove/recreate races.

## Boundary Guard

Run:

```bash
node scripts/ci/crate-boundary-guard.mjs
```

The guard parses workspace Cargo manifests and fails on direct dependency edges that obviously point upward or across boundaries:

- focused crates depending on `prodex-app`
- low-level helper crates depending on app, report, terminal, runtime launch, or runtime proxy layers
- `prodex-terminal-ui` depending on app or runtime proxy layers
- `prodex-runtime-proxy` depending on app or terminal/report/orchestration crates

When a rule fires, prefer one of these fixes:

- Move shared DTOs or pure helpers down into a focused helper crate.
- Keep app-specific report rendering in `prodex-app::reports`; keep generic terminal layout in `prodex-terminal-ui`.
- Call orchestration upward from `prodex-app`, not from helper crates.
- Keep hot-path runtime proxy helpers side-effect-free in `prodex-runtime-proxy`.

## Provider and launch ownership

`prodex-runtime-launch/mojo` delegates Codex argument/configuration plans through
versioned borrowed OS-string views, retaining native ownership in Rust. Provider
JSON transformations use a shared Serde acquisition module, parent-checked
borrowed JSON records, caller-owned scratch and an exactly measured output arena.
Mojo owns complete tool shaping and DeepSeek message/adjacency/metadata semantics;
Rust owns JSON compatibility parsing and materialization. A validation error does
not trigger a Rust semantic fallback. Transport, affinity, process supervision,
credentials and durable state remain outside these pure transformation calls.
Provider error class/cooldown and rejected-request-member decisions use Mojo in
every feature mode. Rust retains bounded Serde error-body parsing and structured
code selection; Mojo receives the 64 KiB-bounded error tree for member matching.
Kiro model-catalog array precedence, aliases, Unicode trimming, and optional
metadata selection use a versioned Mojo plan. Rust retains Serde tree acquisition,
checked output mapping, canonical catalog deduplication, and provider-limit checks;
Mojo errors do not trigger a Rust catalog-policy fallback.


Provider catalog refresh preserves the distinction between account inventories and
Prodex-generated runtime metadata. OpenAI, Copilot, and Kiro account snapshots
remain authoritative. Generated Gemini, DeepSeek, and local catalogs supplement
current bundled choices instead of hiding newly supported models after upgrades.
Copilot Claude wire IDs use dotted versions; native Anthropic IDs keep their
hyphenated versions, and prior Copilot spellings remain explicit compatibility aliases.
