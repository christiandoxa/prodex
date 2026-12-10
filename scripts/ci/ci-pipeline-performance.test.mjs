import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import test from "node:test";

const ci = readFileSync(".github/workflows/ci.yml", "utf8");
const release = readFileSync(".github/workflows/standalone-release.yml", "utf8");
const targetWorkflow = readFileSync(".github/workflows/release-target.yml", "utf8");

function workflowJob(source, name) {
  if (source === release && name === "build") {
    // Inspect real called commands plus the caller's six-target policy matrix.
    return workflowJob(String(source + "\n"), name) + workflowJob(targetWorkflow, name);
  }
  const start = source.indexOf("\n  " + name + ":\n");
  assert.ok(start >= 0, "missing job " + name);
  const next = source.slice(start + 1).search(/\n  [a-z][a-z0-9-]*:\n/);
  return source.slice(start, next < 0 ? source.length : start + 1 + next);
}

test("general workflows have no compiler toolchain or archive dependency", () => {
  for (const workflow of ["ci", "full-test", "bench-calibration", "upstream-compat"]) {
    const source = readFileSync(`.github/workflows/${workflow}.yml`, "utf8");
    assert.doesNotMatch(source, /Mojo|PRODEX_MOJO|mojo-runtime|mojo-static/i, workflow);
  }
});

test("CI impact logging passes classifier output as data", () => {
  const report = workflowJob(ci, "changes")
    .match(/- name: Report CI impact\n([\s\S]+?)(?=\n      - name:)/)?.[1];
  assert.ok(report, "missing CI impact report step");
  const [configuration, command] = report.split("        run: |\n");
  assert.ok(command, "missing CI impact report command");
  assert.doesNotMatch(command, /\$\{\{/);
  assert.match(configuration, /CI_IMPACT_HEAVY: \$\{\{ steps\.impact\.outputs\.heavy \}\}/);
  assert.match(configuration, /CI_IMPACT_REASON: \$\{\{ steps\.impact\.outputs\.reason \}\}/);
  assert.match(command, /"heavy=\$CI_IMPACT_HEAVY" "reason=\$CI_IMPACT_REASON"/);
});

test("Rust quality and native OS coverage remain required in CI", () => {
  const quality = workflowJob(ci, "rust-quality");
  assert.match(quality, /cargo clippy --locked --workspace --all-targets --all-features --message-format=json -- -D warnings/);
  assert.match(ci, /cargo fmt --check/);
  assert.match(ci, /runs-on: windows-latest/);
  assert.match(ci, /cargo test --locked -q --workspace/);
  assert.match(ci, /runs-on: macos-26/);
  assert.match(ci, /test:full -- --jobs 2 --test-threads 2 --no-prodex-app-lib/);
  assert.match(ci, /Run runtime proxy load smoke/);
});

test("Rust release builds overlap CI while every publishing side effect stays gated", () => {
  const verification = workflowJob(release, "verify-ci");
  const caller = workflowJob(release, "build");
  const build = workflowJob(targetWorkflow, "build");
  const attest = workflowJob(release, "attest-binaries");
  assert.match(verification, /Wait for CI success/);
  assert.match(caller, /uses: \.\/\.github\/workflows\/release-target\.yml/);
  assert.match(build, /include: \$\{\{ fromJSON\(inputs\.platforms\) \}\}/);
  assert.doesNotMatch(build, /needs:|Mojo|PRODEX_MOJO|mojo-runtime|mojo-core/i);
  assert.match(build, /cargo build --locked/);
  assert.match(build, /cross build --locked/);
  assert.match(attest, /needs:\s*\n\s*- validate-release-assets\n\s*- verify-ci/);
  assert.match(release, /Verify release provenance/);
  assert.match(release, /sha256sum --check SHA256SUMS/);
  assert.match(release, /Scan release assets for malware/);
});


test("all six Rust targets retain native architecture, GLIBC, and clean diagnostic checks", () => {
  const matrix = workflowJob(release, "build");
  const build = workflowJob(targetWorkflow, "build");
  const targets = [...matrix.matchAll(/^          - target: ([a-z0-9_-]+)$/gmu)].map((match) => match[1]);
  assert.deepEqual(targets, [
    "x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu", "x86_64-apple-darwin",
    "aarch64-apple-darwin", "x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc",
  ]);
  assert.doesNotMatch(matrix, /mojo-release|mojo-target-cpu|mojo-features|can-mojo-runtime-smoke/);
  const x64 = matrix.match(/- target: x86_64-pc-windows-msvc\n([\s\S]*?)- target: aarch64-pc-windows-msvc/)?.[1];
  const arm = matrix.match(/- target: aarch64-pc-windows-msvc\n([\s\S]*?)\n    uses:/)?.[1];
  assert.match(x64, /runs-on: windows-11-arm/);
  assert.match(x64, /can-native-smoke: true/);
  assert.match(arm, /runs-on: windows-11-arm/);
  assert.match(arm, /can-native-smoke: true/);
  assert.match(matrix, /can-native-smoke: false/);
  assert.match(build, /Require Rosetta for Intel macOS cross-target smoke/);
  assert.match(build, /arch -x86_64 "\$\{binary\}" --version/);
  assert.match(build, /Verify native Windows ARM64 artifact architecture/);
  assert.match(build, /\$machine -ne 0xAA64/);
  assert.match(build, /Verify emulated Windows x64 artifact on native ARM64 host/);
  assert.match(build, /\$machine -ne 0x8664/);
  assert.match(build, /name: Verify Linux GLIBC baseline/);
  assert.match(build, /Reject Linux release RPATH and RUNPATH/);
  assert.match(build, /readelf --dynamic/);
  assert.match(build, /Run clean runtime diagnostic smoke/);
  assert.match(build, /env -i PATH="\/usr\/bin:\/bin"/);
  assert.match(build, /"diagnosis":/);
  assert.match(build, /"profiles":/);
  assert.match(build, /name: Native smoke test/);
  assert.match(build, /name: Upload binary artifact/);
  assert.match(build, /name: Install sccache/);
  assert.match(build, /matrix\.use-cross == false && \(matrix\.target == 'x86_64-apple-darwin' \|\| matrix\.target == 'aarch64-apple-darwin'\)/);
  assert.match(build, /cross build --locked/);
  assert.match(build, /RUSTC_WRAPPER=sccache cargo build --locked/);
  assert.equal((build.match(/^          - target: /gmu) ?? []).length, 0);
});


test("Rust release dependency cache keys bind target and locked external inputs", () => {
  const build = workflowJob(targetWorkflow, "build");
  const fingerprint = build.match(/- name: Fingerprint only pinned external Rust dependencies\n([\s\S]*?)- name: Cache Rust dependencies/)?.[1];
  const cache = build.match(/- name: Cache Rust dependencies\n([\s\S]*?)- name: Install sccache/)?.[1];
  assert.ok(fingerprint, "source fingerprint step missing");
  assert.ok(cache, "release dependency cache step missing");
  assert.match(fingerprint, /id: rust-deps-cache-key/);
  assert.match(fingerprint, /scripts\/ci\/release_cargo_deps_cache_key\.py/);
  assert.match(fingerprint, /--lockfile Cargo\.lock/);
  assert.match(cache, /Swatinem\/rust-cache@d1527c8f67ef9af357290475d4af4b0fab8f12e0/);
  assert.match(cache, /add-rust-environment-hash-key: "false"/);
  assert.match(cache, /cache-workspace-crates: "false"/);
  assert.match(cache, /production-release-deps-v3-rust1\.100\.1-thinlto-cgu16/);
  assert.match(cache, /runner\.os/);
  assert.match(cache, /runner\.arch/);
  assert.match(cache, /matrix\.target/);
  assert.match(cache, /steps\.rust-deps-cache-key\.outputs\.external_sha256/);
  assert.doesNotMatch(cache, /Mojo|PRODEX_MOJO|restore-keys:/i);
  assert.match(build, /name: Native smoke test/);
  assert.match(build, /name: Upload binary artifact/);
});


test("Windows fake Kiro ACP timing remains bounded without relaxing production deadlines", () => {
  const facade = readFileSync("crates/prodex-app/src/runtime_kiro_acp.rs", "utf8");
  assert.match(
    facade,
    /#\[cfg\(test\)\]\npub\(crate\) use self::process::runtime_kiro_acp_bootstrap_with_command_and_timeout;/,
    "the timeout-capable fixture must be available on Windows, not only Unix",
  );
  assert.doesNotMatch(
    facade,
    /#\[cfg\(all\(test, unix\)\)\]\npub\(crate\) use self::process::runtime_kiro_acp_bootstrap_with_command_and_timeout;/,
  );
  const production = readFileSync("crates/prodex-app/src/runtime_kiro_acp/process.rs", "utf8");
  const tests = readFileSync("crates/prodex-app/src/runtime_kiro_acp/tests_bootstrap.rs", "utf8");
  const fixture = readFileSync("crates/prodex-app/src/runtime_kiro_acp/tests.rs", "utf8");

  assert.match(production, /RUNTIME_KIRO_ACP_BOOTSTRAP_TIMEOUT: Duration = Duration::from_secs\(5\)/);
  assert.match(tests, /fn kiro_acp_test_start_budget\(\) -> Duration/);
  assert.match(tests, /if cfg!\(windows\) \{\n\s+Duration::from_secs\(15\)/);
  assert.match(tests, /fn kiro_acp_test_response_budget\(\) -> Duration/);
  assert.match(tests, /Duration::from_secs\(10\)/);
  assert.match(tests, /runtime_kiro_acp_bootstrap_with_command_and_timeout\(/);
  assert.match(tests, /kiro_acp_test_start_budget\(\)/);
  assert.match(tests, /started\.elapsed\(\) < kiro_acp_test_response_budget\(\)/);
  assert.match(fixture, /time.sleep\(20 if os.name == "nt" else 5\)/);
  assert.match(tests, /activity-agent-invocations/);
  assert.match(tests, /kiro_acp_bootstrap_times_out_and_terminates_the_agent/);
  assert.match(tests, /kiro_acp_prompt_turn_times_out_and_terminates_the_agent/);
});


test("benchmark calibration builds its Rust benchmark from the locked graph", () => {
  const source = readFileSync(".github/workflows/bench-calibration.yml", "utf8");
  assert.match(source, /toolchain: 1\.100\.1/);
  assert.match(source, /cargo bench --locked --features bench-support --bench runtime_proxy_hot_paths/);
  assert.doesNotMatch(source, /Mojo|PRODEX_MOJO|mojo-runtime|mojo-static/i);
});

test("optimized npm package smoke retains real release compilation and a separate trusted cache", () => {
  const job = workflowJob(ci, "npm-package-smoke");
  assert.match(job, /shared-key: npm-host-release-deps-v2/);
  assert.match(job, /cache-workspace-crates: "false"/);
  assert.match(job, /save-if:.*github.event_name == 'push'.*refs\/heads\/main/);
  assert.match(job, /cargo build --release --locked --target x86_64-unknown-linux-gnu --bin prodex/);
  assert.match(job, /node scripts\/ci\/npm-package-smoke.mjs --binary-dir target\/x86_64-unknown-linux-gnu\/release/);
});


test("matrix cache readers do not recreate a concurrent object-cache write storm", () => {
  for (const source of [ci, readFileSync(".github/workflows/full-test.yml", "utf8")]) {
    for (const job of source.split(/(?=^  [a-zA-Z0-9_-]+:\s*$)/m)) {
      if (!job.includes("save-if: ${{ matrix.save_cache }}") || !job.includes("RUSTC_WRAPPER: sccache")) continue;
      assert.match(job, /SCCACHE_GHA_RW_MODE: \$\{\{ matrix.save_cache && 'READ_WRITE' \|\| 'READ_ONLY' \}\}/);
      assert.match(job, /cargo (?:test|build)|node scripts\/ci\/|full-rust-test/);
      assert.match(job, /fail-fast: false/);
    }
  }
});

// These one-shot host/codegen experiments are now the production defaults.
// Keep the target checks above; deleting a retired experiment is not a test waiver.
test("retired one-shot calibration workflows stay removed while production verification remains", () => {
  for (const file of [
    "release-macos-cross-calibration.yml", "release-windows-arm64-calibration.yml",
    "release-windows-x64-arm-host-calibration.yml", "release-windows-x64-codegen-calibration.yml",
  ]) assert.equal(existsSync(`.github/workflows/${file}`), false, file);
  const build = workflowJob(release, "build");
  for (const marker of ["Require Rosetta", "Verify native Windows ARM64", "Verify emulated Windows x64",
    "Run clean runtime diagnostic smoke", "Verify Linux GLIBC baseline", "Reject Linux release RPATH and RUNPATH"]) assert.ok(build.includes(marker));
  assert.match(release, /publish:[\s\S]*?default: false/);
  assert.equal((build.match(/^          - target: /gm) ?? []).length, 6);
  assert.ok(existsSync(".github/workflows/bench-calibration.yml"), "unique runtime benchmark remains available");
});
