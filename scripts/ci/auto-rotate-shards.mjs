#!/usr/bin/env node
import assert from "node:assert/strict";
import { environmentIntegrationBundle } from "./integration-test-artifact.mjs";
import {
  cargoIntegrationTestFilterStep,
  defaultJobCount,
  formatStepTimingSummary,
  parsePositiveInteger,
  runStep,
} from "./main-internal-test-runner.mjs";

const LOGIN_TESTS = Object.freeze([
  ["interactive", "interactive login", "interactive_login_prompts_before_starting_chatgpt_browser_flow"],
  ["api-key", "API key login", "login_with_api_key_and_base_url_creates_openai_compatible_profile"],
  ["suffix", "login profile suffix", "login_without_profile_adds_suffix_when_email_name_is_taken"],
  ["create", "login profile creation", "login_without_profile_creates_profile_from_email"],
  [
    "other-email",
    "login profile email isolation",
    "login_without_profile_does_not_reuse_email_derived_profile_name_for_other_email",
  ],
  ["usage-email", "login usage email fallback", "login_without_profile_falls_back_to_usage_email_when_id_token_is_missing"],
  ["parallel-lookup", "login parallel profile lookup", "login_without_profile_looks_up_existing_profiles_in_parallel"],
  ["reuse", "login profile reuse", "login_without_profile_reuses_existing_profile_for_same_email"],
  ["token", "login token update", "login_without_profile_updates_token_only_for_duplicate_email"],
  ["auth-email", "login auth email precedence", "login_without_profile_uses_auth_email_before_quota_lookup"],
]);

const LOGIN_SHARDS = LOGIN_TESTS
  .filter(([id]) => process.platform !== "win32" || id !== "interactive")
  .map(([id, label, filter]) => ({
    id: `login-${id}`,
    label,
    filters: [`login::${filter}`],
    timeoutMs: 120_000,
  }));

const AUTO_ROTATE_SHARDS = Object.freeze([
  {
    id: "run-blocked-current",
    label: "run current blocked rotation",
    filters: ["run::run_auto_rotates_active_profile_when_current_is_blocked"],
  },
  {
    id: "run-blocked-flag",
    label: "run auto-rotate flag rotation",
    filters: ["run::run_auto_rotate_flag_rotates_active_profile_when_current_is_blocked"],
  },
  {
    id: "run-explicit-default",
    label: "run explicit profile default rotation",
    filters: ["run::explicit_profile_auto_rotates_by_default"],
  },
  {
    id: "run-without-profile",
    label: "run without profile ready account",
    filters: ["run::run_without_profile_keeps_the_active_ready_account"],
  },
  {
    id: "run-broker-recovery",
    label: "run broker recovery",
    filters: ["run::run_recovers_when_runtime_broker_registry_points_to_a_dead_pid"],
    exclusive: true,
  },
  {
    id: "run-fast-passthrough",
    label: "run fast passthrough cases",
    filters: [
      "run::run_exec_preserves_prompt_and_piped_stdin",
      "run::run_exec_remote_keeps_the_server_in_control",
      "run::run_cloud_preserves_native_arguments_and_profile_without_quota_preflight",
      "run::explicit_profile_can_disable_auto_rotate",
      "run::run_preflight_checks_fallback_profiles_in_parallel",
      "login::concurrency::run_keeps_profile_removed_during_preflight_deleted",
    ],
  },
  ...LOGIN_SHARDS,
  {
    id: "quota-doctor",
    label: "quota doctor",
    filters: ["quota_doctor::"],
  },
  {
    id: "shared-state-history",
    label: "shared state resume history",
    filters: ["shared_state::run_shares_resume_history_across_managed_profiles"],
  },
  {
    id: "shared-state-memories",
    label: "shared state housekeeping memories",
    filters: ["shared_state::run_shares_housekeeping_memories_across_managed_profiles"],
  },
  {
    id: "shared-state-native",
    label: "shared state native Codex behavior",
    filters: ["shared_state::run_shares_native_codex_behavior_state_across_managed_profiles"],
  },
  {
    id: "shared-state-plugins",
    label: "shared state plugins and memory extensions",
    filters: ["shared_state::run_shares_codex_plugin_and_memory_extension_state_across_managed_profiles"],
  },
  {
    id: "super-mode",
    label: "super mode",
    filters: ["super_mode::"],
  },
  {
    id: "ping",
    label: "ping",
    filters: ["ping::"],
  },
]);

function parseArgs(argv) {
  const args = {
    allFeatures: false,
    dryRun: false,
    jobs: defaultJobCount(),
    shardCount: 1,
    shardIndex: 0,
    timings: false,
    timingsJson: false,
    timingsLimit: 10,
  };

  for (let index = 2; index < argv.length; index += 1) {
    const value = argv[index];
    if (value === "--jobs" || value === "-j") {
      index += 1;
      if (!argv[index]) {
        throw new Error(`${value} requires a value`);
      }
      args.jobs = parsePositiveInteger(argv[index], value);
      continue;
    }
    if (value === "--all-features") {
      args.allFeatures = true;
      continue;
    }
    if (value === "--shard-count") {
      index += 1;
      if (!argv[index]) {
        throw new Error("--shard-count requires a value");
      }
      args.shardCount = parsePositiveInteger(argv[index], "--shard-count");
      continue;
    }
    if (value === "--shard-index") {
      index += 1;
      if (!argv[index]) {
        throw new Error("--shard-index requires a value");
      }
      args.shardIndex = Number(argv[index]);
      continue;
    }
    if (value === "--dry-run") {
      args.dryRun = true;
      continue;
    }
    if (value === "--timings") {
      args.timings = true;
      continue;
    }
    if (value === "--timings-json") {
      args.timings = true;
      args.timingsJson = true;
      continue;
    }
    if (value === "--timings-limit") {
      index += 1;
      if (!argv[index]) {
        throw new Error("--timings-limit requires a value");
      }
      args.timingsLimit = parsePositiveInteger(argv[index], "--timings-limit");
      continue;
    }
    if (value === "--help" || value === "-h") {
      args.help = true;
      continue;
    }
    throw new Error(`unknown argument: ${value}`);
  }

  if (!Number.isInteger(args.shardIndex) || args.shardIndex < 0 || args.shardIndex >= args.shardCount) {
    throw new Error(`--shard-index must be an integer between 0 and ${args.shardCount - 1}`);
  }
  return args;
}

function printHelp() {
  process.stdout.write(
    [
      "Usage: node scripts/ci/auto-rotate-shards.mjs [--jobs <n>] [--all-features] [--shard-index <n> --shard-count <n>] [--timings] [--timings-json] [--timings-limit <n>] [--dry-run]",
      "",
      "Runs auto_rotate integration tests as parallel shard groups.",
      "Each shard keeps its selected tests serial with --test-threads=1.",
    ].join("\n") + "\n",
  );
}

function filterLabel(filter) {
  return filter.replaceAll("::", ".").replaceAll(/[^A-Za-z0-9_.-]/g, "_");
}

function shardSteps(shard, options) {
  return shard.filters.map((filter) => {
    const step = cargoIntegrationTestFilterStep(
      `auto-rotate:${shard.id}:${filterLabel(filter)}`,
      "auto_rotate",
      filter,
      ["--test-threads=1"],
      options,
    );
    if (options.bundle) {
      assert.equal(options.allFeatures, false, "bundled integration tests require default features");
      step.command = options.bundle.executable;
      step.args = [filter, "--test-threads=1"];
      step.cwd = options.bundle.cwd;
    }
    if (shard.timeoutMs) {
      step.timeoutMs = shard.timeoutMs;
    }
    return step;
  });
}

async function runShard(shard, options) {
  const startedAt = Date.now();
  const timings = [];
  process.stdout.write(`auto-rotate:${shard.id}: ${shard.label}\n`);
  for (const step of shardSteps(shard, options)) {
    if (options.dryRun) {
      process.stdout.write(`  ${step.label}: ${step.command} ${step.args.join(" ")}\n`);
      continue;
    }
    timings.push(await runStep(step));
  }
  return {
    attempts: 1,
    elapsedMs: Date.now() - startedAt,
    label: `auto-rotate:${shard.id}`,
    stepTimings: timings,
  };
}

async function runShardsParallel(shards, options) {
  if (options.dryRun) {
    const exclusiveCount = shards.filter((shard) => shard.exclusive).length;
    process.stdout.write(
      `dry-run: ${shards.length} auto-rotate shard(s), jobs=${options.jobs}, exclusive=${exclusiveCount}\n`,
    );
  }

  const exclusiveShards = shards.filter((shard) => shard.exclusive);
  const queue = shards.filter((shard) => !shard.exclusive);
  const failures = [];
  const shardTimings = [];
  const stepTimings = [];
  const workerCount = Math.max(1, Math.min(options.jobs, queue.length || 1));

  for (const shard of exclusiveShards) {
    try {
      const timing = await runShard(shard, options);
      shardTimings.push(timing);
      stepTimings.push(...timing.stepTimings);
    } catch (error) {
      failures.push(error);
    }
  }

  if (failures.length > 0) {
    throw new Error(
      [
        `${failures.length} auto-rotate shard(s) failed:`,
        ...failures.map((error) => `  - ${error instanceof Error ? error.message : String(error)}`),
      ].join("\n"),
    );
  }

  await Promise.all(
    Array.from({ length: workerCount }, async () => {
      while (queue.length > 0) {
        const shard = queue.shift();
        try {
          const timing = await runShard(shard, options);
          shardTimings.push(timing);
          stepTimings.push(...timing.stepTimings);
        } catch (error) {
          failures.push(error);
        }
      }
    }),
  );

  if (failures.length > 0) {
    throw new Error(
      [
        `${failures.length} auto-rotate shard(s) failed:`,
        ...failures.map((error) => `  - ${error instanceof Error ? error.message : String(error)}`),
      ].join("\n"),
    );
  }

  if (options.timings && !options.dryRun) {
    process.stdout.write(
      formatStepTimingSummary(shardTimings, {
        label: "auto-rotate-shards",
        limit: options.timingsLimit,
        json: options.timingsJson,
      }),
    );
    process.stdout.write(
      formatStepTimingSummary(stepTimings, {
        label: "auto-rotate-steps",
        limit: options.timingsLimit,
        json: options.timingsJson,
      }),
    );
  }
}

async function main() {
  const args = parseArgs(process.argv);
  if (args.help) {
    printHelp();
    return;
  }
  const selectedShards = AUTO_ROTATE_SHARDS.filter((_, index) => index % args.shardCount === args.shardIndex);
  if (selectedShards.length === 0) {
    throw new Error(`No auto-rotate shards selected for ${args.shardIndex}/${args.shardCount}`);
  }
  if (process.env.PRODEX_INTEGRATION_BUNDLE !== undefined) {
    assert.equal(args.allFeatures, false, "bundled integration tests require default features");
  }
  args.bundle = environmentIntegrationBundle();
  await runShardsParallel(selectedShards, args);
}

try {
  await main();
} catch (error) {
  const message = error instanceof Error ? error.message : String(error);
  process.stderr.write(`auto-rotate-shards: ${message}\n`);
  process.exitCode = 1;
}
