# Changelog

Generated from conventional commits. Run `npm run changelog` to refresh.

## 0.179.1 - 2026-12-18

### Runtime

- Refresh provider limits for resumed sessions and sub-agents (`05ff4dd`)

### Misc

- Retry transient model discovery and report context limits (`6ea976b`)
# Prodex 0.179.1

## New Features

- Check the selected model's context window for each main agent and sub-agent
  at launch. Local endpoints and supported API-key providers can supply
  updated limits. Managed Copilot and Kiro profiles use their model catalogs.
- Show the detected context window and auto-compaction threshold for `--url`.

## Bug Fixes

- Refresh limits on resume even when the model comes from the saved session.
  A session started with a manual window can follow a larger or smaller
  server window the next time it starts without manual limits.
- Give slower model servers up to 10 seconds to connect and 15 seconds per
  request. Retry a transient metadata lookup failure once.
- Warn when Prodex falls back to a 16,384-token context window and a
  14,000-token auto-compaction threshold.

## Changelog

- Keep explicit limits and offline dry runs unchanged. A local model that reports
  1,048,576 tokens still gets a 900,000-token auto-compaction threshold.

Full Changelog: [0.179.0...0.179.1](https://github.com/christiandoxa/prodex/compare/0.179.0...0.179.1)

## 0.179.0 - 2026-12-18

### Deps

- Qualify Playwright MCP 0.0.88 and Kiro CLI 3.12.0 (`2b9d4b6`)

## 0.178.2 - 2026-12-17

### Deps

- Refresh stable Rust workspace and fuzz dependencies (`070b2e9`)
- Bump rust from `a3bc561` to `df62ac7` (#145) (`b964628`)
- Bump getrandom from 0.4.3 to 0.4.4 in /fuzz in the fuzz-cargo group (#144) (`3cf6eb8`)

### Misc

- Discover context and compaction limits for the selected model (`e89a3bb`)
- Adapt Codex reasoning and tool history for NInfer resume (`4b9a705`)
- Use NInfer function tools for Qwen4 Unbound Encode 2bit (`4a5625a`)

## 0.178.0 - 2026-12-16

- No grouped changes.

## 0.177.4 - 2026-12-14

### Misc

- Qualify Ponytail 5.4.0 and retain historical pins (`9a9df29`)

## 0.177.3 - 2026-12-12

### Docs

- Refresh capability matrix for GPT-6.3 (`8a2ef67`)

### Misc

- Qualify Codex 0.177.3 and GPT-6.3 Astra (`d79bbb7`)
- Qualify 0.0.23 and keep managed relay headless (`7aa0cde`)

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
