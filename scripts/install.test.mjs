import assert from "node:assert/strict";
import crypto from "node:crypto";
import fs from "node:fs/promises";
import http from "node:http";
import os from "node:os";
import path from "node:path";
import { spawn } from "node:child_process";
import test from "node:test";
import { fileURLToPath } from "node:url";

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const installerPath = path.join(repoRoot, "install.sh");
const windowsInstallerPath = path.join(repoRoot, "install.ps1");
const version = "1.2.3";

function targetForHost() {
  const arch = process.arch === "arm64" ? "aarch64" : "x86_64";
  if (process.platform === "darwin") return `${arch}-apple-darwin`;
  if (process.platform === "linux") return `${arch}-unknown-linux-gnu`;
  return null;
}

function run(command, args, options = {}) {
  return new Promise((resolve, reject) => {
    const child = spawn(command, args, { ...options, stdio: ["ignore", "pipe", "pipe"] });
    let stdout = "";
    let stderr = "";
    child.stdout.setEncoding("utf8");
    child.stderr.setEncoding("utf8");
    child.stdout.on("data", (chunk) => (stdout += chunk));
    child.stderr.on("data", (chunk) => (stderr += chunk));
    child.on("error", reject);
    child.on("close", (code, signal) => resolve({ code, signal, stdout, stderr }));
  });
}

async function fixture(
  t,
  { validChecksum = true, manifestImplementation = null, compilerRequired = false, existingVersion = null, releaseVersion = version } = {},
) {
  const target = targetForHost();
  if (!target) {
    t.skip(`installer fixture unsupported on ${process.platform}`);
    return null;
  }
  const root = await fs.mkdtemp(path.join(os.tmpdir(), "prodex-installer-test-"));
  const home = path.join(root, "home");
  const binDir = path.join(home, ".local", "bin");
  const fakeBin = path.join(root, "fake-bin");
  const managerLog = path.join(root, "manager.log");
  const requests = [];
  await fs.mkdir(fakeBin, { recursive: true });
  if (existingVersion !== null) {
    await fs.mkdir(binDir, { recursive: true });
    await fs.writeFile(
      path.join(binDir, "prodex"),
      `#!/bin/sh\nprintf 'prodex ${existingVersion}\\n'\n`,
      { mode: 0o755 },
    );
  }
  const asset = `prodex-${target}`;
  const binary = Buffer.from(
    manifestImplementation === null
      ? `#!/bin/sh\nprintf 'prodex ${releaseVersion}\\n'\n`
      : `#!/bin/sh\nif [ "$1" = "doctor" ]; then\nprintf '%s\\n' '{'\nprintf '%s\\n' '  "implementation": "${manifestImplementation}",'\nprintf '%s\\n' '  "fallback": false,'\nprintf '%s\\n' '  "compiler_required": ${compilerRequired},'\nprintf '%s\\n' '  "self_test": "passed"'\nprintf '%s\\n' '}'\nelse\nprintf 'prodex ${releaseVersion}\\n'\nfi\n`,
  );
  const manifest =
    manifestImplementation === null
      ? null
      : [
          "schema_version\t1",
          `version\t${releaseVersion}`,
          `commit\t${"0".repeat(40)}`,
          "target\tasset\timplementation\tmojo_version\tmojo_features\truntime_bundle\tminimum_glibc",
          `${target}\t${asset}\t${manifestImplementation}\t${manifestImplementation === "mojo-compiled-in" ? "1.2.0" : ""}\t${manifestImplementation === "mojo-compiled-in" ? "mojo-core" : ""}\tfalse\t`,
          "",
        ].join("\n");
  const digest = validChecksum
    ? crypto.createHash("sha256").update(binary).digest("hex")
    : "0".repeat(64);
  const manifestDigest = manifest === null ? null : crypto.createHash("sha256").update(manifest).digest("hex");
  const server = http.createServer((request, response) => {
    requests.push(request.url);
    if (request.url === "/release/SHA256SUMS") {
      response.end(
        `${digest}  ${asset}\n${manifestDigest ?? ""}${manifestDigest === null ? "" : `  release-manifest.tsv\n`}`,
      );
    } else if (request.url === "/release/release-manifest.tsv" && manifest !== null) {
      response.end(manifest);
    } else if (request.url === `/release/${asset}`) {
      response.end(binary);
    } else {
      response.writeHead(404).end();
    }
  });
  await new Promise((resolve, reject) => {
    server.once("error", reject);
    server.listen(0, "127.0.0.1", resolve);
  });
  t.after(async () => {
    await new Promise((resolve) => server.close(resolve));
    await fs.rm(root, { recursive: true, force: true });
  });
  const { port } = server.address();
  const env = {
    ...process.env,
    HOME: home,
    PATH: `${fakeBin}:/usr/bin:/bin`,
    PRODEX_INSTALL_DIR: binDir,
    PRODEX_NON_INTERACTIVE: "1",
    PRODEX_NO_PATH_UPDATE: "1",
    PRODEX_RELEASE_BASE_URL: `http://127.0.0.1:${port}/release`,
    TEST_MANAGER_LOG: managerLog,
    npm_package_name: "",
  };
  return { root, binDir, fakeBin, managerLog, requests, asset, env, releaseVersion };
}

async function runInstaller(fixtureState, extraEnv = {}) {
  return run("sh", [installerPath, "--release", fixtureState.releaseVersion], {
    cwd: repoRoot,
    env: { ...fixtureState.env, ...extraEnv },
  });
}

test("install.sh has valid POSIX shell syntax", { skip: process.platform === "win32" }, async () => {
  const result = await run("sh", ["-n", installerPath], { cwd: repoRoot });
  assert.equal(result.code, 0, result.stderr);
});

test("installers do not install or download Codex", async () => {
  const [unixInstaller, windowsInstaller] = await Promise.all([
    fs.readFile(installerPath, "utf8"),
    fs.readFile(windowsInstallerPath, "utf8"),
  ]);
  assert.doesNotMatch(unixInstaller, /codex/i);
  assert.doesNotMatch(windowsInstaller, /codex/i);
});

test("install.ps1 verifies Windows release assets", async () => {
  const source = await fs.readFile(windowsInstallerPath, "utf8");
  assert.match(source, /prodex-\$Target\.exe/);
  assert.match(source, /Get-FileHash[^\n]+SHA256/);
  assert.match(source, /System\.Security\.Cryptography\.SHA256/);
  assert.match(source, /x86_64-pc-windows-msvc/);
  assert.match(source, /aarch64-pc-windows-msvc/);
  assert.match(source, /New-Item -ItemType Junction/);
  assert.doesNotMatch(source, /codex/i);
});

test("install.ps1 prefers the OS architecture under emulation", async () => {
  const source = await fs.readFile(windowsInstallerPath, "utf8");
  const osArchitectureProbe = source.indexOf('GetProperty("OSArchitecture")');
  const processArchitectureFallback = source.indexOf("$arch = $env:PROCESSOR_ARCHITEW6432");
  assert.ok(osArchitectureProbe >= 0, "installer should probe OSArchitecture");
  assert.ok(
    processArchitectureFallback > osArchitectureProbe,
    "process architecture environment variables must remain a fallback",
  );
});

test("install.ps1 installs the native Windows binary", { skip: process.platform !== "win32" }, async (t) => {
  const cargoToml = await fs.readFile(path.join(repoRoot, "Cargo.toml"), "utf8");
  const currentVersion = cargoToml.match(/^version\s*=\s*"([^"]+)"/m)?.[1];
  assert.ok(currentVersion, "Cargo.toml package version should exist");

  const target = process.arch === "arm64" ? "aarch64-pc-windows-msvc" : "x86_64-pc-windows-msvc";
  const sourceBinary = path.join(repoRoot, "target", "debug", "prodex.exe");
  await fs.access(sourceBinary);

  const root = await fs.mkdtemp(path.join(os.tmpdir(), "prodex-windows-installer-test-"));
  const releaseDir = path.join(root, "release");
  const binDir = path.join(root, "bin");
  const asset = `prodex-${target}.exe`;
  await fs.mkdir(releaseDir, { recursive: true });
  const binary = await fs.readFile(sourceBinary);
  await fs.writeFile(path.join(releaseDir, asset), binary);
  await fs.writeFile(
    path.join(releaseDir, "SHA256SUMS"),
    `${crypto.createHash("sha256").update(binary).digest("hex")}  ${asset}\n`,
  );
  t.after(() => fs.rm(root, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 }));

  const result = await run(
    "powershell.exe",
    ["-NoLogo", "-NoProfile", "-ExecutionPolicy", "Bypass", "-File", windowsInstallerPath, "-Release", currentVersion],
    {
      cwd: repoRoot,
      env: {
        ...process.env,
        PRODEX_INSTALL_DIR: binDir,
        PRODEX_NON_INTERACTIVE: "1",
        PRODEX_NO_PATH_UPDATE: "1",
        PRODEX_RELEASE_BASE_URL: releaseDir,
        PRODEX_RUNNING_EXE: "",
        npm_package_name: "",
      },
    },
  );
  assert.equal(result.code, 0, result.stderr);
  const installed = path.join(binDir, "prodex.exe");
  assert.equal((await run(installed, ["--version"])).stdout.trim(), `prodex ${currentVersion}`);
});

test("installer verifies and installs the host release binary", async (t) => {
  const state = await fixture(t);
  if (!state) return;
  const result = await runInstaller(state);
  assert.equal(result.code, 0, result.stderr);
  assert.ok(state.requests.includes(`/release/${state.asset}`));
  assert.ok(state.requests.every((request) => !/codex/iu.test(request)));
  const installed = path.join(state.binDir, "prodex");
  assert.equal((await run(installed, ["--version"])).stdout, `prodex ${version}\n`);
  await assert.rejects(fs.access(path.join(state.binDir, "codex")));
});

test("updater skips the same release before downloading its asset", async (t) => {
  const state = await fixture(t, { manifestImplementation: "mojo-compiled-in" });
  if (!state) return;
  const installed = await runInstaller(state);
  assert.equal(installed.code, 0, installed.stderr);
  state.requests.length = 0;
  const result = await runInstaller(state, { PRODEX_MIGRATE: "1", PRODEX_INSTALL_REQUIRE_MOJO: "1" });
  assert.equal(result.code, 0, result.stderr);
  assert.match(result.stdout, /already up to date/);
  assert.equal(state.requests.filter((request) => request === `/release/${state.asset}`).length, 0);
  assert.equal((await run(path.join(state.binDir, "prodex"), ["--version"])).stdout, `prodex ${version}\n`);
});

test("updater replaces a same-version binary that does not match the release checksum", async (t) => {
  const state = await fixture(t, { manifestImplementation: "mojo-compiled-in", existingVersion: version });
  if (!state) return;
  const result = await runInstaller(state, { PRODEX_MIGRATE: "1", PRODEX_INSTALL_REQUIRE_MOJO: "1" });
  assert.equal(result.code, 0, result.stderr);
  assert.ok(state.requests.includes(`/release/${state.asset}`));
  const diagnostics = await run(path.join(state.binDir, "prodex"), ["doctor", "--runtime", "--json"]);
  assert.equal(JSON.parse(diagnostics.stdout).implementation, "mojo-compiled-in");
});

test("updater still enforces require-Mojo for an identical Rust release", async (t) => {
  const state = await fixture(t, { manifestImplementation: "rust" });
  if (!state) return;
  const installed = await runInstaller(state);
  assert.equal(installed.code, 0, installed.stderr);
  const result = await runInstaller(state, { PRODEX_MIGRATE: "1", PRODEX_INSTALL_REQUIRE_MOJO: "1" });
  assert.notEqual(result.code, 0);
  assert.match(result.stderr, /no Mojo-enabled artifact/);
});

test("installer selects and verifies a compiled-in Mojo release from the manifest", async (t) => {
  const state = await fixture(t, { manifestImplementation: "mojo-compiled-in" });
  if (!state) return;
  const result = await runInstaller(state);
  assert.equal(result.code, 0, result.stderr);
  assert.match(result.stdout, /Release implementation: mojo-compiled-in/);
  const installed = path.join(state.binDir, "prodex");
  assert.equal((await run(installed, ["--version"])).stdout, `prodex ${version}\n`);
});

test("installer rejects a Mojo release that requires a compiler at runtime", async (t) => {
  const state = await fixture(t, { manifestImplementation: "mojo-compiled-in", compilerRequired: true });
  if (!state) return;
  const result = await runInstaller(state);
  assert.notEqual(result.code, 0);
  assert.match(result.stderr, /unexpectedly requires the Mojo compiler/);
  await assert.rejects(fs.access(path.join(state.binDir, "prodex")));
});

test("installer require-Mojo mode rejects a Rust compatibility release", async (t) => {
  const state = await fixture(t, { manifestImplementation: "rust" });
  if (!state) return;
  const result = await runInstaller(state, { PRODEX_INSTALL_REQUIRE_MOJO: "1" });
  assert.notEqual(result.code, 0);
  assert.match(result.stderr, /no Mojo-enabled artifact/);
  await assert.rejects(fs.access(path.join(state.binDir, "prodex")));
});

test("installer rejects a release binary with the wrong checksum", async (t) => {
  const state = await fixture(t, { validChecksum: false });
  if (!state) return;
  const result = await runInstaller(state);
  assert.notEqual(result.code, 0);
  assert.match(result.stderr, /checksum did not match/);
  await assert.rejects(fs.access(path.join(state.binDir, "prodex")));
});

test("updater migrates npm Prodex without touching Codex", async (t) => {
  const state = await fixture(t);
  if (!state) return;
  const codexPath = path.join(state.binDir, "codex");
  const codexContents = "official Codex installation\n";
  await fs.mkdir(state.binDir, { recursive: true });
  await fs.writeFile(codexPath, codexContents, { mode: 0o755 });
  const codexHome = path.join(state.root, "home", ".codex");
  const codexConfig = path.join(codexHome, "config.toml");
  const codexSession = path.join(codexHome, "sessions", "session.jsonl");
  await fs.mkdir(path.dirname(codexSession), { recursive: true });
  await fs.writeFile(codexConfig, "model = \"gpt-5.6\"\n");
  await fs.writeFile(codexSession, "session\n");
  const npm = path.join(state.fakeBin, "npm");
  await fs.writeFile(npm, "#!/bin/sh\nprintf '%s\\n' \"$*\" >>\"$TEST_MANAGER_LOG\"\n", {
    mode: 0o755,
  });
  const result = await runInstaller(state, {
    PRODEX_MIGRATE: "1",
    PRODEX_RUNNING_EXE:
      "/home/test-user/lib/node_modules/@christiandoxa/prodex-linux-x64/vendor/prodex",
    npm_package_name: "@christiandoxa/prodex",
  });
  assert.equal(result.code, 0, result.stderr);
  assert.deepEqual((await fs.readFile(state.managerLog, "utf8")).trim().split("\n"), [
    "uninstall -g @christiandoxa/prodex",
  ]);
  assert.equal(await fs.readFile(codexPath, "utf8"), codexContents);
  assert.equal(await fs.readFile(codexConfig, "utf8"), "model = \"gpt-5.6\"\n");
  assert.equal(await fs.readFile(codexSession, "utf8"), "session\n");
});

test("updater migrates cargo-installed Prodex", async (t) => {
  const state = await fixture(t);
  if (!state) return;
  const cargo = path.join(state.fakeBin, "cargo");
  await fs.writeFile(
    cargo,
    [
      "#!/bin/sh",
      'if [ "$1 $2" = "install --list" ]; then',
      "  echo 'prodex v0.9.0:'",
      "  exit 0",
      "fi",
      "printf '%s\\n' \"$*\" >>\"$TEST_MANAGER_LOG\"",
      "",
    ].join("\n"),
    { mode: 0o755 },
  );
  const result = await runInstaller(state, {
    PRODEX_MIGRATE: "1",
    PRODEX_RUNNING_EXE: "/home/test-user/.cargo/bin/prodex",
  });
  assert.equal(result.code, 0, result.stderr);
  assert.equal((await fs.readFile(state.managerLog, "utf8")).trim(), "uninstall prodex");
});

test("explicit verified installer performs the authorized numbering cutover", async (t) => {
  const state = await fixture(t, { existingVersion: "0.439.5", releaseVersion: "0.165.0",
    manifestImplementation: "mojo-compiled-in" });
  if (!state) return;
  const result = await runInstaller(state);
  assert.equal(result.code, 0, result.stderr);
  assert.equal((await run(path.join(state.binDir, "prodex"), ["--version"])).stdout, "prodex 0.165.0\n");
  assert.equal(state.requests.filter((request) => request === `/release/${state.asset}`).length, 1);
});

test("numbering cutover still rejects corrupt artifacts without replacing the old binary", async (t) => {
  const state = await fixture(t, { existingVersion: "0.439.5", releaseVersion: "0.165.0", validChecksum: false });
  if (!state) return;
  const result = await runInstaller(state);
  assert.notEqual(result.code, 0);
  assert.match(result.stderr, /checksum did not match/);
  assert.equal((await run(path.join(state.binDir, "prodex"), ["--version"])).stdout, "prodex 0.439.5\n");
});
