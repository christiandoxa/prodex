# Changelog

Generated from conventional commits. Run `npm run changelog` to refresh.

## 0.173.0 - 2026-12-02

### Runtime

- Preserve bounded mixed error-frame classification (`669899c`)
- Retain live previous-response and compact operations (`c3742b8`)
- Keep ABI status available to runtime-only callers (`c3ea3d3`)
- Reuse SSE framing in the response tap (`512a8d1`)
- Revalidate registrations after reading continuations (`59d6f13`)
- Observe each SSE prelude byte once (`c15f0e7`)
- Carry profile registration through proxy startup (`28f8b18`)
- Honor stream-start BOM across SSE adapters (`52f5d9c`)
- Fence continuation saves by profile registration (`2aece68`)
- Accept a leading BOM in translated SSE (`9cb7b98`)
- Request identity encoding for translated JSON (`f0378e4`)
- Send one content type for generated JSON (`415bab1`)
- Forward incoming user agents once (`1bcb506`)
- Replay inspected SSE bytes before translation (`5f55461`)
- Handle Windows owner lock contention (`e06bf93`)
- Fence first continuation writes against concurrent creation (`2cb7ea1`)
- Drain accepted state saves before shutdown (`e483f9b`)
- Avoid false conformance logs for Gemini Chat SSE (`174377c`)

### CLI

- Redact paths in serialized config overrides (`8ce67d1`)
- Redact escaped private paths in dry runs (`88351e7`)
- Validate dispatch and metadata directly in Rust (`1112aec`)
- Remove the unused candidate quota math import (`39c57ab`)
- Reuse auth journal filename validation for writes (`c47507a`)
- Remove the unused report comparison declaration (`079c38f`)
- Finish Kiro re-import after updating the profile (`4069771`)
- Keep the profile ordering bound after report cleanup (`62ef4dc`)
- Keep the requested model through profile ranking (`f563fdf`)
- Serialize journal merges with profile removal (`dd08d84`)
- Validate Kiro model catalogs before export (`c36b52d`)
- Reject malformed mixed-case HTTP URLs (`b024625`)
- Preserve concurrent quota snapshots (`d61fb81`)
- Keep journal profile recovery read-only (`5dd702f`)
- Keep concurrent profile changes during launch (`f4e2af7`)

### Docs

- Remove retired Mojo ownership claims (`f3514e4`)
- Remove retired quota feature instructions (`6fa8f0e`)
- Describe Rust-owned runtime policy and label checks (`217194f`)
- Link retired authority schemas from the active reference (`341fc12`)
- Remove obsolete gateway configuration examples (`8c5b478`)
- Remove references to retired Gemini Live support (`669a07e`)
- Remove retired fuzz targets from the guide (`e36f06c`)
- Describe bounded proxy shutdown drain (`ebb0b89`)
- Remove stale current-tool references (`1f28114`)
- Remove retired harness and fold listener evidence into policy (`ec77f20`)
- Keep toolchain pins in the Dockerfile (`330e6f1`)
- Document the active CLI gateway and runtime policy (`932e0f8`)

### Deps

- Remove stale duplicate-version exceptions (`b75dd9c`)
- Update stable Rust dependencies (`01faabd`)
- Replace yanked sha2 release (`44c5219`)
- Integrate Dependabot Debian image update (#141) (`deffa49`)
- Integrate Dependabot uv image update (#140) (`cfa0812`)
- Integrate Dependabot Rust image update (#139) (`e3ac5bc`)
- Integrate Dependabot fuzz updates (#138) (`2bc5042`)
- Integrate Dependabot Cargo updates (#137) (`191a945`)
- Bump debian from `a72b443` to `8aa5a7b` (`9675af5`)
- Bump astral-sh/uv from 0.13.9 to 0.13.10 (`250700c`)
- Bump rust from `223cc32` to `e840680` (`1bac2f8`)
- Bump sha2 in /fuzz in the fuzz-cargo group (`1b8105f`)
- Bump the cargo group with 5 updates (`527ce8b`)

### Misc

- Escape newlines in joined chat input (`9a453bc`)
- Preserve valid repository names with oversized metadata (`cac6ad3`)
- Reject invalid persisted repository chunk lengths (`0c2790d`)
- Classify workflow errors and evidence directly in Rust (`f7217f6`)
- Scope remaining JSON bridge to its rich caller (`b55eddc`)
- Resolve the native OpenAI response module (`c41947b`)
- Scope measured log text to its remaining caller (`52fa07b`)
- Retain the throughput display result type (`a10f1ca`)
- Link provider error policy with provider-only feature (`e54420a`)
- Strip compact object prefix directly (`6a49e77`)
- Expose log policies with the rich feature (`99d69a2`)
- Keep panel tests after production items (`07cd9d8`)
- Validate the JSONL protocol with Serde (`fddaa01`)
- Simplify the reserved-cell width bound (`9985703`)
- Retain the broker continuity compilation unit (`ff6e1b0`)
- Persist stale binding compaction during repair (`026a085`)
- Cancel oversized response bodies (`cd8f3e8`)
- Replace Windows sidecars with active readers (`61a533a`)
- Replace sidecars from the current disk generation (`06c0d13`)
- Start request deadlines after serialization (`fbbdfa0`)
- Fence journal saves by the generation read (`1bb7e1a`)
- Retry only typed sidecar generation conflicts (`b4e8fb4`)
- Honor provider and listen selection (`70d6016`)
- Retain the earliest pending journal deadline (`95cc7c3`)
- Verify installed binaries before skipping updates (`7195790`)
- Track the Mojo source tree and archive input (`8428797`)
# Prodex 0.173.0

## New Features

- Qualify the official Codex CLI 0.173.0, including native Responses WebSocket
  rejection during uploads, shared MCP connections, and blocking synchronous
  `PreToolUse` hooks.
- Build standalone binaries and the container image with Rust. The native
  runtime, provider adapters, and Smart Context work without a separate compiler.

## Bug Fixes

- Redact private paths in quoted launch diagnostics, including Windows paths
  with escaped separators.
- Preserve the upstream quota signal when a complete SSE error follows a partial
  JSON frame, while honoring the post-commit no-rotation boundary.

## Changelog

- Preserve Smart Context scope IDs, static-context fingerprints, quota scoring,
  and continuation planning during the implementation change.
- Verify the checksum-pinned [Codex CLI 0.173.0](https://github.com/openai/codex/releases/tag/rust-v0.173.0)
  against 13 unchanged stable lifecycle schemas and 12 required RPC methods.
- Refresh the verified release references for RTK 1.3.0 and the optional Kiro CLI 3.8.1.

Full Changelog: [0.172.2...0.173.0](https://github.com/christiandoxa/prodex/compare/0.172.2...0.173.0)

## 0.172.2 - 2026-11-25

### CLI

- Add OpenCode Go sign-in and launch (`a2afec4`)

### Misc

- Include the Go model in the provider catalog (`1260268`)

## 0.172.1 - 2026-11-24

### Deps

- Refresh stable Rust dependency graph (`3076d5a`)

### Misc

- Align packaging with current CLI targets (`3e3c1cc`)
- Build strict Mojo images on stable dependencies (`da32122`)

## 0.172.0 - 2026-11-24

### Misc

- Qualify native 0.172 compatibility (`88f4cbf`)

## 0.171.3 - 2026-11-21

### Misc

- Support Codex goals on Ornith Responses (`fddb036`)

## 0.171.2 - 2026-11-21

### Misc

- Reuse Ornith compaction prefix (`77f207f`)

## 0.171.1 - 2026-11-20

### Misc

- Tolerate long-context inference prefill (`fc559d5`)

## 0.171.0 - 2026-11-20

### Claude

- Qualify RTK 1.2.1 and Playwright MCP 0.0.86 (`881bfba`)

### Misc

- Qualify Codex 0.171.0 and pass through remote exec (`30cd378`)

## 0.170.0 - 2026-11-18

### Runtime

- Preserve native HTTP fallback for oversized WebSocket requests (`9defc62`)

### Misc

- Qualify Codex 0.170.0 source and lifecycle contracts (`c887792`)

## 0.169.2 - 2026-11-18

### Deps

- Replace unmaintained Chrono with a Jiff host time boundary (`cc1a6fa`)

### Misc

- Preserve persisted calendar display and timestamp contracts (`44c3391`)
- Qualify Codex 0.169.1 provider and model contracts (`e9b9fa2`)
- Add GPT-6.2 Astra and Sol without overriding native defaults (`f7437e7`)
- Repair external home rollout indexes before launch (`f60da6b`)

## 0.169.1 - 2026-11-16

### Runtime

- Isolate reusable brokers by outbound transport identity (`690d7eb`)
- Honor native proxy transports and custom certificate trust (`fcd85ad`)

### Docs

- Scope SOCKS qualification to owned transport (`c31b316`)
- Distinguish native account discovery from inference transport (`8d2d561`)
- Describe proxy resume and untrusted goal compatibility (`0a6dccc`)

### Deps

- Integrate reviewed Dependabot update #132 (`39a10cd`)
- Integrate reviewed Dependabot update #131 (`800b5f0`)
- Integrate reviewed Dependabot update #130 (`a5ca658`)
- Integrate reviewed Dependabot update #129 (`c0b1558`)
- Bump rust from `9181b56` to `e6f2cff` (`cef1cf5`)
- Bump uuid in /fuzz in the fuzz-cargo group (`45b9943`)
- Bump the cargo group with 5 updates (`2a10970`)

### Misc

- Qualify 0.0.21 and isolate ambient endpoint settings (`5d8797a`)
- Keep external overlay goals and session indexes persistent (`4ad5fc2`)
- Preserve untrusted goal context without replaying stale history (`dc938e4`)

## 0.169.0 - 2026-11-13

### Runtime

- Preserve bounded native websocket frames upstream (`c9a7926`)

### Misc

- Retain cold-cache bootstrap with cache-first Playwright (`df2fa86`)
- Keep Playwright startup independent of npm registry (`28c454d`)
