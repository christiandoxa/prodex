#!/usr/bin/env node
import { spawn } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

const modulePath = fileURLToPath(import.meta.url);
const scriptDir = path.dirname(fileURLToPath(import.meta.url));
const repoRoot = path.resolve(scriptDir, "..", "..");
const postgresImage = "postgres:19.0-alpine@sha256:cac45fb483caee3668946088a1c0532db89d5285c28dbfeac889b4068296e06f";

function run(command, args, options = {}) {
  return new Promise((resolve, reject) => {
    const child = spawn(command, args, {
      cwd: repoRoot,
      env: { ...process.env, ...options.env },
      timeout: options.timeout,
      stdio: ["ignore", "pipe", "pipe"],
    });

    let stdout = "";
    let stderr = "";
    child.stdout.setEncoding("utf8");
    child.stderr.setEncoding("utf8");
    child.stdout.on("data", (chunk) => {
      stdout += chunk;
    });
    child.stderr.on("data", (chunk) => {
      stderr += chunk;
    });

    child.on("error", reject);
    child.on("close", (code, signal) => {
      if (signal) {
        reject(new Error(`${command} ${args.join(" ")} exited with signal ${signal}`));
        return;
      }
      if (code !== 0) {
        reject(
          new Error(
            `${command} ${args.join(" ")} exited with code ${code}${stderr.trim() ? `\n${stderr.trim()}` : ""}`,
          ),
        );
        return;
      }
      resolve({ stdout, stderr });
    });
  });
}

async function retry(action, attempts = 3, delayMs = 5000) {
  for (let attempt = 1; attempt <= attempts; attempt += 1) {
    try {
      return await action();
    } catch (error) {
      if (attempt === attempts) {
        throw error;
      }
      await new Promise((resolve) => setTimeout(resolve, delayMs));
    }
  }
}

async function ensureDockerImage(image) {
  try {
    await run("docker", ["image", "inspect", image]);
  } catch {
    await retry(() => run("docker", ["pull", image]));
  }
}

async function verifyPostgresImageUpgrade() {
  // Resolve the maintained Compose mount and image with fixture-only secret paths.
  // No project service, named volume, or real database is started by this proof.
  const { stdout } = await run("docker", [
    "compose", "--env-file", "/dev/null", "--profile", "postgres",
    "--profile", "redis", "config", "--format", "json",
  ], {
    env: {
      PRODEX_GATEWAY_TOKEN_FILE: "/dev/null",
      OPENAI_API_KEY_FILE: "/dev/null",
      PRODEX_GATEWAY_POSTGRES_URL_FILE: "/dev/null",
      PRODEX_GATEWAY_REDIS_URL_FILE: "/dev/null",
      PRODEX_POSTGRES_PASSWORD_FILE: "/dev/null",
    },
  });
  const service = JSON.parse(stdout).services.postgres;
  const volume = service.volumes.find((entry) => entry.type === "volume" && entry.source === "prodex-postgres");
  if (!volume || service.image !== postgresImage) {
    throw new Error("PostgreSQL proof must use the maintained Compose image and persistent volume");
  }
  await ensureDockerImage(service.image);
  const options = [
    "run", "--rm", "--network", "none", "--read-only",
    "--cap-drop", "ALL", "--security-opt", "no-new-privileges:true",
    "--user", service.user,
    "--tmpfs", `${volume.target}:rw,nosuid,nodev,uid=70,gid=70,mode=0700`,
    "--tmpfs", "/run/postgresql:rw,nosuid,nodev,uid=70,gid=70,mode=0700",
    "--tmpfs", "/tmp:rw,nosuid,nodev,mode=1777",
    "--env", `POSTGRES_VOLUME_ROOT=${volume.target}`,
    "--env", "POSTGRES_PASSWORD=prodex-disposable-image-proof",
  ];
  if (service.environment.PGDATA) options.push("--env", `PGDATA=${service.environment.PGDATA}`);
  const name = `prodex-pg-image-${process.pid}-${Date.now()}`;
  const legacyName = `${name}-legacy`;
  const freshName = `${name}-fresh`;
  try {
    await run("docker", [
      ...options, "--name", legacyName, "--entrypoint", "bash", service.image, "-ceu", String.raw`
  printf '16\n' > "$POSTGRES_VOLUME_ROOT/PG_VERSION"
  if docker-entrypoint.sh postgres > /tmp/legacy-startup.log 2>&1; then
    cat /tmp/legacy-startup.log >&2
    exit 1
  fi
  grep -F 'there appears to be PostgreSQL data in:' /tmp/legacy-startup.log
  grep -F "$POSTGRES_VOLUME_ROOT" /tmp/legacy-startup.log
  test "$(cat "$POSTGRES_VOLUME_ROOT/PG_VERSION")" = 16
  test ! -s "$PGDATA/PG_VERSION"
  printf 'Legacy volume refused before initialization\n'
  `,
    ], { timeout: 90000 });
    await run("docker", [
      ...options, "--name", freshName, "--entrypoint", "bash", service.image, "-ceu", String.raw`
  case "$PGDATA" in
    "$POSTGRES_VOLUME_ROOT"/*) ;;
    *) printf 'PGDATA is outside the persistent volume\n' >&2; exit 1 ;;
  esac
  docker-entrypoint.sh postgres -c listen_addresses='' > /tmp/fresh-startup.log 2>&1 &
  server_pid=$!
  trap 'kill -INT "$server_pid" 2>/dev/null || :; wait "$server_pid" || :' EXIT
  ready=
  for attempt in {1..60}; do
    if grep -Fq 'PostgreSQL init process complete; ready for start up.' /tmp/fresh-startup.log && pg_isready -q; then
      ready=1
      break
    fi
    if ! kill -0 "$server_pid" 2>/dev/null; then break; fi
    sleep 1
  done
  if [ -z "$ready" ]; then cat /tmp/fresh-startup.log >&2; exit 1; fi
  test "$(cat "$PGDATA/PG_VERSION")" = "$PG_MAJOR"
  test "$(psql -U postgres -d postgres -Atc 'select 1')" = 1
  printf 'Fresh volume initializes inside the persistent mount\n'
  `,
    ], { timeout: 90000 });
  } finally {
    for (const container of [legacyName, freshName]) {
      try {
        await run("docker", ["rm", "--force", "--volumes", container]);
      } catch {}
    }
  }
  process.stdout.write("PostgreSQL image upgrade proof: legacy volume refused; fresh volume initialized safely\n");
}

try {
  if (process.argv.length !== 3 || process.argv[2] !== "--image-upgrade-check") {
    throw new Error("Usage: node scripts/ci/storage-postgres-proof.mjs --image-upgrade-check");
  }
  await verifyPostgresImageUpgrade();
} catch (error) {
  process.stderr.write(`storage-postgres-proof: ${error.message}\n`);
  process.exitCode = 1;
}
