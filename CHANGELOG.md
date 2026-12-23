# Changelog

Generated from conventional commits. Run `npm run changelog` to refresh.

## 0.180.0 - 2026-12-23

### Deps

- Qualify Kiro CLI 3.14.0 for release builds (`fe368fe`)

### Misc

- Qualify Codex 0.180.0 and refresh lifecycle schemas (`8a1d5c4`)
- Select function tools for NInfer models by server metadata (`77d24ab`)
# Prodex 0.180.0

Prodex now supports [Codex 0.180.0](https://github.com/openai/codex/releases/tag/rust-v0.180.0).
Native Codex includes pending user text when deciding whether to compact before a turn.

## New Features

- Detect NInfer from the selected model's metadata, including custom model IDs.
- Track Codex tool output kinds, message file environments and explicit reasoning
  summary settings when resuming a local exec session.

## Bug Fixes

- Keep shell and function tools available on NInfer without advertising unsupported
  freeform patches or tool search. Explicit context limits still work.
- Check that Bedrock replays commentary annotations and Vertex uses the current
  incremental tool setting.

## Changelog

- Refresh eight of the 13 stable lifecycle schemas and check all 12 required RPC methods.
- Update the pinned SonarQube Scan Action to v9.0.0 with Dependabot #146.
- Verify Kiro CLI 3.14.0 during release builds.

Full Changelog: [0.179.1...0.180.0](https://github.com/christiandoxa/prodex/compare/0.179.1...0.180.0)

## 0.179.1 - 2026-12-18

### Runtime

- Refresh provider limits for resumed sessions and sub-agents (`05ff4dd`)

### Deps

- Qualify Kiro CLI 3.12.1 (`9c42e92`)

### Misc

- Retry transient model discovery and report context limits (`6ea976b`)

## 0.179.0 - 2026-12-18

### Deps

- Qualify Playwright MCP 0.0.88 and Kiro CLI 3.12.0 (`2b9d4b6`)

## 0.178.2 - 2026-12-17

### Misc

- Discover context and compaction limits for the selected model (`e89a3bb`)

## 0.178.1 - 2026-12-17

### Deps

- Refresh stable Rust workspace and fuzz dependencies (`070b2e9`)
- Bump rust from `a3bc561` to `df62ac7` (#145) (`b964628`)
- Bump getrandom from 0.4.3 to 0.4.4 in /fuzz in the fuzz-cargo group (#144) (`3cf6eb8`)

### Misc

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
