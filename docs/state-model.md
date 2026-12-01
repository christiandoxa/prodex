# Prodex State Model

This document defines the local state surfaces that must stay predictable across
CLI commands, runtime proxy workers, diagnostics, and future setup/repair flows.

## Authoritative State

`$PRODEX_HOME/state.json` is the durable profile registry.

It owns:

- `active_profile`
- profile metadata and managed `CODEX_HOME` paths
- `response_profile_bindings`
- `session_profile_bindings`
- runtime quota snapshots and short-lived profile health/backoff data

Runtime state updates must stay merge-safe. Writers must preserve unrelated
fields from other processes and avoid replacing the whole file from stale
in-memory snapshots.

## Shared Codex State

Prodex profile auth stays isolated under `$PRODEX_HOME/profiles/<name>`.
Codex-owned shared files default to native `~/.codex` unless
`PRODEX_SHARED_CODEX_HOME` points elsewhere.

Shared Codex state includes:

- `history.jsonl`
- `sessions/`
- `config.toml`
- `environments.toml`
- plugins, skills, prompts, and memory files

These files are Codex-owned compatibility surfaces. Prodex may link, mirror, or
prepare them for a launch, but should not reinterpret chat history or plugin
state as profile authority.

## Runtime Bindings

The runtime proxy must preserve hard affinity:

- `previous_response_id -> profile`
- `x-codex-turn-state -> profile`
- `session_id -> profile` for session-scoped unary routes

These bindings are authoritative for continuations. Fresh selection heuristics,
transport backoff, profile health, and in-flight caps must not override them.
Each new profile registration receives a durable identity. If a profile is
removed and recreated under the same name, journal and snapshot saves discard
incoming bindings recorded under the earlier registration. Existing state
without registration identities remains readable.
Launch preparation carries the selected registration from quota preflight
through proxy startup. Native startup reads the checkpoint and journal, then
checks the registry again before restoring bindings. Startup stops if a
profile in that snapshot was removed or replaced.

## Quota And Health

Quota snapshots and profile health are advisory for fresh selection unless a
request has not yet committed to a profile. Quota classification should remain
specific: generic upstream `429` is not account quota unless the payload clearly
identifies quota or rate-limit exhaustion.

OpenAI regular usage, additional rate-limit buckets, credits, and reset credits
remain separate. Additional buckets are retained with explicit backend admission
state, model mapping, and unknown fields; the current release-qualified Codex
reference is `rust-v0.161.0`, while runtime accepts compatible Codex 0.153.2+
with the required app-server capabilities. The qualified reference exposes these fields, but an explicit source-backed Luna
Reserve identifier is still required before unknown Reserve state is promoted
into automatic routing. An explicitly labelled `Luna Reserve`
bucket is considered only for Luna requests; it is never regular Sol/Terra
capacity. A Luna workflow keeps its requested model as Luna and uses only regular
or explicitly identified Luna Reserve capacity. If both are unavailable, normal
rotation and upstream quota handling apply. Temporary errors do not mark either
capacity class exhausted.

Route-scoped health should remain route-scoped. A `responses` transport penalty
must not automatically poison `/responses/compact` or websocket selection unless
there is explicit evidence.

## Runtime Logs

Runtime logs are diagnostics, not source of truth. Default path is the OS temp
directory, overridable by `PRODEX_RUNTIME_LOG_DIR` or `runtime.log_dir` in
`policy.toml`.

Important files:

- `prodex-runtime-latest.path`
- `prodex-runtime-*.log`
- runtime broker registry and lease files

`prodex doctor --runtime` summarizes recent logs. When adding runtime markers,
update the runtime doctor marker registry and tests so diagnostics remain typed.

## Setup And Optional-Tool State

The retired `prodex setup` command is not part of the current CLI. Install and
optional-tool inspection use `prodex doctor --install`; it must not download
tools or mutate profile auth, shared Codex history, runtime bindings, or
user-managed tool installations.

Optional-tool activation is limited to the temporary launch overlay. Version,
source, commit, and digest metadata in each managed installation must match the
release-vetted metadata compiled into Prodex.

## Expose Instance State

An expose process is intentionally process-local. It owns one captured initial
workspace, one ephemeral capability digest, one MCP server identity, one
selected public endpoint (and a Quick Tunnel child only when Prodex-managed),
one resolved Super configuration, one bounded run manager,
and one set of child process groups. It does not persist the capability, run
table, task text, captured command output, or active model/effort configuration.
Expose lifecycle and action metadata is retained only through the normal bounded,
redacted runtime-log policy so prodex log can account for what the endpoint did.

Multiple expose processes may share the authoritative `PRODEX_HOME` profile,
quota, health, cooldown, auto-rotation, and durable model-preference state
where the existing logical scope requires it. Merge-safe writers remain the
only owners of that shared state. A later preference update must not mutate a
running expose instance; per-run MCP overrides apply only to that run.

## Invariants

- Profile auth isolation is stronger than convenience.
- Shared Codex history remains upstream-compatible.
- Continuation affinity beats selection heuristics.
- Runtime log diagnostics must not become required for request success.
- Setup/repair commands must be idempotent and safe under dirty user state.
- Dry-run output must describe writes before performing them.
