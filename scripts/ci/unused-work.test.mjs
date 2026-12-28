import assert from "node:assert/strict";
import { existsSync, globSync, readFileSync } from "node:fs";
import test from "node:test";
import { spawnSync } from "node:child_process";
import { releaseHygieneSteps } from "./release-hygiene.mjs";
import { RUNTIME_TEST_TAGS, RUNTIME_CI_TEST_CASES } from "./runtime-test-manifest.mjs";

const ci = readFileSync(".github/workflows/ci.yml", "utf8");
function job(source, name) {
  const start = source.indexOf(`\n  ${name}:\n`);
  assert.ok(start >= 0, `missing ${name}`);
  const tail = source.slice(start + 1);
  const next = tail.search(/\n  [a-z][a-z0-9_-]*:\n/u);
  return tail.slice(0, next < 0 ? tail.length : next);
}

test("only npm consumers install the pinned CLI on CI runners", () => {
  for (const [, name] of ci.split("\njobs:\n")[1].matchAll(/^  ([a-z0-9-]+):$/gm)) {
    const body = job(ci, name);
    const usesNpm = /\bnpm run |npm-package-smoke\.mjs/.test(body);
    assert.equal(body.includes("npm install --global"), usesNpm, name);
  }
  for (const name of ["full-test", "standalone-release", "bench-calibration", "upstream-compat"]) {
    assert.doesNotMatch(readFileSync(`.github/workflows/${name}.yml`, "utf8"), /npm install --global/);
  }
});

test("Windows and macOS workspace coverage runs directly on native runners", () => {
  const windows = job(ci, "windows-workspace");
  const macos = job(ci, "macos-workspace");
  assert.match(windows, /needs: \[changes\]/);
  assert.match(windows, /runs-on: windows-latest/);
  assert.match(windows, /cargo test --locked -q --workspace/);
  assert.match(macos, /needs: \[changes\]/);
  assert.match(macos, /runs-on: macos-26/);
  assert.match(macos, /test:full -- --jobs 2 --test-threads 2 --no-prodex-app-lib/);
  assert.doesNotMatch(ci, /Mojo|PRODEX_MOJO|mojo-runtime/i);
});

test("Linux installer retains one unconditional Node-suite owner instead of a duplicate runner", () => {
  assert.doesNotMatch(ci, /^  standalone-installer:/m);
  const node = job(ci, "process-guard");
  assert.doesNotMatch(node.split("    steps:")[0], /^    if:/m);
  assert.match(node, /- node\n/);
  assert.match(node, /name: Run all Node.js tests\n\s+if: matrix.lane == 'node'\n\s+run: npm run test:node/);
  const manifest = JSON.parse(readFileSync("package.json", "utf8"));
  assert.ok(manifest.scripts["test:node"].split(" ").includes("scripts/*.test.mjs"));
  assert.ok(existsSync("scripts/install.test.mjs"));
  assert.match(ci, /name: Test Windows installer/);
});

test("retired empty environment lane cannot report a false successful test run", () => {
  assert.doesNotMatch(ci, /^  env-sensitive-parallel-guard:/m);
  assert.ok(!existsSync("scripts/ci/runtime-env-parallel.mjs"));
  assert.ok(!Object.values(RUNTIME_TEST_TAGS).includes("runtime-env:parallel"));
  assert.ok(RUNTIME_CI_TEST_CASES.length > 0);
  assert.match(ci, /name: Run runtime stress/);
  assert.match(readFileSync("scripts/ci/runtime-test-manifest-guard.mjs", "utf8"), /RUNTIME_CI_TEST_CASES/);
  assert.doesNotMatch(readFileSync("docs/testing.md", "utf8"), /runtime-env-parallel\.mjs/);
  assert.doesNotMatch(readFileSync("scripts/ci/test-impact-manifest.json", "utf8"), /runtime-env-parallel\.mjs/);
});


test("fast app and runtime launch lanes do not execute nested launch cases twice", () => {
  const result = spawnSync(process.execPath, ["scripts/ci/test-fast.mjs", "--tests-only", "--no-prebuild", "--dry-run"], {encoding:"utf8"});
  assert.equal(result.status, 0, result.stderr);
  const app = result.stdout.split("\n").find(line => line.trim().startsWith("lib:app-commands:"));
  const launch = result.stdout.split("\n").find(line => line.trim().startsWith("lib:runtime-launch:"));
  assert.match(app, /--lib app_commands:: -- --test-threads=1$/);
  assert.match(launch, /--lib runtime_launch:: -- --test-threads=1 --skip app_commands::$/);
  const cases = ["app_commands::runtime_launch::tests::nested", "app_commands::ping::test", "runtime_launch::proxy_startup::test"];
  for (const name of cases) {
    const before = Number(name.includes("app_commands::")) + Number(name.includes("runtime_launch::"));
    const after = Number(name.includes("app_commands::")) + Number(name.includes("runtime_launch::") && !name.includes("app_commands::"));
    assert.ok(before > 0);
    assert.equal(after, 1, name);
  }
});

test("fast tests reject conflicting phase selectors", () => {
  const result = spawnSync(process.execPath, [
    "scripts/ci/test-fast.mjs", "--checks-only", "--tests-only", "--dry-run",
  ], { encoding: "utf8" });
  assert.equal(result.status, 1, result.stderr);
  assert.match(result.stderr, /--checks-only and --tests-only cannot be combined/u);
});


test("native macOS CI and both release targets avoid the retiring runner pool", () => {
  for (const name of ["macos-workspace", "macos-native-regressions"]) {
    assert.match(job(ci, name), /runs-on: macos-26/);
  }
  const release = readFileSync(".github/workflows/standalone-release.yml", "utf8");
  for (const target of ["x86_64-apple-darwin", "aarch64-apple-darwin"]) {
    const row = release.split(`- target: ${target}\n`)[1].split("- target:")[0];
    assert.match(row, /runs-on: macos-26/);
    assert.match(row, /can-native-smoke: true/);
  }
  assert.doesNotMatch(ci + release, /runs-on: macos-14/);
});


test("shared Node tests stay disjoint from CI guard lanes and container fixtures have Cargo", () => {
  const fixtures = globSync("scripts/ci/container-build-context*.mjs");
  assert.equal(fixtures.length, 1, "one maintained container context fixture suite is required");
  const manifest = JSON.parse(readFileSync("package.json", "utf8"));
  const nodePatterns = manifest.scripts["test:node"].split(" ").filter((arg) => arg.endsWith(".test.mjs"));
  const nodeFiles = globSync(nodePatterns).map((file) => file.replaceAll("\\", "/"));
  const fixture = fixtures[0].replaceAll("\\", "/");
  assert.ok(!nodeFiles.includes(fixture), "Cargo-backed fixtures must not run in the Node-only lane");

  const staticRunner = readFileSync("scripts/ci/static-guards-parallel.mjs", "utf8");
  const staticTests = [...staticRunner.matchAll(/\["[^"]+", "--test", "([^"]+)"\]/gu)].map((match) => match[1]);
  const hygieneScripts = releaseHygieneSteps().flatMap(({ args }) => args);
  const duplicateTests = [...staticTests, ...hygieneScripts].filter((file) => nodeFiles.includes(file));
  assert.deepEqual(duplicateTests, [], "Node tests must have one CI owner");
  assert.equal(staticTests.filter((file) => file === fixture).length, 1, "static guards must execute the container fixtures exactly once");
  const processGuard = job(ci, "process-guard");
  assert.match(processGuard, /RUSTC_WRAPPER: sccache/);
  assert.match(processGuard, /name: Install Rust toolchain\n\s+if: matrix\.lane == 'static'\n\s+uses: dtolnay\/rust-toolchain@/);
  assert.match(processGuard, /name: Install sccache\n\s+if: matrix\.lane == 'static'\n\s+uses: mozilla-actions\/sccache-action@/);
  assert.match(processGuard, /name: Run independent static guards in parallel\n\s+if: matrix\.lane == 'static'\n\s+run: node scripts\/ci\/static-guards-parallel\.mjs/);
});
