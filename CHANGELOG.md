# Changelog

Generated from conventional commits. Run `npm run changelog` to refresh.

## 0.180.1 - 2026-12-23

### Misc

- Distinguish past goals from current requests after compaction (`bc33fe1`)
# Prodex 0.180.1

This patch improves topic changes after a `/goal` in local Codex sessions.

## New Features

- Local `--url` sessions now label earlier messages that Codex restores before
  the workspace instructions during context compaction. No new flags are needed.

## Bug Fixes

- A completed objective could look like a fresh request when Codex kept the
  objective but omitted its completion record. Prodex marks that earlier
  context for reference while keeping the latest request and new goals intact.

## Changelog

- Added regression coverage for Mistral and Qwen4 requests, including tool
  results, new goals and conversations without a compaction boundary.
- Retained the existing session format, context limits and Codex 0.180.0 support.

Full Changelog: [0.180.0...0.180.1](https://github.com/christiandoxa/prodex/compare/0.180.0...0.180.1)

## 0.180.0 - 2026-12-23

### Deps

- Qualify Kiro CLI 3.14.0 for release builds (`fe368fe`)

### Misc

- Qualify Codex 0.180.0 and refresh lifecycle schemas (`8a1d5c4`)
- Select function tools for NInfer models by server metadata (`77d24ab`)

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
