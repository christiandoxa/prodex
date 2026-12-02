import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs/promises";
import { readFileSync } from "node:fs";
import os from "node:os";
import path from "node:path";
import test from "node:test";

const script = "scripts/ci/release-artifact-smoke.mjs";

test("artifact smoke requires an explicit artifact and release version", () => {
  const help = spawnSync(process.execPath, [script, "--help"], {
    cwd: process.cwd(),
    encoding: "utf8",
  });
  assert.equal(help.status, 0, help.stderr);
  assert.match(help.stdout, /--binary PATH/);
  assert.match(help.stdout, /--version VERSION/);

  const missing = spawnSync(process.execPath, [script], {
    cwd: process.cwd(),
    encoding: "utf8",
  });
  assert.notEqual(missing.status, 0);
  assert.match(missing.stderr, /--binary and --version are required/);
});

test("standalone release retains downloaded artifact smoke before combined SBOM and asset validation", () => {
  const source = readFileSync(script, "utf8");
  const workflow = readFileSync(".github/workflows/standalone-release.yml", "utf8");
  const target = readFileSync(".github/workflows/release-target.yml", "utf8");
  const smoke = target.match(/      - name: Download official Linux artifact\n([\s\S]*)/u)?.[1];
  const prepare = workflow.match(/\n  validate-release-assets:\n([\s\S]*?)\n  attest-binaries:/u)?.[1];

  assert.ok(smoke, "downloaded artifact smoke steps missing");
  assert.ok(prepare, "release preparation job missing");
  assert.doesNotMatch(target, /\n  artifact-smoke:/);
  assert.ok(target.indexOf("Upload binary artifact") < target.indexOf("Download official Linux artifact"));
  assert.match(smoke, /matrix.target/);
  assert.match(smoke, /name: x86_64-unknown-linux-gnu/);
  assert.match(smoke, /binary="artifact\/prodex"/u);
  assert.match(smoke, /node scripts\/ci\/release-artifact-smoke\.mjs \\\n\s+--binary/u);
  assert.doesNotMatch(prepare, /- artifact-smoke/);
  const validation = workflow.match(/\n  validate-release-assets:\n([\s\S]*?)\n  attest-binaries:/u)?.[1];
  assert.match(prepare, /- build/);
  assert.match(validation, /- build/);
  assert.doesNotMatch(workflow, /\n  prepare-release:\n/);
  assert.doesNotMatch(smoke, /cargo\s+(run|build)/u);
  assert.doesNotMatch(smoke, /Build patched Codex runtime|release-assets\/codex|codex_binary/iu);
  assert.doesNotMatch(workflow, /Build patched Codex runtime|codex_binary|release-assets\/codex/u);
  assert.match(workflow, /-iname '\*codex\*'/u);
  assert.match(smoke, /codex-purity-guard\.mjs package-lock\.json install\.sh install\.ps1 artifact/u);
  assert.match(smoke, /npm-package-smoke\.mjs --binary-dir artifact/u);
  assert.doesNotMatch(source, /target\/(?:debug|release)/u);
  assert.match(source, /fake-codex-rpc\.py/u);
  assert.match(source, /method == "hooks\/list"/u);
  assert.match(source, /method == "config\/batchWrite"/u);
  assert.match(source, /trustStatus.*trusted.*untrusted/u);
});

test("artifact smoke follows current prodex log contracts", () => {
  const source = readFileSync(script, "utf8");
  assert.match(source, /\["log", "stream", "--json"\]/u);
  assert.match(source, /\["log", "last", "--json"\]/u);
  assert.match(source, /PRODEX_RUNTIME_LOG_FORMAT: "json"/u);
  assert.doesNotMatch(source, /readUsageFromLogLast|Prodex Log/u);
});

test("release manifest, checksums, and SBOM accept Prodex assets only", () => {
  const renderer = readFileSync("scripts/release/render-release-manifest.mjs", "utf8");
  const workflow = readFileSync(".github/workflows/standalone-release.yml", "utf8");
  const prepare = workflow.match(/\n  validate-release-assets:\n([\s\S]*?)\n  attest-binaries:/u)?.[1];
  const release = workflow.match(/\n  validate-release-assets:\n([\s\S]*?)\n  attest-binaries:/u)?.[1];

  assert.ok(prepare, "release preparation job missing");
  assert.ok(release, "release publication job missing");
  assert.match(renderer, /\^prodex-\[A-Za-z0-9\._-\]\+/u);
  assert.match(renderer, /codex/iu);
  assert.match(prepare, /find artifacts .* -name 'prodex' .* -name 'prodex\.exe'/u);
  assert.match(prepare, /sbom-input:\/source:ro/u);
  assert.match(prepare, /codex-purity-guard\.mjs sbom-input/u);
  assert.match(prepare, /codex-purity-guard\.mjs release-sbom\.spdx\.json/u);
  assert.match(release, /find artifacts .* -name 'prodex' .* -name 'prodex\.exe'/u);
  assert.match(release, /sha256sum install\.sh install\.ps1 release-manifest\.tsv release-manifest\.json prodex-\* release-sbom\.spdx\.json/u);
  assert.match(release, /release assets must not contain Codex executables or bundles/u);
  assert.match(release, /codex-purity-guard\.mjs release-assets/u);
});

test("release stages immutable binary artifacts and waits before public version mutations", () => {
  const workflow = readFileSync(".github/workflows/standalone-release.yml", "utf8");
  const publish = workflow.match(/\n  publish-github-release:\n([\s\S]*)$/u)?.[1];

  assert.ok(publish, "release publication job missing");
  assert.match(workflow, /publish_at:/u);
  assert.doesNotMatch(workflow, /\n  publish-container:/u);
  assert.doesNotMatch(
    publish,
    /needs\.publish-container|kubernetes-manifest|Publish the verified container version tag/u,
  );
  assert.doesNotMatch(
    publish,
    /docker buildx imagetools create|ghcr\.io\/christiandoxa\/prodex/u,
  );
  assert.match(publish, /--checkpoint P --release-sha/u);
  assert.match(publish, /refusing to overwrite it/u);
  assert.doesNotMatch(publish, /--clobber|gh release edit/u);
  assert.ok(
    publish.indexOf("Wait for the absolute publication target") <
      publish.indexOf("- name: Publish GitHub release"),
  );
  assert.match(publish, /gh release create "\$\{tag\}"[\s\S]*?--target "\$\{TARGET_SHA\}"/u);
  assert.doesNotMatch(publish, /push origin "refs\/tags\//u);
});

test("release manifest renderer rejects Codex executable names", async (t) => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "prodex-release-manifest-test-"));
  t.after(() => fs.rm(root, { recursive: true, force: true }));
  const input = path.join(root, "matrix.tsv");
  await fs.writeFile(
    input,
    "x86_64-unknown-linux-gnu\tcodex-x86_64-unknown-linux-gnu\trust\tGLIBC_2.23\n",
  );
  const result = spawnSync(
    process.execPath,
    [
      "scripts/release/render-release-manifest.mjs",
      "--version",
      "0.426.1",
      "--commit",
      "0".repeat(40),
      "--input",
      input,
      "--output-tsv",
      path.join(root, "release-manifest.tsv"),
      "--output-json",
      path.join(root, "release-manifest.json"),
    ],
    { cwd: process.cwd(), encoding: "utf8" },
  );
  assert.notEqual(result.status, 0);
  assert.match(result.stderr, /invalid target or asset/iu);
});

test("release manifest schema 2 records the Rust implementation without compiler metadata", async (t) => {
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "prodex-release-manifest-rust-test-"));
  t.after(() => fs.rm(root, { recursive: true, force: true }));
  const input = path.join(root, "matrix.tsv");
  const outputTsv = path.join(root, "release-manifest.tsv");
  const outputJson = path.join(root, "release-manifest.json");
  await fs.writeFile(input, "x86_64-unknown-linux-gnu\tprodex-x86_64-unknown-linux-gnu\trust\tGLIBC_2.23\n");
  const result = spawnSync(process.execPath, [
    "scripts/release/render-release-manifest.mjs", "--version", "0.173.0", "--commit", "0".repeat(40),
    "--input", input, "--output-tsv", outputTsv, "--output-json", outputJson,
  ], { cwd: process.cwd(), encoding: "utf8" });
  assert.equal(result.status, 0, result.stderr);
  const tsv = await fs.readFile(outputTsv, "utf8");
  assert.match(tsv, /^schema_version\t2$/mu);
  assert.match(tsv, /^target\tasset\timplementation\tminimum_glibc$/mu);
  const manifest = JSON.parse(await fs.readFile(outputJson, "utf8"));
  assert.equal(manifest.schema_version, 2);
  assert.deepEqual(manifest.artifacts["x86_64-unknown-linux-gnu"], {
    asset: "prodex-x86_64-unknown-linux-gnu",
    implementation: "rust",
    minimum_glibc: "GLIBC_2.23",
  });
  assert.doesNotMatch(JSON.stringify(manifest), /mojo|runtime_bundle/i);
});
