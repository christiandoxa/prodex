# Security Test Matrix

This matrix records validation evidence collected for the former enterprise
gateway and expose implementations. The status labels describe the source
versions reviewed at the time. Maintained coverage is documented in the
[testing guide](testing.md) and the [surviving governance matrix](enterprise-governance/test-matrix.json).

Status meanings:

- `pass`: recorded test evidence proved the control;
- `partial`: some control exists, but the stated requirement is not proven end to end;
- `missing`: the reviewed code contradicted the requirement or lacked proof;
- `pending`: evidence collection was incomplete;
- `historical`: the cited implementation and its tests have been retired.

## Phase 1 Mandatory Controls

| Threat | Required control | Test/evidence | File(s) | Recorded status |
| --- | --- | --- | --- | --- |
| Remote shell exposed implicitly | tunnel opt-in, loopback-only local server, prominent warning | CLI default/limit tests; `expose_connection_flood_keeps_fixed_worker_count` | `crates/prodex-cli/tests/src/expose.rs`; `crates/prodex-app/src/expose/tests.rs` | pass |
| Capability leaks through URL/logs | one-time fragment bootstrap; header exchange; opaque redacted session | URL, status, `Debug`, and tunnel-error sentinels | `crates/prodex-app/src/expose/tests.rs` | pass |
| Bootstrap replay or stale sessions | single use, short TTL, rotation/revocation, secure cookie attributes | expiry/replay, cookie, rotation, revoke, and idle tests | `crates/prodex-app/src/expose/tests.rs` | pass |
| Cross-origin shell mutation | strict Origin/Host plus session-bound CSRF policy | missing/foreign Origin, duplicate header, Host, and mutation negatives | `crates/prodex-app/src/expose/tests.rs` | pass |
| Expose resource exhaustion | bounded workers, clients, queues, input rate/body, idle timeout, shutdown | slow-socket flood, queue saturation, max-client, and PTY join tests | `crates/prodex-app/src/expose/tests.rs` | pass |
| Data plane forwards unknown routes | explicit data-plane allowlist; `Unknown` returns stable 404 before backend | server and deployed-backend call-count tests | `crates/prodex-gateway-server/src/tests.rs`; `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_tests/gateway_application_boundary.rs` | pass |
| Control plane accepts wrong route | explicit control-plane allowlist plus selected health probes | per-plane matrix and unknown-control-operation tests | `crates/prodex-gateway-server/src/tests.rs`; `crates/prodex-gateway-http/tests/http_policy.rs` | pass |
| Front/application parser disagreement | one exact `CanonicalRequestTarget` object used for classification, auth, audit, metrics, and forwarding | shared-parser corpus, source guard, and exact-forwarding tests | `crates/prodex-gateway-server/src/lib.rs`; `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_application_runtime.rs`; `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_pipeline.rs` | pass |
| Ambiguous request-target bypass | reject malformed encoding, encoded separators, backslashes, dot/repeated segments, whitespace, absolute form, non-ASCII | raw TCP corpus, 10,000-case property test, fuzz harness | `crates/prodex-gateway-http/tests/http_policy.rs`; `fuzz/fuzz_targets/canonical_request_target.rs` | pass |
| Route alias crosses planes | alias publication validates typed target plane | canonical/versioned/compatibility kind-and-plane pairs | `crates/prodex-gateway-http/src/route.rs`; `crates/prodex-gateway-http/tests/http_policy/routing.rs` | pass for current static aliases |
| OIDC/JWKS SSRF | one validated URL/origin/address/redirect policy in production | malicious document/redirect/IP/NAT64/6to4 and connected-peer tests | `crates/prodex-authn/tests/oidc.rs`; `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_gateway_admin_auth/tests.rs` | pass |
| OIDC network I/O stalls auth | immutable cache snapshot; bounded background refresh/LKG | parsed-JWKS `ArcSwap`, request-path no-I/O, stale/LKG, and shutdown tests | `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_gateway_admin_auth/cache.rs`; `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_gateway_admin_auth/tests.rs` | pass |
| OIDC resource exhaustion | body/time/cache/concurrency/retry bounds | oversized/slow body, cache/resolver caps, backoff tests, fuzz harness | `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_gateway_admin_auth/tests.rs`; `fuzz/fuzz_targets/oidc_endpoint_policy.rs` | pass |
| Browser admin mutation forged cross-site | per-session double-submit CSRF cookie/header bound by SHA-256 digest; front-channel logout is POST-only; duplicate tokens fail closed; legacy sessions reauthenticate | safe-method and session-bound token predicates, route-specific method response, missing/wrong/duplicate token, legacy-session, and dashboard-header tests | `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_gateway_browser.rs`; `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_gateway_dashboard.rs` | pass |
| Runtime configuration changes under active requests | one typed startup snapshot; no tuning reads on hot paths | loader count/error/listener-order, gateway refresh-parity, URL-redaction tests, and hot-path guards | `crates/prodex-app/src/runtime_config`; `crates/prodex-app/src/app_commands/runtime_launch/gateway_config.rs`; `crates/prodex-app/tests/src/runtime_config.rs`; `scripts/ci/config-boundary-guard.mjs` | pass: gateway provider, base URL, provider compatibility, auth fallback, state fallback, and Gemini model settings are captured before secret resolution and binding; projected-secret refresh reuses non-secret state and resolves only credential material |
| Broker secret visible in argv/env | bounded versioned inherited IPC bootstrap | command-plan snapshot and malformed/truncated/oversized bootstrap tests | `crates/prodex-runtime-broker/src/process.rs`; `crates/prodex-runtime-broker/tests/src/process.rs` | pass |
| Broker secret leaks via formatting | redacted wrapper, no raw `Display`, zeroize on drop | formatting, error, log, audit, header, and process-plan sentinels | `crates/prodex-runtime-broker/src/admin.rs`; `crates/prodex-runtime-broker/tests/src/lib.rs` | pass |
| Broker secret persists in registry/backup/health | metadata/secret separation and non-secret health identity | registry/backup/health snapshots, rotation, native Windows gate | `crates/prodex-app/src/runtime_broker/registry/store.rs`; `.github/workflows/ci.yml` | pass on Unix and Windows |
| Timing oracle in bearer comparison | one constant-time comparison helper | centralized caller inventory and functional tests | `crates/prodex-runtime-broker/src/admin.rs`; `crates/prodex-app/src/runtime_broker/admin.rs` | pass |

## ChatGPT Expose Controls

| Threat | Required control | Test/evidence | File(s) | Recorded status |
| --- | --- | --- | --- | --- |
| Public MCP route exposes browser shell | exact public Host plus exact capability path; browser routes return 404 | loopback/public route matrix and cross-host negatives | `crates/prodex-app/src/expose/mcp_tests.rs` | pass |
| Expose capability is guessed or replayed | 32-byte OS CSPRNG token, unpadded URL-safe encoding, in-memory digest, constant-time comparison, process-local revocation | entropy, encoding, digest, wrong-token, shutdown, and redacted-Debug tests | `crates/prodex-app/src/expose/session.rs`; `crates/prodex-app/src/expose/tests.rs`; `crates/prodex-app/src/expose/mcp.rs` | pass |
| Capability leaks through process or diagnostics | no capability in child argv/env, cloudflared argv/output, logs, errors, or Debug; initial URL is the sole intended display | child stdin/argv, cloudflared parser, redaction, error, and Debug sentinels | `crates/prodex-app/src/expose/run_manager.rs`; `crates/prodex-app/src/expose/runtime.rs`; `crates/prodex-app/src/expose/mcp.rs` | pass |
| MCP transport is incompatible or streaming-dependent | Streamable HTTP POST, JSON response mode, protocol metadata/header validation, no long-lived GET/SSE, 202 notifications | server/discover/initialize, tools/list/call, malformed JSON, header, Accept, GET, and no-SSE tests | `crates/prodex-app/src/expose/mcp.rs`; `crates/prodex-app/src/expose/mcp_tests.rs` | pass |
| Long-running call blocks or has unbounded state | explicit run IDs, bounded active/queued/retained runs, ring events/output, per-run cancellation | fake Super child success/failure, concurrent managers, truncation, and process-tree cancellation tests | `crates/prodex-app/src/expose/run_manager.rs`; `crates/prodex-app/src/expose/run_manager_tests.rs` | pass |
| Parallel endpoint crosses workspace or run state | one captured workspace, process-local manager, separate port/tunnel/capability/child group | three-manager workspace sentinel, capability/run cross-use, output/cancellation/shutdown isolation tests | `crates/prodex-app/src/expose/mcp_tests.rs`; `crates/prodex-app/src/expose/run_manager_tests.rs` | pass |
| Quick Tunnel is falsely advertised or leaks legacy routes | direct typed `cloudflared` argv, strict hostname validation, bounded readers, public MCP readiness probe, fail-closed tunnel exit | parser negatives, bounded/no-URL/early-exit fixtures, and public probe path | `crates/prodex-app/src/expose/runtime.rs`; `crates/prodex-app/src/expose/mcp/probe.rs` | pass in deterministic tests; live Cloudflare remains environment-dependent |
| Full Super semantics fork at MCP boundary | MCP launches the normal Prodex executable with typed Super args and stdin task transport | child model/effort/URL/argv assertions and shared runtime launch path | `crates/prodex-app/src/expose/run_manager/child_args.rs`; `crates/prodex-app/src/app_commands` | pass |

Invalid, disallowed-zero, and overflowing gateway OIDC timing environment values now prove
aggregated fail-closed startup rejection; cache-header clamping remains covered only for untrusted
HTTP metadata that can reach a valid typed runtime snapshot.

## Cross-Cutting Acceptance Controls

| Threat | Required proof | Test/evidence | File(s) | Status |
| --- | --- | --- | --- | --- |
| Credential-scope bypass | production canonical authn/application gate for every credential kind | evidence-backed principal/OIDC scope negatives, per-plane route tests, and production guard | `crates/prodex-application/src/request_context.rs`; `crates/prodex-authn/src/evidence.rs`; `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_tests/gateway_auth_evidence.rs`; `scripts/ci/production-boundary-guard.mjs` | pass: production derives required scope from the canonical route and authenticates verified principal/OIDC evidence through the typed application boundary; compatibility planners are guard-rejected |
| Control-plane transport or maker-checker collapses to one credential | native mTLS on the dedicated listener plus distinct projected admin credentials for one explicit tenant | former transport-policy, credential-isolation, and mTLS probe tests | Git history for the retired dedicated control plane | historical: the former listener validated client certificates and distinct resolved admin credentials |
| Cross-tenant access | authoritative application authz plus storage-adapter negatives | tenant/scope matrices, deterministic in-transaction foreign-preimage no-write test, and two-proxy file/SQLite foreign-replacement tests | `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_gateway_admin_auth/admin.rs`; `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_gateway_admin_keys.rs`; `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_gateway_admin_scim.rs`; `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_tests/gateway_admin_toctou.rs`; `scripts/ci/production-boundary-guard.mjs` | pass: application-owned governance scope is rechecked against authoritative key/SCIM pre-images and planned post-images inside each backend lock/transaction before mutation; scope denial is a stable audited 403 with no write |
| Control-plane replay or duplicate mutation | principal-scoped hashed keys and a durable duplicate check before side effects | missing-key, duplicate, restart/backend, and no-secret-persistence tests | `crates/prodex-domain/src/idempotency.rs`; `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_gateway_admin_execution.rs`; `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_gateway_admin_store_mutation/atomic.rs`; `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_tests/gateway_admin_crud.rs` | pass: duplicates return one stable 409 with no second mutation, audit event, response body, or token stored |
| Concurrent control-plane writes fork audit or partially commit | mutation projection, completed idempotency marker, and canonical audit link share one backend lock/transaction | bounded file history, terminal-head digest, rollback, SQLite transaction, and backend adapter tests | `crates/prodex-domain/src/audit/digest.rs`; `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_gateway_admin_store_mutation/atomic.rs`; `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_gateway_admin_store_mutation/atomic/postgres.rs` | pass: file, SQLite, PostgreSQL, and Redis compute/commit one chain link inside the authoritative atomic boundary |
| Lost key or SCIM update | authoritative `If-Match` check inside the mutation lock/transaction | stale/current/wildcard key and SCIM precondition tests, including PATCH and PUT | `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_gateway_admin_keys.rs`; `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_gateway_admin_scim.rs`; `crates/prodex-gateway-http/tests/http_policy/routing.rs` | pass: stale preconditions produce an audited 412 without mutation |
| Provider secret escapes application boundary | configured `SecretRef` reaches invocation and resolves only in adapter | configured-reference, rotation, redaction, and resolution-failure tests | `crates/prodex-app/src/app_commands/runtime_launch/gateway_secret_config.rs`; `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_application_data_plane.rs`; `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_transport/projected_credential.rs` | pass |
| Provider translation reads service-host files | gateway disables local file access before provider translation | Gemini gateway request includes explicit and `@path` references; captured upstream body excludes file contents | `crates/prodex-app/src/runtime_launch/proxy_startup/gemini_request.rs`; `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_gemini_send.rs`; `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_tests/request_constraints.rs` | pass |
| Mid-stream rotation | stream-commit/affinity regressions | HTTP/WebSocket commit-state tests | `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_response_spend.rs`; `crates/prodex-app/tests/src/runtime_proxy/affinity.rs` | pass |
| Lost accounting on cancellation | partial-stream reconciliation | completed/interrupted/cancelled reconciliation tests | `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_application_data_plane.rs`; `crates/prodex-storage/tests/reconciliation_lifecycle.rs` | pass |
| Unbounded network-facing work | capacity, timeout, overload, cancellation test for every queue/cache/retry | expose/gateway/OIDC/broker/load bounds | `crates/prodex-app/src/expose/tests.rs`; `tests/load/scenarios.json`; `tests/load/runtime-proxy-load.mjs` | pass for implemented paths; bounded load and runtime-stress thresholds are enforced by the checked-in scenarios and CI gates |
| Request-path schema migration | architecture guard and adapter tests | negative DDL fixture and reconciliation tests | `scripts/ci/production-boundary-guard.mjs`; `crates/prodex-storage/tests/reconciliation_lifecycle.rs` | pass |
| Secret-bearing CLI arg or URL query reintroduced | source guard with malicious self-tests | `node scripts/ci/secret-boundary-guard.mjs --self-test` | `scripts/ci/secret-boundary-guard.mjs` | pass |
| Credentials embedded in service URLs | reject userinfo, passwords, queries, and fragments before request, logging, registry, audit, or child-plan construction; redact URL-bearing `Debug` surfaces | quota/env, Super tail/top-level, profile plan, Presidio, runtime log/registry/local-rewrite, webhook, and telemetry sentinels | `crates/prodex-app/src/quota_support.rs`; `crates/prodex-app/src/profile_local_config.rs`; `crates/prodex-app/src/runtime_broker/spawn.rs`; `crates/prodex-app/src/runtime_launch/proxy_startup.rs`; `crates/prodex-cli/src/runtime_args.rs`; `crates/prodex-presidio/src/lib.rs` | pass |
| Unsafe code spreads | workspace guard and platform safety contract | Clippy/allow/size/boundary guards | `Cargo.toml`; `scripts/ci/allow-attribute-guard.mjs`; `crates/prodex-secret-store/src/secure_file` | pass |
| Dependency/supply-chain compromise | locked audit/deny, immutable inputs, SBOM, checksums, provenance, Gitleaks, fail-closed release malware scan | supply-chain job, EICAR engine proof, final-asset scan, and self-test guard | `.github/workflows/ci.yml`; `.github/workflows/standalone-release.yml`; `scripts/ci/supply-chain-guard.mjs` | pass |

## Phase 4 Secret-File Controls

| Threat | Required control | Test/evidence | File(s) | Current status |
| --- | --- | --- | --- | --- |
| Final or parent link redirects a secret operation | handle-relative traversal, no-follow opens, reparse rejection, identity checks | Unix link/replacement/refresh-lock tests and native Windows gate | `crates/prodex-secret-store/src/secure_file`; `crates/prodex-secret-store/tests/src/tests.rs`; `.github/workflows/ci.yml` | pass on Unix and Windows |
| Weak owner, mode, ACL, or parent trust exposes a secret | current-owner `0600`, trusted parents, projected `0440`, private Windows DACL | mode/owner/parent/projected and malicious-group-ACE tests | `crates/prodex-secret-store/src/secure_file/windows.rs`; `crates/prodex-secret-store/tests/src/tests.rs` | pass on Unix and Windows |
| Partial or oversized secret file is consumed | metadata precheck and bounded read with overflow sentinel | backend/provider/refresh custom-bound tests | `crates/prodex-secret-store/src/file_backend.rs`; `crates/prodex-secret-store/src/projected_provider.rs` | pass |
| Secret write publishes partial or public content | private temporary, flush, atomic replace, directory flush/write-through, identity check | atomic replacement, `0600`, residue, and symlink-target tests | `crates/prodex-secret-store/src/file_backend.rs`; `crates/prodex-secret-store/tests/src/tests.rs` | pass on Unix and Windows |
| Kubernetes rotation mixes generations | pin and validate one `..data` generation | rotation, anchoring, escape, nested-target, and reparse tests | `crates/prodex-secret-store/src/projected_provider.rs`; `crates/prodex-secret-store/tests/projected_secret_provider.rs` | pass on Unix and Windows |
| Secret material survives or escapes generic APIs | zeroize-on-drop, no material `Clone`/serde, closure-scoped exposure | compile-fail doctests, typed telemetry identifiers, shared immutable credential snapshots, and zeroize/redaction tests | `crates/prodex-domain/src/secrets.rs`; `crates/prodex-domain/src/observability.rs`; `crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_gateway_credentials.rs`; `crates/prodex-domain/tests/secrets.rs` | pass: secret material remains closure-scoped; provider, webhook, and observability credentials are shared through immutable `Arc` snapshots; generic raw trace-value construction is unavailable |
| Keyring operations fall back to plaintext or leak backend errors | OS-native credential store, tagged text/binary envelope, bounded values, redacted errors | selection, envelope, location, and error-path tests | `crates/prodex-secret-store/src/keyring_backend.rs`; `crates/prodex-secret-store/tests/src/keyring.rs` | pass |

Compatibility note: `SecretMaterial::expose_secret`, its generic serde implementations, and its
value `Clone` were removed; callers use `with_exposed_secret`. `SecretValue` also no longer clones.
The keyring selection remains source-compatible and now performs native credential-store operations.
Codex-managed profile `auth.json` files remain on the existing hardened file path until their
callers deliberately migrate to the backend-neutral location API.

Windows evidence: `.github/workflows/ci.yml` runs the secret-store, runtime-broker,
profile-export, and application broker-capability tests natively on `windows-latest` with Rust
1.100.0. The supply-chain guard rejects removal, unlocked commands, fail-open behavior, or missing
suite coverage.

## Rich Mojo ABI Evidence

| Threat | Required control | Test/evidence | File(s) | Status |
| --- | --- | --- | --- | --- |
| Malformed rich Mojo record corrupts domain state | Versioned `repr(C)` records, bounded caller-owned arenas, UTF-8 checks, structured issues, and result validation | strict rich self-test and ABI layout fixtures | `crates/prodex-mojo-core/src/rich.rs`; `crates/prodex-mojo-core/src/rich_tests.rs`; `mojo/prodex_core/rich_types.mojo` | pass |
| Oversized or malformed critical-signal input distorts context retention | Native UTF-8 text handling and bounded line and aggregate analysis | Rust tests for oversized input, exact keys, and lost-signal ranges | `crates/prodex-context/src/critical_signal.rs` | pass |
| Heap-owning Mojo types alter release surface | Release archive must stay static and KGEN-free with the existing GLIBC floor | Archive symbol and dependency gates with the historical collection probe | `.github/workflows/ci.yml`, `.github/workflows/release-target.yml`, [collection probe evidence](https://github.com/christiandoxa/prodex/blob/44b0a4df5d8f7dc6429887ef1cfdff6e8d8588c3/scripts/ci/data/mojo-ecosystem-audit.json) | pass |
| Rich path exposes secret or persistent content | Only bounded non-secret diagnostics, identifiers, capability labels, and opaque artifact references cross; no pointer retention | threat-model review and caller-owned lifetime tests | `docs/threat-model.md`; `docs/architecture.md`; rich consumer wrappers | pass |

## Phase 7 Supply-Chain Evidence

| Control | Test/evidence | File(s) | Status |
| --- | --- | --- | --- |
| Immutable GitHub Actions | full-SHA pins with readable tag comments and guard | `.github/workflows`; `scripts/ci/supply-chain-guard.mjs` | pass |
| Exact Rust/MSRV | manifests, workflows, Docker builder, and components use 1.100.0 | `Cargo.toml`; `rust-toolchain.toml`; `Dockerfile` | pass |
| Immutable container inputs | pinned base/service inputs plus a non-deployable Kubernetes template; deployment images and rendered manifests are governed separately | `Dockerfile`; `compose.yaml`; `deploy/kubernetes/prodex-gateway.yaml`; `.github/workflows/standalone-release.yml` | pass |
| License and dependency policy | audit plus deny advisories/bans/licenses/sources | `deny.toml`; `.github/workflows/ci.yml` | pass |
| Unused direct dependencies | pinned `cargo-machete 0.10.1 --with-metadata` | `.github/workflows/ci.yml` | pass |
| Release integrity | SPDX SBOM, attestations, verified `SHA256SUMS`, EICAR engine proof, and ClamAV scan of every final asset before publish | `.github/workflows/standalone-release.yml`; `scripts/ci/supply-chain-guard.mjs` | pass |
| Credential leak scan | digest-pinned Gitleaks and CLI/URL capability guard | `.github/workflows/ci.yml`; `scripts/ci/secret-boundary-guard.mjs` | pass |
| Production secret projection | gateway, control-plane, and migration commands resolve projected `SecretRef` files | `compose.yaml`; `deploy/compose-gateway-policy.toml`; `deploy/kubernetes/prodex-gateway.yaml`; `src/bin/prodex-gateway.rs`; `src/bin/prodex-control-plane.rs`; `src/enterprise_serve.rs` | pass: dedicated data-plane and control-plane policies use typed projected secrets; the three-replica control plane projects separate maker/checker and mTLS identities without provider credentials |

No test may be weakened to match implementation. Internal-detail tests may be replaced only by a
stronger contract test in the same change.
