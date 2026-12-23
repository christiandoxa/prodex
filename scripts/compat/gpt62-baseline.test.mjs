import assert from "node:assert/strict";
import { readFileSync, mkdtempSync, writeFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";
import test from "node:test";

const root = fileURLToPath(new URL("../../", import.meta.url));
const baseline = JSON.parse(readFileSync(join(root, "scripts/compat/upstream-baseline.json"), "utf8"));

for (const [id, needle] of [
  ["responses.internal-metadata-stripping", "responses_metadata.client_metadata(&self.state.originator, include_internal)"],
  ["runtime.websocket-auth-owner", "if self.turn_state.owner != auth_owner || stale_owner {"],
  ["tools.namespace-gate-removal", ".allows(&ToolName::plain(TOOL_SEARCH_TOOL_NAME))"],
  ["model-provider.gcp-native", "let mut model_catalog = config_model_catalog.unwrap_or_else(|| {"],
  ["runtime.websocket-auth-owner", "(std::mem::take(&mut state.cached), state.generation)"],
  ["exec.resume-saved-settings", "let mut roots = response"],
  ["tui.resume-saved-permissions", "workspace_roots: overrides.workspace_roots.is_some()"],
  [
    "turn-input.explicit-access-program",
    "cyber_access_program::for_provider(&turn_context.config, options.cyber_access_program);",
  ],
  ["models.gpt63-native-contract", '"slug": "gpt-6.3-astra"'],
  [
    "model-provider.persistent-effort-normalization",
    ".retain(|level| level.effort != ReasoningEffort::Persistent);",
  ],
  [
    "bedrock.gpt63-catalog-capabilities",
    ".retain(|modality| *modality != InputModality::Audio);",
  ],
  ["bedrock.gpt63-runtime-routing", "| AMAZON_BEDROCK_GPT_6_3_ASTRA_MODEL_ID"],
  [
    "gcp.gpt63-catalog-capabilities",
    "model.service_tiers.retain(|tier| !is_fast(&tier.id));",
  ],
  ["models.gpt62-native-contract", '"slug": "gpt-6.2-sol"'],
  ["exec.resume-saved-settings", "override_saved_summary: conversation.reasoning_summary.is_some(),"],
  ["responses.output-item-identity", "if item.id().is_none_or(|id| id.is_empty()) {"],
  ["bedrock.mantle-commentary-replay", "assert_eq!(input[progress][\"content\"], expected_content);"],
  ["apps.configured-reviewer-order", ".or_else(|| apps.default.as_ref()?.approvals_reviewer)"],
  ["features.incremental-tools-independent-gates", "id: Feature::IncrementalExecTools,\n        audience: Audience::General,\n        key: \"incremental_exec_tools\",\n        stage: Stage::Stable,\n        default_enabled: true,"],
  ["context.incremental-tools-provider-boundary", "GCP_PROVIDER_ID => Some(Feature::IncrementalTools)"],
  ["compact.pending-user-text", "CompactionFallback::BeforeInput(pending_tokens)"],
]) {
  test(`upstream guard rejects a missing ${id} contract marker ${needle}`, () => {
    const directory = mkdtempSync(join(tmpdir(), "prodex-model-contract-"));
    try {
      const mutated = structuredClone(baseline);
      const check = mutated.codex.compatibility.semantic_checks.find((entry) => entry.id === id);
      assert.ok(check?.file_contains_all.includes(needle));
      check.file_contains_all = check.file_contains_all.filter((value) => value !== needle);
      const path = join(directory, "baseline.json");
      writeFileSync(path, JSON.stringify(mutated));
      const result = spawnSync(process.execPath, ["scripts/compat/check-upstream-baseline.mjs", "--baseline", path], { cwd: root, encoding: "utf8" });
      assert.equal(result.status, 1, result.stdout + result.stderr);
      assert.match(result.stdout + result.stderr, new RegExp(id.replaceAll(".", "\\.")));
    } finally {
      rmSync(directory, { recursive: true, force: true });
    }
  });
}
