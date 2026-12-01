import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, join } from "node:path";
import test from "node:test";

const script = "scripts/ci/storage-postgres-proof.mjs";

test("PostgreSQL image proof requires its explicit CLI flag", () => {
  const result = spawnSync(process.execPath, [script, "--self-test"], {
    encoding: "utf8",
    timeout: 5_000,
  });
  assert.equal(result.status, 1, result.stderr);
  assert.match(result.stderr, /Usage: .*--image-upgrade-check/u);
});

test("PostgreSQL image proof runs both disposable volume cases on tmpfs", { skip: process.platform === "win32" }, (t) => {
  const directory = mkdtempSync(join(tmpdir(), "prodex-pg-image-test-"));
  t.after(() => rmSync(directory, { recursive: true, force: true }));
  const callsPath = join(directory, "calls.jsonl");
  const image = readFileSync("compose.yaml", "utf8").match(/image: (postgres:[^\s]+)/u)?.[1];
  assert.ok(image);
  const compose = {
    services: {
      postgres: {
        image,
        user: "70:70",
        environment: {},
        volumes: [{ type: "volume", source: "prodex-postgres", target: "/var/lib/postgresql" }],
      },
    },
  };
  writeFileSync(join(directory, "docker"), `#!/usr/bin/env node
const { appendFileSync } = require("node:fs");
const args = process.argv.slice(2);
appendFileSync(process.env.PRODEX_TEST_DOCKER_CALLS, JSON.stringify(args) + "\\n");
if (args[0] === "compose") process.stdout.write(${JSON.stringify(JSON.stringify(compose))});
`, { mode: 0o700 });

  const result = spawnSync(process.execPath, [script, "--image-upgrade-check"], {
    encoding: "utf8",
    env: {
      ...process.env,
      PATH: [directory, process.env.PATH].filter(Boolean).join(delimiter),
      PRODEX_TEST_DOCKER_CALLS: callsPath,
    },
    timeout: 10_000,
  });
  assert.equal(result.status, 0, result.stderr);
  assert.match(result.stdout, /legacy volume refused; fresh volume initialized safely/u);

  const calls = readFileSync(callsPath, "utf8").trimEnd().split("\n").map((line) => JSON.parse(line));
  assert.deepEqual(calls.map(([command]) => command), ["compose", "image", "run", "run", "rm", "rm"]);
  for (const [run, cleanup] of [[calls[2], calls[4]], [calls[3], calls[5]]]) {
    assert.equal(run[run.indexOf("--network") + 1], "none");
    assert.equal(run[run.indexOf("--tmpfs") + 1].split(":")[0], "/var/lib/postgresql");
    assert.ok(!run.includes("--volume") && !run.includes("-v"));
    assert.equal(cleanup.at(-1), run[run.indexOf("--name") + 1]);
  }
});
