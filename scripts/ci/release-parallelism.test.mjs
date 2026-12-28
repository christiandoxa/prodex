import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import test from "node:test";
import { validateReleaseContainerPublication, validateReleaseMalwareGate } from "./supply-chain-guard.mjs";

const workflow = readFileSync(".github/workflows/standalone-release.yml", "utf8");
const targetWorkflow = readFileSync(".github/workflows/release-target.yml", "utf8");
const scanner = readFileSync("scripts/ci/scan-release-assets.sh", "utf8");
const jobs = new Map([...workflow.matchAll(/^  ([a-z][a-z0-9-]*):\n([\s\S]*?)(?=^  [a-z][a-z0-9-]*:|$(?![\s\S]))/gm)]
  .filter(([, name, body]) => (body.includes("    runs-on:") || body.includes("    uses:")))
  .map(([, name, body]) => [name, body]));

function needs(name) {
  const body = jobs.get(name);
  assert.ok(body, `missing job ${name}`);
  const value = body.match(/^    needs:([^\n]*)(?:\n((?:      - [^\n]*\n)*))?/m);
  if (!value) return [];
  return value[1].trim().replace(/[\[\]]/g, "").split(/,\s*/).filter(Boolean)
    .concat([...(value[2] ?? "").matchAll(/- ([a-z0-9-]+)/g)].map((match) => match[1]));
}

function ancestors(name, visiting = new Set()) {
  assert.ok(!visiting.has(name), `dependency cycle at ${name}`);
  const next = new Set(visiting).add(name);
  return new Set(needs(name).flatMap((dependency) => [dependency, ...ancestors(dependency, next)]));
}

test("manual release workflow defaults to nonpublishing verification", () => {
  assert.match(workflow, /      publish:\n[\s\S]*?default: false\n\s+type: boolean/);
  assert.match(workflow, /^run-name:.*inputs\.publish.*publish.*verify/m);
  for (const [name, body] of jobs) {
    if (/contents: write|attestations: write|id-token: write/.test(body)) {
      assert.match(body, /    if: \$\{\{ inputs\.publish \}\}/, `${name} has unguarded write permissions`);
    }
  }
  assert.match(jobs.get("publish-github-release"), /RELEASE_PUBLISH: \$\{\{ inputs\.publish \}\}/);
  assert.match(jobs.get("publish-github-release"), /test "\$\{RELEASE_PUBLISH\}" = true/);
});

test("read-only binaries, smoke and SBOM overlap full CI without losing source checks", () => {
  for (const name of ["build", "validate-release-assets"]) {
    const dependencies = ancestors(name);
    assert.ok(dependencies.has("release-preflight"), `${name} needs validated immutable source`);
    assert.ok(!dependencies.has("verify-ci"), `${name} must not idle behind full CI`);
    assert.doesNotMatch(jobs.get(name), /contents: write|attestations: write|id-token: write/);
  }
  assert.ok(needs("verify-ci").includes("release-preflight"));
  assert.match(jobs.get("verify-ci"), /Wait for CI success/);
  assert.match(jobs.get("release-preflight"), /exact dispatched main commit/);
  assert.match(jobs.get("release-preflight"), /Verify pinned Kiro CLI release/);
});

test("every publishing side effect waits for successful exact-source CI and asset validation", () => {
  for (const name of ["attest-binaries", "sync-release-docs", "publish-github-release"]) {
    const dependencies = ancestors(name);
    assert.ok(dependencies.has("verify-ci"), `${name} missing CI gate`);
    assert.ok(dependencies.has("validate-release-assets"), `${name} missing artifact verification`);
  }
  const publish = jobs.get("publish-github-release");
  assert.ok(ancestors("publish-github-release").has("attest-binaries"));
  assert.match(publish, /Verify release provenance/);
  assert.match(publish, /--source-digest "\$\{TARGET_SHA\}"/);
  assert.match(publish, /--source-ref refs\/heads\/main/);
  assert.match(publish, /--deny-self-hosted-runners/);
  assert.match(publish, /refusing to overwrite/);
  assert.match(jobs.get("validate-release-assets"), /sha256sum --check SHA256SUMS/);
  assert.match(jobs.get("validate-release-assets"), /Scan release assets for malware/);
  assert.match(jobs.get("antivirus-health"), /EICAR/);
  assert.match(jobs.get("release-preflight"), /Validate curated release notes/);
});

test("missing or incomplete release notes stop preflight before any target builds", {
  skip: process.platform === "win32",
}, (t) => {
  assert.ok(needs("build").includes("release-preflight"));
  const preflight = jobs.get("release-preflight");
  const step = preflight.split("      - name: Validate curated release notes before publishing\n")[1]
    ?.split("\n      - name:")[0];
  assert.match(step, /RELEASE_VERSION: \$\{\{ steps\.target\.outputs\.version \}\}/);
  const script = step.split("        run: |\n")[1].replace(/^          /gm, "");
  const cwd = mkdtempSync(join(tmpdir(), "prodex-notes-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true }));
  const notes = join(cwd, "docs/release-notes/0.2.0.md");
  mkdirSync(join(cwd, "docs/release-notes"), { recursive: true });
  const check = () => spawnSync("bash", ["-c", script], {
    cwd, env: { ...process.env, RELEASE_VERSION: "0.2.0" }, encoding: "utf8",
  });
  assert.equal(check().status, 1);
  const headings = ["## New Features", "## Bug Fixes", "## Changelog"];
  for (const missing of headings) {
    writeFileSync(notes, headings.filter((heading) => heading !== missing).join("\n"));
    const result = check();
    assert.equal(result.status, 1);
    assert.ok(result.stderr.includes(missing));
  }
  writeFileSync(notes, headings.join("\n"));
  assert.equal(check().status, 0);
});

test("verification verdict waits for every build and smoke gate, not skipped publishing jobs", () => {
  for (const name of ["release-preflight", "build", "validate-release-assets"]) {
    assert.ok(needs("verify-ci").includes(name), `verification verdict omits ${name}`);
  }
  assert.match(jobs.get("verify-ci"), /always\(\)/);
  assert.match(jobs.get("verify-ci"), /result == "success"/);
  assert.match(jobs.get("validate-release-assets"), /name: validated-release-assets/);
  for (const body of jobs.values()) {
    assert.doesNotMatch(body, /gh release (?:edit|upload)|git tag ["']|push origin.*refs\/tags/);
  }
});


test("supply-chain guard rejects missing publication gates and unscanned asset substitution", () => {
  assert.deepEqual(validateReleaseContainerPublication(workflow, targetWorkflow), []);
  assert.deepEqual(validateReleaseMalwareGate(workflow), []);
  for (const marker of [
    "    if: ${{ inputs.publish }}",
    "      - verify-ci",
    "      - validate-release-assets",
    "      - attest-binaries",
    '--source-digest "${TARGET_SHA}"',
    'test "${RELEASE_PUBLISH}" = true',
  ]) {
    const damaged = workflow.replace(jobs.get("publish-github-release"), jobs.get("publish-github-release").replace(marker, ""));
    assert.ok(validateReleaseContainerPublication(damaged, targetWorkflow).length > 0, `guard accepted removed ${marker}`);
  }
  for (const marker of ["- validate-release-assets", "name: validated-release-assets", "sha256sum --check SHA256SUMS"]) {
    const damaged = workflow.replace(jobs.get("publish-github-release"), jobs.get("publish-github-release").replace(marker, ""));
    assert.ok(validateReleaseMalwareGate(damaged).length > 0, `guard accepted unscanned publication: ${marker}`);
  }
  const damaged = workflow.replace("- name: Scan release assets for malware", "- name: Scan omitted");
  assert.ok(validateReleaseMalwareGate(damaged).length > 0);
  const writable = workflow.replace(jobs.get("validate-release-assets"), jobs.get("validate-release-assets").replace("contents: read", "contents: write"));
  assert.ok(validateReleaseContainerPublication(writable, targetWorkflow).length > 0, "preparation must not gain publication authority");
});


test("the same pinned antivirus engine is proven during compilation, before final assets can pass", () => {
  assert.ok(jobs.has("antivirus-health"), "early antivirus health proof missing");
  assert.deepEqual(needs("antivirus-health"), ["release-preflight"]);
  assert.ok(!ancestors("antivirus-health").has("build"));
  assert.ok(ancestors("validate-release-assets").has("antivirus-health"));
  assert.ok(needs("verify-ci").includes("antivirus-health"));
  assert.match(jobs.get("antivirus-health"), /bash scripts\/ci\/scan-release-assets\.sh scan-health/);
  assert.match(jobs.get("validate-release-assets"), /bash scripts\/ci\/scan-release-assets\.sh release-assets/);
  for (const name of ["antivirus-health", "validate-release-assets"]) {
    assert.doesNotMatch(jobs.get(name), /contents: write|id-token: write/);
  }
  assert.match(jobs.get("antivirus-health"), /EICAR/);
  assert.doesNotMatch(jobs.get("validate-release-assets"), /Prepare antivirus engine health check/);
  const noHealth=workflow.replace(jobs.get("validate-release-assets"),jobs.get("validate-release-assets").replace("      - antivirus-health\n", ""));
  assert.ok(validateReleaseMalwareGate(noHealth).length>0, "engine proof must gate clean assets");
  for (const marker of [
    "--entrypoint freshclam", "--fail-if-cvd-older-than=7", "--allmatch=yes",
    "--network none", "target=/scan,readonly", 'version="${PRODEX_RELEASE_SCAN_VERSION:-}"',
    "Win.Trojan.Virut-225 FOUND", 'checksum="$(sha256sum',
    "0.172.0:97a738a530dd51c0bd1ad2c1dfbaef8864a727f57a596ee850969b747a0f590c",
    "0.172.1:088d2186a231aecbef5481a756c16d07b049691f47dd251dc7e5da4e41e10aa6",
    'case "${version}:${checksum%% *}" in', 'exit "$scan_status"',
  ]) {
    assert.ok(validateReleaseMalwareGate(workflow, scanner.replace(marker, "")).length > 0,
      `guard accepted weakened scan: ${marker}`);
  }
});


test("reviewed Windows x64 executable is pinned to its source and checked before smoke tests", () => {
  const markers = [
    "- name: Build prodex",
    "matrix.target != 'x86_64-pc-windows-msvc' || (inputs.version != '0.171.3' && inputs.version != '0.172.0' && inputs.version != '0.172.1')",
    "- name: Verify source for reviewed Windows x64 executable",
    "matrix.target == 'x86_64-pc-windows-msvc' && (inputs.version == '0.171.3' || inputs.version == '0.172.0' || inputs.version == '0.172.1')",
    "reviewed_source=49a10b1041dcae8891e2f41c3958daa86c868479",
    "reviewed_run=44925191608",
    "reviewed_artifact=14715940083",
    "reviewed_source=5a5a93376dc6e3553516be6d772a73c541c91b5e",
    "reviewed_run=45316006417",
    "reviewed_artifact=14885229893",
    "/actions/jobs/138184836239",
    '.conclusion == "success"',
    "/actions/artifacts/14885229893",
    "sha256:f8f82989dd123b59edc3246d941a45a06cba6b1bc873697ef9543e043f8b8442",
    "reviewed_source=6a26c2e2653037759420f3aa9ce879da4b4e9781",
    "reviewed_run=45336605907",
    "reviewed_artifact=14894079263",
    "/actions/jobs/138250884531",
    '.run_id == 45336605907 and .head_sha == "6a26c2e2653037759420f3aa9ce879da4b4e9781" and .status == "completed" and .conclusion == "success"',
    "/actions/artifacts/14894079263",
    '.workflow_run.id == 45336605907 and .workflow_run.head_sha == "6a26c2e2653037759420f3aa9ce879da4b4e9781" and .workflow_run.head_branch == "main" and .name == "x86_64-pc-windows-msvc" and .expired == false and .digest == "sha256:3d7b09552d35bdf64956e6557c817429788a4cbaaad5d11025cc1c7b147e7827"',
    "--jq '.head_sha')\" = \"${reviewed_source}\"",
    'git fetch --no-tags --depth=1 origin "${reviewed_source}"',
    'git diff --exit-code "${reviewed_source}" HEAD -- .',
    'echo "run_id=${reviewed_run}" >> "${GITHUB_OUTPUT}"',
    'echo "artifact_id=${reviewed_artifact}" >> "${GITHUB_OUTPUT}"',
    "- name: Retrieve reviewed Windows x64 executable",
    "matrix.target == 'x86_64-pc-windows-msvc' && (inputs.version == '0.171.3' || inputs.version == '0.172.0' || inputs.version == '0.172.1')",
    "run-id: ${{ steps.reviewed_windows.outputs.run_id }}",
    "artifact-ids: ${{ steps.reviewed_windows.outputs.artifact_id }}",
    "digest-mismatch: error",
    "$sha -cne '65630e75517dde4bc94e35c042894885776eafc17e7b107ed369a27c099fdf73'",
    "$sha -cne '97a738a530dd51c0bd1ad2c1dfbaef8864a727f57a596ee850969b747a0f590c'",
    "$sha -cne '088d2186a231aecbef5481a756c16d07b049691f47dd251dc7e5da4e41e10aa6'",
    "PRODEX_WINDOWS_X64_BUILD_SHA256=$sha",
    "& $binary --version",
    "- name: Run clean runtime diagnostic smoke",
    "- name: Verify Linux GLIBC baseline",
    "- name: Reject Linux release RPATH and RUNPATH",
    "- name: Native smoke test",
    "- name: Prepare binary artifact",
    "${PRODEX_WINDOWS_X64_BUILD_SHA256:?missing pre-smoke hash}",
    "| sha256sum --check -",
    'cp "$binary"',
    "- name: Upload binary artifact",
  ];
  let previous = -1;
  for (const marker of markers) {
    const position = targetWorkflow.indexOf(marker, previous + 1);
    assert.ok(position > previous, `missing or out of order: ${marker}`);
    previous = position;
  }
  const sourceCheck = targetWorkflow.slice(
    targetWorkflow.indexOf("- name: Verify source for reviewed Windows x64 executable"),
    targetWorkflow.indexOf("- name: Retrieve reviewed Windows x64 executable"),
  );
  assert.match(sourceCheck, /set -euo pipefail/);
  assert.doesNotMatch(sourceCheck, /continue-on-error|\|\|\s*(?:true|:)|set \+e/);
  const exclusions = [...sourceCheck.matchAll(/':\(exclude\)([^']+)'/g)].map((match) => match[1]);
  assert.deepEqual(exclusions.sort(), [
    ".github/workflows/release-target.yml",
    "docs/supply-chain.md",
    "scripts/ci/release-parallelism.test.mjs",
    "scripts/ci/scan-release-assets.sh",
    "scripts/ci/supply-chain-guard.mjs",
    "scripts/ci/scan-release-assets.test.mjs",
    "docs/release-notes/0.172.0.md",
    "docs/release-notes/0.172.1.md",
    "CHANGELOG.md",
  ].sort(), "reviewed reuse must not exclude production code, manifests, lockfiles or compiler pins");
});

test("one read-only artifact consumer generates mandatory SBOM before validating scanned assets", () => {
  assert.ok(!jobs.has("prepare-release"));
  const validation = jobs.get("validate-release-assets");
  assert.equal((workflow.match(/- name: Download built binaries/g) ?? []).length, 1);
  assert.doesNotMatch(workflow, /- name: (?:Upload|Download) release SBOM/);
  assert.ok(needs("validate-release-assets").includes("build"));
  for (const marker of ["- name: Generate release SBOM", "dir:/source -o spdx-json > release-sbom.spdx.json",
    "codex-purity-guard.mjs sbom-input", "codex-purity-guard.mjs release-sbom.spdx.json",
    "cp release-sbom.spdx.json release-assets/release-sbom.spdx.json"]) {
    const damaged = workflow.replace(validation, validation.replace(marker, "removed"));
    assert.ok(validateReleaseContainerPublication(damaged, targetWorkflow).length > 0, marker);
  }
  for (const control of ["if: false", "continue-on-error: true"]) {
    const damaged = workflow.replace("- name: Generate release SBOM\n", `- name: Generate release SBOM\n        ${control}\n`);
    assert.ok(validateReleaseContainerPublication(damaged, targetWorkflow).length > 0, control);
  }
});
