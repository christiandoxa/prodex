import assert from "node:assert/strict";
import { execFile } from "node:child_process";
import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import test from "node:test";
import { promisify } from "node:util";
import {
  classifyChangedPaths,
  forceHeavyForCiEvent,
  normalizeChangedPath,
} from "./ci-impact.mjs";
import { buildSteps } from "./changed-tests.mjs";
import {
  CI_IMPACT_GROUPS,
  PATH_GROUP_NAMES,
  ciImpactCategory,
  pathMatchesGroup,
} from "./test-impact-manifest.mjs";
import {
  formatRuntimeStressShardPlan,
  moduloRuntimeStressShards,
  weightedRuntimeStressShards,
} from "./runtime-stress.mjs";
import { workspacePackagesFromCargoMetadata } from "./workspace-metadata.mjs";

const execFileAsync = promisify(execFile);
const SCRIPT_PATH = new URL("./ci-impact.mjs", import.meta.url).pathname;
const CHANGED_TESTS_SCRIPT_PATH = new URL("./changed-tests.mjs", import.meta.url).pathname;
const RUNTIME_HOTPATH_GUARD_SCRIPT_PATH = new URL(
  "./runtime-hotpath-guard.mjs",
  import.meta.url,
).pathname;

function assertSerialAppTestStep(step, label, filter) {
  assert.deepEqual(step, {
    label,
    command: "cargo",
    args: [
      "test",
      "--locked",
      "-p",
      "prodex-app",
      "--lib",
      filter,
      "--",
      "--test-threads=1",
    ],
    failOnZeroTests: true,
  });
}

test("root package exposes only the maintained developer interface", async () => {
  const packageJson = JSON.parse(
    await fs.readFile(new URL("../../package.json", import.meta.url), "utf8"),
  );

  assert.deepEqual(Object.keys(packageJson.scripts), [
    "test",
    "test:node",
    "test:full",
    "test:serial",
    "test:changed",
    "lint",
    "docs",
    "compat",
    "mojo:ownership",
    "mojo:production-share",
    "mojo:authority",
    "optional-tools:freshness",
    "bench",
    "ci",
    "release",
    "release:prepare",
    "release:cut",
    "npm:sync-version",
    "changelog",
  ]);
});

test("normalizes changed paths", () => {
  assert.equal(normalizeChangedPath("./docs\\runtime-policy.md"), "docs/runtime-policy.md");
});

test("classifies docs and npm release tooling as lightweight", () => {
  const result = classifyChangedPaths([
    "README.md",
    "QUICKSTART.md",
    "docs/runtime-policy.md",
    "package.json",
    "package-lock.json",
    "npm/prodex/package.json",
    "scripts/npm/release-run.mjs",
    "scripts/ci/release-metadata-only-guard.mjs",
    "scripts/ci/version-metadata-release-guard.mjs",
  ]);

  assert.equal(result.heavy, false);
  assert.equal(result.reason, "only lightweight docs/npm/release metadata paths changed");
  assert.deepEqual(result.unknownPaths, []);
});

test("classifies PostgreSQL proof, backup, and impact classifier paths as heavy", () => {
  const paths = [
    "scripts/ci/backup-restore-drill.mjs",
    "scripts/ci/backup-restore-drill.test.mjs",
    "scripts/ci/ci-impact.mjs",
    "scripts/ci/ci-impact.test.mjs",
    "scripts/ci/storage-postgres-proof.mjs",
    "scripts/ci/storage-postgres-proof.test.mjs",
    "scripts/ci/test-impact-manifest.json",
    "scripts/ci/test-impact-manifest.mjs",
  ];
  const result = classifyChangedPaths(paths);

  assert.equal(result.heavy, true);
  assert.deepEqual(result.heavyPaths, paths.slice().sort());
  assert.deepEqual(result.lightPaths, []);
  assert.deepEqual(result.unknownPaths, []);
});

test("ci-impact uses canonical manifest impact groups", () => {
  assert.equal(CI_IMPACT_GROUPS.heavy, PATH_GROUP_NAMES.ciImpactHeavy);
  assert.equal(CI_IMPACT_GROUPS.light, PATH_GROUP_NAMES.ciImpactLight);

  assert.equal(pathMatchesGroup("src/main.rs", CI_IMPACT_GROUPS.heavy), true);
  assert.equal(ciImpactCategory("src/main.rs"), "heavy");
  assert.equal(classifyChangedPaths(["src/main.rs"]).heavyPaths[0], "src/main.rs");

  assert.equal(pathMatchesGroup("README.md", CI_IMPACT_GROUPS.light), true);
  assert.equal(ciImpactCategory("README.md"), "light");
  assert.equal(classifyChangedPaths(["README.md"]).heavy, false);
});

test("classifies Rust, workflow, runtime CI, and stress paths as heavy", () => {
  for (const filePath of [
    "src/main.rs",
    "crates/prodex-app/src/lib.rs",
    "tests/smoke.rs",
    "benches/runtime.rs",
    "Cargo.toml",
    "Cargo.lock",
    "rust-toolchain.toml",
    ".cargo/config.toml",
    ".github/workflows/ci.yml",
    "scripts/ci/runtime-proxy-ci-matrix.mjs",
    "scripts/ci/runtime-stress.mjs",
    "scripts/ci/runtime-proxy-shard.mjs",
    "scripts/ci/prodex-app-test-shards.mjs",
    "scripts/ci/runtime-test-manifest-guard.mjs",
    "scripts/ci/runtime-test-manifest.mjs",
  ]) {
    const result = classifyChangedPaths([filePath]);
    assert.equal(result.heavy, true, filePath);
    assert.equal(result.heavyPaths[0], filePath);
  }
});


test("runtime-stress weighted sharding balances duration hints", () => {
  const testNames = [
    "main_internal_tests::runtime_proxy_demo::slow_a",
    "main_internal_tests::runtime_proxy_demo::slow_b",
    "main_internal_tests::runtime_proxy_demo::slow_c",
    "main_internal_tests::runtime_proxy_demo::tiny_a",
    "main_internal_tests::runtime_proxy_demo::tiny_b",
    "main_internal_tests::runtime_proxy_demo::tiny_c",
  ];
  const weightHints = [
    { name: "slow_a", weightSeconds: 9 },
    { name: "slow_b", weightSeconds: 8 },
    { name: "slow_c", weightSeconds: 7 },
  ];
  const spread = (shards) => {
    const weights = shards.map((shard) => shard.weightSeconds);
    return Math.max(...weights) - Math.min(...weights);
  };

  const weighted = weightedRuntimeStressShards(testNames, 2, weightHints, 1);
  const modulo = moduloRuntimeStressShards(testNames, 2, weightHints, 1);

  assert.equal(spread(weighted), 3);
  assert.equal(spread(modulo), 7);
  assert.ok(spread(weighted) < spread(modulo));
  assert.deepEqual(
    weighted.flatMap((shard) => shard.tests.map((test) => test.testName)).sort(),
    [...testNames].sort(),
  );
  assert.match(
    formatRuntimeStressShardPlan(weighted, 0, "weighted", testNames.length, 2),
    /runtime-stress: selected weighted shard 1\/2 with 4\/6 test\(s\), estimated 12\/27s; manifest skipped 2/,
  );
});

test("defaults empty and unknown path sets to heavy", () => {
  assert.equal(classifyChangedPaths([]).heavy, true);

  const unknownPath = "scripts/ci/benchmark-calibration.mjs";
  assert.equal(ciImpactCategory(unknownPath), "unknown");

  const unknown = classifyChangedPaths([unknownPath]);
  assert.equal(unknown.heavy, true);
  assert.equal(unknown.unknownPaths[0], unknownPath);
  assert.match(unknown.reason, /unknown path/);
});

test("changed-tests uses canonical manifest groups for focused checks", async () => {
  const filePath = "scripts/ci/size-guard.mjs";
  assert.equal(pathMatchesGroup(filePath, PATH_GROUP_NAMES.sizeGuardRelevant), true);

  const labels = (await buildSteps([filePath])).map((step) => step.label);
  assert.deepEqual(labels, [
    "node-check:scripts/ci/size-guard.mjs",
    "size-guard",
    "size-guard-fixtures",
    "allow-attribute-guard",
    "env-mutation-guard",
  ]);
});

test("changed-tests runs the gateway SDK suite once for SDK changes", async () => {
  const steps = await buildSteps([
    "npm/prodex-gateway-sdk/index.mjs",
    "npm/prodex-gateway-sdk/test/gateway-client.test.mjs",
  ]);
  assert.deepEqual(steps.filter(({ label }) => label === "gateway-sdk-tests"), [{
    label: "gateway-sdk-tests",
    command: "node",
    args: ["--test", "npm/prodex-gateway-sdk/test"],
  }]);
});

test("changed-tests runs focused prodex-app tests for CLI and runtime proxy paths", async () => {
  const cliSteps = await buildSteps(["crates/prodex-app/src/app_commands/selection.rs"]);
  assertSerialAppTestStep(
    cliSteps.find(({ label }) => label === "cargo:prodex-app:app-commands"),
    "cargo:prodex-app:app-commands",
    "app_commands::",
  );
  assert.equal(
    cliSteps.some(({ args }) => args.join(" ") === "test --locked -q -p prodex-app"),
    false,
    "prodex-app's test=false default target must not silently run zero tests",
  );

  const runtimeSteps = await buildSteps(["crates/prodex-app/src/runtime_proxy/affinity.rs"]);
  assertSerialAppTestStep(
    runtimeSteps.find(({ label }) => label === "cargo:prodex-app:runtime-proxy"),
    "cargo:prodex-app:runtime-proxy",
    "runtime_proxy::",
  );
  assert.ok(runtimeSteps.some(({ label }) => label === "runtime-hotpath-guard"));
});

test("changed-tests runs the owning root integration targets once", async () => {
  const paths = [
    "tests/internal_commands/gateway.rs",
    "tests/internal_commands.rs",
    "tests/auto_rotate/login/concurrency.rs",
  ];
  const cargoSteps = (await buildSteps(paths)).filter(({ command }) => command === "cargo");
  assert.deepEqual(cargoSteps, [{
    label: "cargo:prodex:integration-tests",
    command: "cargo",
    args: [
      "test", "--locked", "-p", "prodex",
      "--test", "auto_rotate", "--test", "internal_commands",
      "--", "--test-threads=1",
    ],
  }]);
});

test("changed-tests covers every root integration target for a shared fixture", async () => {
  const paths = ["tests/support/temp_dir.rs", "tests/internal_commands/gateway.rs"];
  const cargoSteps = (await buildSteps(paths)).filter(({ command }) => command === "cargo");
  assert.deepEqual(cargoSteps, [{
    label: "cargo:prodex:integration-tests",
    command: "cargo",
    args: ["test", "--locked", "-p", "prodex", "--tests", "--", "--test-threads=1"],
  }]);
  assert.ok((await buildSteps(["tests/load/runtime-proxy-load.mjs"]))
    .every(({ command }) => command !== "cargo"));
});

test("changed-tests follows active app test modules and covers unmapped shared code", async () => {
  for (const [module, file] of [
    ["profile_commands", "remove.rs"],
    ["runtime_persistence", "snapshot_save.rs"],
    ["super_expose", "exec.rs"],
  ]) {
    const steps = await buildSteps([`crates/prodex-app/src/${module}/${file}`]);
    const label = `cargo:prodex-app:${module.replaceAll("_", "-")}`;
    const cargoSteps = steps.filter(({ command }) => command === "cargo");
    assert.equal(cargoSteps.length, 1);
    assertSerialAppTestStep(cargoSteps[0], label, `${module}::`);
  }

  const steps = await buildSteps(["crates/prodex-app/src/app_state.rs"]);
  assert.deepEqual(steps.filter(({ command }) => command === "cargo"), [{
    label: "cargo:prodex-app",
    command: "cargo",
    args: ["test", "--locked", "-p", "prodex-app", "--lib", "--", "--test-threads=1"],
    failOnZeroTests: true,
  }]);
});

test("changed-tests runs the compiled bridge suite for a Mojo helper change", async () => {
  const file = "mojo/prodex_core/session_prompt_write_json.mojo";
  const steps = await buildSteps([file, "crates/prodex-mojo-core/build.rs"]);
  assert.deepEqual(steps.filter(({ command }) => command === "cargo"), [{
    label: "cargo:prodex-mojo-core",
    command: "cargo",
    args: ["test", "--locked", "-q", "-p", "prodex-mojo-core", "--features", "mojo-core"],
  }]);
  assert.ok((await buildSteps([file])).some(({ label }) => label === "cargo:prodex-mojo-core"));
});

test("changed-tests rejects a missing explicitly selected revision", async () => {
  for (const option of ["--base", "--head"]) {
    await assert.rejects(execFileAsync(process.execPath, [
      CHANGED_TESTS_SCRIPT_PATH,
      option,
      "refs/heads/prodex-nonexistent-fixture-revision",
      "--no-worktree",
      "--dry-run",
    ]), { code: 1, stderr: /changed-tests: git.*exited with code/ });
  }
});

test("changed-tests selects Smart Context lib tests with the nonzero guard", async () => {
  for (const filePath of [
    "crates/prodex-app/src/runtime_proxy/smart_context.rs",
    "crates/prodex-context/src/lib.rs",
  ]) {
    const step = (await buildSteps([filePath])).find(
      ({ label }) => label === "cargo:prodex-app:smart-context",
    );

    assertSerialAppTestStep(step, "cargo:prodex-app:smart-context", "smart_context");
  }
});

test("changed-tests selects active provider bridge and runtime config tests", async () => {
  const paths = [
    "crates/prodex-app/src/app_commands/gateway.rs",
    "crates/prodex-app/src/runtime_config/config/gemini.rs",
    "crates/prodex-app/src/runtime_launch/proxy_startup/provider_bridge.rs",
  ];
  const steps = await buildSteps(paths);
  const providerBridge = steps.find(({ label }) => label === "cargo:prodex-app:provider-bridge");
  const runtimeConfig = steps.find(
    ({ label }) => label === "cargo:prodex-app:runtime-config",
  );

  assertSerialAppTestStep(
    providerBridge,
    "cargo:prodex-app:provider-bridge",
    "runtime_launch::proxy_startup::provider_bridge::tests::",
  );
  assertSerialAppTestStep(
    runtimeConfig,
    "cargo:prodex-app:runtime-config",
    "runtime_config::",
  );
  assert.equal(steps.some(({ label }) => ["gateway-admin-auth", "gateway-usage"].includes(label)), false);
  assert.ok(steps.some(({ label }) => label === "runtime-hotpath-guard"));
});

test("changed-tests keeps uncategorized node scripts conservative", async () => {
  const filePath = "scripts/ci/benchmark-calibration.mjs";
  assert.equal(pathMatchesGroup(filePath, PATH_GROUP_NAMES.nodeScript), true);
  assert.equal(ciImpactCategory(filePath), "unknown");

  const labels = (await buildSteps([filePath])).map((step) => step.label);
  assert.deepEqual(labels, ["node-check:scripts/ci/benchmark-calibration.mjs"]);
});

test("changed-tests selects the workspace when a crate was removed", async () => {
  const step = (await buildSteps(["crates/prodex-deleted-fixture/src/lib.rs"]))
    .find(({ label }) => label === "cargo:workspace:removed-crate");

  assert.deepEqual(step, {
    label: "cargo:workspace:removed-crate",
    command: "cargo",
    args: ["test", "--locked", "-q", "--workspace"],
  });
});

test("changed-tests runs enterprise ID guard for boundary identity paths", async () => {
  const labels = (await buildSteps([
    "crates/prodex-domain/src/ids.rs",
    "crates/prodex-provider-core/src/lib.rs",
    "scripts/ci/enterprise-id-boundary-guard.mjs",
  ])).map((step) => step.label);

  assert.ok(labels.includes("enterprise-id-boundary-guard"));
});

test("changed-tests runs enterprise docs guard for workflow and package drift", async () => {
  const labels = (await buildSteps([
    ".github/workflows/ci.yml",
    "package.json",
    "scripts/ci/enterprise-docs-guard.mjs",
  ])).map((step) => step.label);

  assert.ok(labels.includes("enterprise-docs-guard"));
});

test("changed-tests runs enterprise docs guard for storage postgres proof helper and docs testing", async () => {
  const labels = (await buildSteps([
    "scripts/ci/storage-postgres-proof.mjs",
    "docs/testing.md",
  ])).map((step) => step.label);

  assert.ok(labels.includes("enterprise-docs-guard"));
});

test("changed-tests runs enterprise docs guard for governance evidence inputs", async () => {
  for (const filePath of [
    "docs/enterprise-governance/test-matrix.json",
    "crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_gateway_openapi.json",
    "crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite/governance_invalidation.rs",
    "crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_tests/gateway_admin_policy_lifecycle.rs",
    "crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_tests/gateway_admin_policy_lifecycle/artifacts.rs",
    "crates/prodex-storage-postgres/tests/postgres_migration.rs",
  ]) {
    const labels = (await buildSteps([filePath])).map((step) => step.label);
    assert.ok(labels.includes("enterprise-docs-guard"), filePath);
  }
});

test("changed-tests runs runtime policy docs self-test and check together", async () => {
  const labels = (await buildSteps([
    "docs/runtime-policy.md",
    "scripts/docs/runtime-policy.mjs",
  ])).map((step) => step.label);

  assert.ok(labels.includes("docs-runtime-policy-self-test"));
  assert.ok(labels.includes("docs-runtime-policy-check"));
});

test("runtime hotpath guard default scan excludes split test fixtures", async () => {
  const { stdout } = await execFileAsync(process.execPath, [
    RUNTIME_HOTPATH_GUARD_SCRIPT_PATH,
    "--json",
  ]);
  const result = JSON.parse(stdout);

  assert.equal(result.violations.length, 0);
  assert.equal(
    result.files.some(
      (filePath) =>
        filePath.endsWith("/tests.rs") ||
        filePath.endsWith("/local_rewrite_tests.rs") ||
        filePath.includes("/local_rewrite_tests/"),
    ),
    false,
  );
});

test("workspace metadata helper derives package ownership from cargo metadata", () => {
  const packages = workspacePackagesFromCargoMetadata({
    workspace_root: "/repo",
    workspace_members: ["path+file:///repo#prodex-runtime-proxy@0.0.0"],
    packages: [
      {
        id: "path+file:///repo#prodex-runtime-proxy@0.0.0",
        manifest_path: "/repo/crates/prodex-runtime-proxy/Cargo.toml",
        name: "prodex-runtime-proxy",
        targets: [
          {
            kind: ["lib"],
            name: "runtime_proxy",
            src_path: "/repo/crates/prodex-runtime-proxy/src/lib.rs",
          },
        ],
      },
    ],
  });
  assert.equal(packages[0].name, "prodex-runtime-proxy");
  assert.equal(packages[0].crateDir, "crates/prodex-runtime-proxy");
  assert.equal(packages[0].targets[0].srcPath, "crates/prodex-runtime-proxy/src/lib.rs");
});

test("heavy path wins over lightweight paths", () => {
  const result = classifyChangedPaths(["README.md", "crates/prodex-core/src/lib.rs"]);
  assert.equal(result.heavy, true);
  assert.equal(result.heavyPaths[0], "crates/prodex-core/src/lib.rs");
});

test("scheduled and manual events force full CI regardless of changed paths", () => {
  assert.deepEqual(forceHeavyForCiEvent({ eventName: "schedule", ref: "main" }), {
    heavy: true,
    reason: "schedule requires full CI",
    paths: [],
    heavyPaths: [],
    lightPaths: [],
    unknownPaths: [],
  });
  assert.equal(forceHeavyForCiEvent({ eventName: "workflow_dispatch", ref: "refs/heads/main" }).heavy, true);
});

test("pushes and pull requests keep path-based CI impact", () => {
  assert.equal(forceHeavyForCiEvent({ eventName: "push", ref: "refs/heads/main" }), null);
  assert.equal(forceHeavyForCiEvent({ eventName: "push", ref: "refs/heads/feature" }), null);
  assert.equal(forceHeavyForCiEvent({ eventName: "pull_request", ref: "refs/pull/1/merge" }), null);
});

test("CLI emits JSON for explicit paths", async () => {
  const { stdout } = await execFileAsync(process.execPath, [SCRIPT_PATH, "--path", "README.md", "--json"]);
  const result = JSON.parse(stdout);

  assert.equal(result.heavy, false);
  assert.equal(result.reason, "only lightweight docs/npm/release metadata paths changed");
  assert.deepEqual(result.paths, ["README.md"]);
});

test("CLI keeps lightweight classification for push events to main", async () => {
  const { stdout } = await execFileAsync(process.execPath, [
    SCRIPT_PATH,
    "--event-name",
    "push",
    "--ref",
    "refs/heads/main",
    "--path",
    "README.md",
    "--json",
  ]);
  const result = JSON.parse(stdout);

  assert.equal(result.heavy, false);
  assert.equal(result.reason, "only lightweight docs/npm/release metadata paths changed");
  assert.deepEqual(result.paths, ["README.md"]);
});

test("CLI forces heavy for scheduled events before reading changed paths", async () => {
  const { stdout } = await execFileAsync(process.execPath, [
    SCRIPT_PATH,
    "--event-name",
    "schedule",
    "--ref",
    "refs/heads/main",
    "--path",
    "README.md",
    "--json",
  ]);
  const result = JSON.parse(stdout);

  assert.equal(result.heavy, true);
  assert.equal(result.reason, "schedule requires full CI");
  assert.deepEqual(result.paths, []);
});

test("CLI keeps lightweight classification for pull requests", async () => {
  const { stdout } = await execFileAsync(process.execPath, [
    SCRIPT_PATH,
    "--event-name",
    "pull_request",
    "--ref",
    "refs/pull/1/merge",
    "--path",
    "README.md",
    "--json",
  ]);
  const result = JSON.parse(stdout);

  assert.equal(result.heavy, false);
  assert.equal(result.reason, "only lightweight docs/npm/release metadata paths changed");
  assert.deepEqual(result.paths, ["README.md"]);
});

test("CLI reads git diff paths from base and head", async () => {
  const tempDir = await fs.mkdtemp(path.join(os.tmpdir(), "prodex-ci-impact-git-"));

  try {
    await execFileAsync("git", ["init"], { cwd: tempDir });
    await execFileAsync("git", ["config", "user.email", "prodex@example.invalid"], { cwd: tempDir });
    await execFileAsync("git", ["config", "user.name", "Prodex CI"], { cwd: tempDir });
    await fs.writeFile(path.join(tempDir, "README.md"), "initial\n", "utf8");
    await execFileAsync("git", ["add", "README.md"], { cwd: tempDir });
    await execFileAsync("git", ["commit", "-m", "initial"], { cwd: tempDir });
    const { stdout: baseStdout } = await execFileAsync("git", ["rev-parse", "HEAD"], { cwd: tempDir });
    const base = baseStdout.trim();

    await fs.writeFile(path.join(tempDir, "README.md"), "updated\n", "utf8");
    await execFileAsync("git", ["commit", "-am", "docs"], { cwd: tempDir });
    const { stdout: headStdout } = await execFileAsync("git", ["rev-parse", "HEAD"], { cwd: tempDir });
    const head = headStdout.trim();

    const { stdout } = await execFileAsync(process.execPath, [SCRIPT_PATH, "--base", base, "--head", head, "--json"], {
      cwd: tempDir,
    });
    const result = JSON.parse(stdout);

    assert.equal(result.heavy, false);
    assert.deepEqual(result.paths, ["README.md"]);

    const { stdout: previousHeadStdout } = await execFileAsync("git", ["rev-parse", "HEAD"], { cwd: tempDir });
    await execFileAsync("git", ["commit", "--allow-empty", "-m", "no-op"], { cwd: tempDir });
    const { stdout: emptyHeadStdout } = await execFileAsync("git", ["rev-parse", "HEAD"], { cwd: tempDir });
    const { stdout: emptyStdout } = await execFileAsync(
      process.execPath,
      [SCRIPT_PATH, "--base", previousHeadStdout.trim(), "--head", emptyHeadStdout.trim(), "--json"],
      { cwd: tempDir },
    );
    const emptyResult = JSON.parse(emptyStdout);
    assert.equal(emptyResult.heavy, true);
  } finally {
    await fs.rm(tempDir, { recursive: true, force: true });
  }
});

test("CLI writes GitHub outputs", async () => {
  const tempDir = await fs.mkdtemp(path.join(os.tmpdir(), "prodex-ci-impact-"));
  const outputPath = path.join(tempDir, "github-output.txt");

  try {
    const { stdout } = await execFileAsync(
      process.execPath,
      [SCRIPT_PATH, "--path", "src/main.rs", "--github-output"],
      {
        env: { ...process.env, GITHUB_OUTPUT: outputPath },
      },
    );

    assert.match(
      stdout,
      /^heavy=true\nreason=heavy path matched: src\/main\.rs\n$/,
    );
    assert.equal(
      await fs.readFile(outputPath, "utf8"),
      "heavy=true\nreason=heavy path matched: src/main.rs\n",
    );
  } finally {
    await fs.rm(tempDir, { recursive: true, force: true });
  }
});
