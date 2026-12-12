# Changelog

Generated from conventional commits. Run `npm run changelog` to refresh.

## 0.177.3 - 2026-12-12

### Docs

- Refresh capability matrix for GPT-6.3 (`8a2ef67`)

### Misc

- Qualify Codex 0.177.3 and GPT-6.3 Astra (`d79bbb7`)
- Qualify 0.0.23 and keep managed relay headless (`7aa0cde`)
# Prodex 0.177.3

Qualify [Codex 0.177.3](https://github.com/openai/codex/releases/tag/rust-v0.177.3)
and add GPT-6.3 Astra to the canonical OpenAI model catalog.

## New Features

- Add `gpt-6.3-astra` as the first model in the offline OpenAI picker, with
  text, image, and audio-input metadata. Audio understanding uses Responses.
- Record the verified API context and output limits and the native Codex
  reasoning defaults. Account-discovered catalogs remain authoritative for
  availability and supported reasoning levels.

## Bug Fixes

- Resolve GPT-6.3 Astra to its conservative 272,000-token native context default
  in Smart Context accounting.
- Qualify Codex's provider capability filtering for Bedrock and Vertex AI,
  including Persistent reasoning, audio input, and Vertex Fast mode.
- Keep the managed tunnel helper headless when its parent environment contains
  tunnel-client UI activation settings.

## Compatibility and Upgrade

The [official GPT-6.3 Astra API metadata](https://developers.openai.com/api/docs/models/gpt-6.3-astra)
specifies a 1,050,000-token context window and 128,000 output tokens. The
[pinned native Codex catalog](https://github.com/openai/codex/blob/58a34cdec07973026e933ce8ee6d436df11d22b9/codex-rs/models-manager/models.json)
starts at 272,000 context tokens and allows an opt-in maximum of 872,000.
Explicit launch settings retain precedence over Prodex's fallback accounting.

Persistent mode remains owned by native Codex, including its request
normalization and provider restrictions. Existing exact model IDs, established
`astra` and `sol` aliases, saved sessions, and account catalog boundaries are
preserved. Pricing fields remain unset because the flat catalog cannot represent
context-length, cache, and processing-tier rates faithfully.

## Changelog

- Record exact Codex source and native-binary provenance and verify stable and
  experimental app-server lifecycle schemas.
- Extend model-selection, account-boundary, native-context, and upstream
  capability regression coverage.
- Qualify [tunnel-client 0.0.23](https://github.com/openai/tunnel-client/releases/tag/v0.0.23)
  and update the latest-stable reference while retaining the existing minimum
  supported version.
- Synchronize Cargo, npm, lockfile, and documentation metadata for Prodex 0.177.3.

Full Changelog: [0.177.1...0.177.3](https://github.com/christiandoxa/prodex/compare/0.177.1...0.177.3)

## 0.177.1 - 2026-12-11

- No grouped changes.

## 0.177.0 - 2026-12-11

- No grouped changes.

## 0.176.0 - 2026-12-11

### Docs

- Document the 0.175.1 release (`94e2dad`)

### Deps

- Qualify Codex 0.177.0, Kiro 3.10.2 and Playwright 0.0.87 (`e9434ac`)
- Qualify Codebase Memory MCP 0.13.0 and Kiro CLI 3.10.1 (`4c17207`)

### Misc

- Qualify Codex 0.176.0 and refresh release notes (`c248bd9`)
- Use extracted document text to answer (`2fbe579`)
- Discover image input and guide document reads (`40276fd`)

## 0.175.0 - 2026-12-09

### Docs

- Complete the Prodex 0.175.0 release notes (`c309679`)

### Deps

- Replace yanked Serde with 1.0.230 (`c53d404`)

### Misc

- Qualify 0.175.0 and preserve Cloud exec JSON (`206ba1b`)

## 0.174.2 - 2026-12-08

### Runtime

- Normalize goal context before provider translation (`1d6594d`)

### CLI

- Reject copies into their source directory (`e883744`)

### Claude

- Reject paths that cannot be represented in configuration (`8dda212`)

### Deps

- Update serde_json for RustSec advisories (`c1fad48`)

### Misc

- Preserve goal context on native Responses (`d5ebcfb`)
- Show live OpenAI diagnostics in a terminal dashboard (`4cfcd1a`)
- Keep combining marks with wrapped text (`7cc33c6`)
- Enforce per-result detector limits (`08ab1a7`)
- Reject zero TTY dimensions (`981eb5a`)

## 0.174.1 - 2026-12-06

### Runtime

- Skip fresh candidates with exhausted weekly quota (`daa9ead`)
- Use the shared backoff sort key in selection (`9e6dc80`)
- Clean up owned proxy test state after shutdown (`c16bceb`)
- Filter recovery candidates by runtime support (`c4f05a0`)
- Bound SSE observation buffers (`33be3b8`)
- Forward provider SSE bytes without waiting for full lines (`894949a`)

### CLI

- Honor forwarded Codex short profile arguments (`7b14d38`)
- Fetch the configured alias selected for the report (`8c143cf`)
- Plan watch scrolling without rendering every page (`e8b466f`)
- Recognize app-server after legacy profile options (`f9f4a62`)
- Borrow unchanged watch snapshots during redraw (`dfb0fca`)
- Keep failed profiles in provider-filtered views (`96588ac`)
- Skip legacy profile values when detecting remote exec (`23cacad`)
- Enforce import limits before preparing the batch (`7bd999b`)
- Show Antigravity profiles in live views (`c7204f9`)
- Preserve exact saved session workspace paths (`3b24186`)
- Validate local and DeepSeek quota endpoints (`fda1adb`)
- Bound thread index frames while reading (`962b34d`)
- Reject destination symlinks during Codex home copies (`30c7f51`)
- Strip terminal controls from auth labels (`ebf585b`)
- Respect Codex argument boundaries and clean failed relaunches (`01c8d49`)

### Claude

- Drain final replies and size frame buffers from received data (`43d4218`)

### Misc

- Select compatible tools for NInfer Qwen4 (`8a7dbbf`)
- Handle non-object records during report and repair (`b51a98a`)
- Keep repaired rollouts within the read limit (`05f60d6`)
- Register shutdown signals before spawning a child (`b8fec02`)
- Skip oversized attachments and keep scan boundaries (`2e2fbe4`)
- Bound attachment rewrites and reuse unchanged text (`67d696f`)
- Pass through oversized unverified rewrites (`d19b3ff`)
- Stop credential lookup after the first success (`263ddb4`)
- Report incomplete diagnostic indexes at scan limits (`e68b241`)
- Preserve UTF-8 after stray terminal escapes (`3e8e713`)
- Preserve size errors at UTF-8 scan boundaries (`50a00ca`)
- Honor absolute cwd without resolving the process cwd (`3802323`)
- Enforce decoded scan limit before reading (`88c8804`)
- Bound pointer reads and reuse atomic pointer writes (`231a485`)
- Serialize refresh result cleanup with lease ownership (`a4c4f30`)
- Share refresh worker and recover after loader panic (`4e0368f`)
- Bound the output drain after child exit (`e1e0211`)
- Preserve exact rehydration beyond the signal scan limit (`9cb575b`)
- Redact complete output lines before capture (`40c195a`)
- Cancel active runs when their owner shuts down (`c0a37a3`)
- Reject special files before taking audit locks (`5e8a9c0`)
- Wake workers reliably on last handle drop (`65c4ba7`)

## 0.174.0 - 2026-12-04

### Deps

- Refresh stable Rust dependencies and cargo-deny (`48243aa`)

### Misc

- Launch and resume native Cloud chats (`d6086b2`)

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
