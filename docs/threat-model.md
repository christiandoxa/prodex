# Prodex Enterprise Threat Model

## Scope

This threat model records the requirements of the former multi-tenant,
multi-replica Prodex enterprise service. The current CLI surface and its provider
bridge are described in [Architecture](architecture.md) and
[Runtime Policy](runtime-policy.md). The status of the original service and
deployment artifacts is documented in [Deployment](deployment.md).

The enterprise design assigns upstream compatibility to composition adapters.
Authorization, governance mutations, storage decisions, and runtime policy
enforcement cross typed boundaries in that design.

This document states required controls and test targets. It does not by itself
prove that a deployment has immutable retention, break-glass evidence, backup
or disaster-recovery coverage, approved RPO/RTO, or complete native-provider
fidelity; deployment acceptance remains environment-specific.

## Assets

- Tenant data and tenant-scoped configuration.
- Virtual keys, service identities, user identities, and break-glass identities.
- Provider credential references and secret-provider configuration.
- Budget reservations, usage counters, and append-only billing ledger events.
- Policy and configuration revisions, signatures, digests, and last-known-good
  cache state.
- Tenant-scoped classification-rule, provider-registry, pricing, and routing-score
  revisions and their active/last-known-good pointers.
- Audit events and audit hash-chain digests.
- Provider traffic, streaming responses, continuation identifiers, and trace
  context.
- Deployment secrets, runtime policy, backup artifacts, and recovery metadata.

## Trust Boundaries

### Public HTTP Boundary

All inbound data-plane and control-plane requests cross an untrusted HTTP
boundary. The gateway HTTP boundary must enforce route classification, method
checks, request body limits, timeout budgets, trace propagation, and auth header
replacement before provider invocation.

### Authentication Boundary

OIDC tokens, service credentials, virtual keys, and break-glass credentials are
untrusted until validated by authentication code that uses cached metadata and
JWKS state. OIDC discovery and JWKS network fetches must not happen on the request path.

### Authorization Boundary

Data-plane, control-plane, and break-glass credentials are not interchangeable.
Every resource operation must authorize against canonical `Principal` and
`TenantContext` values.

### Provider Boundary

Provider adapters are outside the trusted application domain. The provider SPI
must receive only validated invocation plans, `SecretRef` credential references,
and pre-commit retry decisions. It must not weaken continuation affinity or
rotate after a stream is committed; no mid-stream rotation is allowed.

### Deterministic Rust Policy Boundary

Shared deterministic policy code operates on typed values supplied by its Rust
callers. It has no filesystem, network, credential, or persistence access.
Callers validate untrusted inputs before constructing policy inputs and validate
decisions before applying them to live transport or state.

### Durable Storage Boundary

PostgreSQL is the production source of truth for tenant-owned durable state,
budget reservations, and usage ledger events. Application authorization remains
mandatory, while PostgreSQL Row-Level Security provides defense in depth.

### Redis Boundary

Redis is not durable billing state. It is limited to distributed rate limiting,
short-lived cache, and rebuildable coordination. Redis must not store the full
usage map or billing ledger as one JSON/list state that is loaded, mutated, and
rewritten.

### Local SQLite Boundary

SQLite is a compatibility and local-development backend. SQLite schema DDL must
be versioned and invoked from explicit migration flows, not from hot request
paths.

## Threats and Controls

| Threat | Risk | Required controls |
| --- | --- | --- |
| Missing or unknown role claim becomes admin | Vertical privilege escalation | Explicit role mapper; missing or unknown role denies or maps to Viewer only; negative tests |
| Root/admin token used for inference | Data-plane bypass and quota bypass | Distinct credential scopes; data-plane requires data-plane credentials; control-plane credentials cannot call inference |
| Virtual key used for admin endpoints | Tenant or policy takeover | Control-plane routes require control-plane scope and per-resource authorization |
| Break-glass becomes universal bypass | Unbounded emergency privilege | Separate scope, expiry, reason, and audit; no implicit data-plane/control-plane bypass |
| Cross-tenant resource access | Tenant data leakage | Mandatory tenant context, tenant-scoped keys, query predicates, FK/unique/index tenant columns, RLS |
| Process-local request or call IDs collide | Multi-replica id collision and ledger corruption | Typed globally unique IDs, preferably UUIDv7, for request/call/reservation/audit/policy IDs |
| Read-modify-write budget accounting | Lost updates and quota overshoot | Reservation-based accounting and atomic storage plans using SQL transactions/conflict-safe updates |
| Duplicate ledger events on retry | Double charging or inconsistent billing | Idempotency keys and tenant-scoped uniqueness by reservation/call/event kind |
| Stream cancellation loses accounting | Underbilling or leaked reservations | Reconciliation for completed, cancelled, and interrupted streams; expiry recovery |
| DDL during request handling | Availability impact and lock contention | External migrator-only DDL; request paths reject migration planning |
| Redis whole-map JSON state | Lost updates and global lock contention | Atomic Lua/hash/counter operations only; durable ledger remains in PostgreSQL |
| JWKS fetch on request path | Request stalls and identity availability coupling | Cached JWKS decisions, stale-while-revalidate/LKG semantics, no network in auth boundary |
| Blocking I/O, unbounded workers, or mutex-held I/O on request paths | Queue starvation and gateway stalls | Async transport, bounded worker/queue limits, immutable snapshots, and no broad file or network reads while request-path locks are held |
| Domain or shared crates depend on runtime adapters | Policy bypass and untestable side effects | Dependency inversion toward domain/application ports; composition roots alone select concrete adapters |
| Trace context is dropped at a boundary | Incomplete incident and audit correlation | Validate and propagate bounded end-to-end trace context through gateway, application, provider, storage, and export boundaries |
| Secret value leaks in domain, logs, environment, or projected paths | Credential compromise | `SecretRef` in domain, production rejection of CLI/environment credential sources, redacted secret material and provider debug output, canonical projected-root containment, private file modes, and log/error redaction |
| Custom provider inherits ambient OpenAI authentication | OpenAI bearer or account ID disclosure to a non-OpenAI endpoint | Generated Prodex bridge providers require only an explicit local placeholder credential; real provider keys stay in the proxy process, unrelated custom providers remain Codex-owned, and child secret stripping is regression-tested |
| Upstream provider error rewriting | Compatibility breakage and debugging loss | Pass-through upstream status/body/stream after upstream response exists |
| Invalid deterministic policy input is applied to runtime state | Wrong profile selection, unsafe retry, or malformed rewrite | Typed policy inputs, caller-side boundary validation, exhaustive decisions, and behavior tests at the owning crate |
| Mid-stream rotation | Broken transport semantics and affinity | Rotation only pre-commit; continuation bindings preserved |
| High-cardinality telemetry labels | Metrics cardinality explosion | Telemetry attribute validation and bounded labels |
| Failed runtime-policy reload evicts usable policy | Availability loss or hidden partial configuration | Validate before atomic cache replacement, propagate failure, withhold publication acknowledgement, and retry delivery |
| Governance artifact is loaded for the wrong tenant | Cross-tenant policy or provider selection | Explicit configured authority tenant set; tenant-keyed immutable snapshots; no fallback snapshot in enforcing modes; cross-tenant negative tests |
| Stored revision ID differs from the compiled artifact revision | Approval provenance bypass or misleading audit evidence | Create, activation, startup, and refresh require the stored and artifact-internal revisions to match exactly |
| Invalid active provider registry or routing scores replace usable state | Routing outage or attacker-controlled weights | Strict bounded typed compilers; SQLite/PostgreSQL active-to-LKG validation; compile before atomic `ArcSwap`; retain the prior in-memory snapshot on refresh failure |
| Provider is revoked or repriced after route planning | Dispatch through stale authority | Re-read the tenant registry and routing-score snapshots at dispatch; require registry, descriptor, pricing, credential, and score revisions to remain current |
| Backup exists but cannot restore tenant/accounting state | Extended outage, billing loss, or isolation regression | Automated PostgreSQL logical dump/restore drill, checksum, recovery-point-age/restore-time gates, full tenant-table fingerprint, ledger uniqueness, and `NOBYPASSRLS` negative checks; target environments separately prove WAL/PITR and RPO |

## Required Negative Tests

The following tests must exist at the boundary or adapter layer before a feature
is considered enterprise-ready:

- Cross-tenant resource access is denied.
- Horizontal and vertical privilege escalation are denied.
- Missing/unknown role claim never becomes Admin.
- Malformed, expired, unknown-key, and stale-JWKS token cases are denied.
- Admin/control-plane credential cannot call data-plane inference.
- Data-plane/virtual-key credential cannot call control-plane routes.
- Break-glass requires separate scope, non-empty reason, expiry, and audit.
- Replayed idempotency key does not double charge.
- Cancellation or stream interruption reconciles reserved usage.
- Request path cannot plan or execute DDL.
- Redis plans avoid whole-map JSON or whole-list rewrite patterns.
- Malformed runtime-policy reload preserves cached policy or cached absence, returns an error, remains unacknowledged, and installs the corrected replacement on retry.
- Restored PostgreSQL state preserves all tenant/accounting rows, excludes post-backup writes, and denies cross-tenant reads and writes under a non-owner role.
- Provider-registry and routing-score artifacts reject malformed bounds,
  cross-tenant lookup, unsupported executable adapters, revision tampering, and
  invalid refresh without evicting last-known-good state.
- Revocation and pricing revision changes between planning and dispatch deny the
  stale route before provider invocation.
- Runtime policy tests reject malformed inputs and cover deterministic decisions,
  continuation affinity, retry limits, and no-rotation-after-commit behavior.

## Audit Requirements

Security-sensitive actions must produce immutable tenant-scoped audit events:

authentication failures, authorization denials, key creation/rotation/revocation,
policy/config publication, provider credential rotation, budget changes, guardrail
denials, request body limit denials, backup/restore operations, and break-glass
use. Audit records must include tenant ID, principal ID, action, resource,
outcome, reason code, event ID, and hash-chain digest when persisted.

## Residual Risks and Deployment Boundaries

The live config-publication adapter supports both a durable shared-filesystem
transport and a PostgreSQL outbox with replica-scoped acknowledgements and
advisory-lock ownership. Separate node-local roots must not be treated as
replicas of one filesystem transport. Publication records carry revision IDs
and activation targets only; policy artifact distribution remains a separate
deployment responsibility and must make the candidate policy available at each
runtime root before publishing the notification.
Last-known-good runtime policy can delay an intended policy update until retry
succeeds. Reload failures must remain observable, and urgent revocation must use
an explicit fail-closed invalidation path.

The governed registry deliberately exposes only the adapter attached to the
current process as executable. Other provider descriptors may be retained as
non-executable metadata, but this runtime does not claim heterogeneous
cross-adapter fallback. Model aliases and context limits remain route-policy
authority; deployment timeouts and concurrency remain adapter/runtime authority;
live health, quota, circuit, and load remain runtime-state authority. Registry
snapshots carry bounded compliance metadata plus explicit pricing, cost,
latency, risk, and priority revisions without duplicating those live signals.
The lifecycle HTTP adapter parses transport input and performs bounded reads.
All four artifact mutation paths cross `ApplicationGovernanceLifecycleService`
and the atomic idempotent SQLite/PostgreSQL repository contracts before success.
