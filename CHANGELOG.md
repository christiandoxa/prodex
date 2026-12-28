# Changelog

Generated from conventional commits. Run `npm run changelog` to refresh.

## 0.180.2 - 2026-12-28

### Runtime

- Preserve proxy settings, exclude redacted sessions and refresh resume on SIGCONT (`854760b`)

### CLI

- Preserve the selected Prodex profile and workspace across terminal restores (`050cae4`)

### Deps

- Refresh stable workspace and fuzz dependencies (`3495d0c`)
- Merge Rust builder image update (#150) (`630278e`)
- Merge Debian runtime image update (#149) (`3db9f43`)
- Merge fuzz lockfile updates (#148) (`6b94944`)
- Bump rust from `df62ac7` to `d8efef4` (`c8a8a9b`)
- Bump debian from `8aa5a7b` to `faa19aa` (`2be3bff`)
- Bump the fuzz-cargo group in /fuzz with 2 updates (`05998d7`)

### Misc

- Clean up expired session markers for exited processes (`dc99266`)
- Reset saved full access on automatic Codex resume (`f5c17e5`)
- Merge OSC 7577 session restore (#147) (`97f70be`)
- Report interactive Prodex sessions to OSC 7577 terminals (`03b4695`)
# Prodex 0.180.2

Rex and kept Herdr Core terminals can reopen a local Codex conversation after
a disconnect. Launch `prodex` or `prodex s` as usual.

## New Features

- Terminals that support OSC 7577 receive a resume command with the selected
  profile, working directory and proxy settings. Switching conversations updates
  the command. Quitting normally or pressing Ctrl+C clears it.
- Prodex excludes remote sessions, custom upstream URLs, explicit provider API
  keys and sessions protected by Presidio redaction from automatic restore.

## Bug Fixes

- After a Super or full-access launch, automatic restore uses `prodex run`
  with on-request approvals and a workspace-write sandbox. Use `prodex s <id>`
  to reopen the conversation in Super explicitly.
- Housekeeping removes stale session markers once the owner has exited and
  the files are more than a day old.

## Changelog

- Thanks to @TwistingTwists for contributing terminal restore in
  [#147](https://github.com/christiandoxa/prodex/pull/147).
- Updated Rust dependencies, container images and build tools, including
  Dependabot changes from #148, #149 and #150.
- Moved release note validation ahead of platform builds and removed redundant
  npm installations from CI.

Full Changelog: [0.180.1...0.180.2](https://github.com/christiandoxa/prodex/compare/0.180.1...0.180.2)

## 0.180.1 - 2026-12-23

### Misc

- Distinguish past goals from current requests after compaction (`bc33fe1`)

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
