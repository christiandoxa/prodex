#!/usr/bin/env node
import fs from "node:fs/promises";
import path from "node:path";
import { repoRoot } from "../npm/common.mjs";

const DEFAULT_SCAN_TARGETS = Object.freeze([
  "crates/prodex-app/src/runtime_proxy",
  "crates/prodex-app/src/runtime_launch/proxy_startup.rs",
  "crates/prodex-app/src/runtime_launch/proxy_startup",
  "crates/prodex-runtime-proxy/src",
]);

const DEFAULT_EXCLUDED_PATH_PREFIXES = Object.freeze([
  "crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_tests.rs",
  "crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_tests/",
]);

const DEFAULT_EXCLUDED_PATH_SUFFIXES = Object.freeze(["/tests.rs", "_tests.rs"]);

const FORBIDDEN_PATTERNS = Object.freeze([
  {
    id: "blocking-disk-io",
    description: "blocking std::fs/fs:: disk operation in runtime hot path",
    pattern:
      /\b(?:std::fs|fs)::(?:read|read_to_string|write|create_dir_all|remove_file|remove_dir|remove_dir_all|rename|copy|canonicalize|read_dir|metadata|symlink_metadata|set_permissions)\s*\(/,
  },
  {
    id: "blocking-file-open",
    description: "blocking std::fs/fs:: file open in runtime hot path",
    pattern: /\b(?:std::fs|fs)::(?:File|OpenOptions)\b/,
  },
  {
    id: "blocking-thread-spawn",
    description: "OS thread spawn in runtime hot path",
    pattern: /\b(?:std::thread|thread)::spawn\s*\(/,
  },
  {
    id: "blocking-thread-builder-spawn",
    description: "OS thread Builder spawn in runtime hot path",
    pattern:
      /\b(?:std::thread|thread)::Builder\s*::\s*new\s*\(\s*\)(?:\s*\.\s*[A-Za-z_][A-Za-z0-9_]*\s*\([^;\n]*\))*\s*\.\s*spawn\s*\(/,
  },
  {
    id: "spawn-blocking",
    description: "blocking task pool use in runtime hot path",
    pattern: /\bspawn_blocking\s*\(/,
  },
]);

const ALLOWLIST = Object.freeze([
  {
    name: "local-rewrite-kiro-streaming-worker",
    file: "crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_kiro.rs",
    id: "spawn-blocking",
    pattern: /\bspawn_blocking\s*\(/,
    maxHits: 1,
    reason:
      "Kiro streaming bridges one local CLI session onto the bounded blocking pool until that stream finishes",
  },
  {
    name: "runtime-websocket-tcp-dns-bounded-executor-threads",
    file: "crates/prodex-runtime-proxy/src/websocket_tcp_connect_executor/executor.rs",
    id: "blocking-thread-builder-spawn",
    pattern: /\bthread::Builder::new\(\)\.name\(name\)\.spawn\(job\)\.is_ok\(\)/,
    maxHits: 1,
    reason:
      "bounded websocket TCP/DNS worker and dispatcher pools; spawn-outcome helper is cfg(test)",
  },
  {
    name: "smart-context-startup-retention-io",
    file: "crates/prodex-app/src/runtime_proxy/smart_context/proxy_state.rs",
    id: "blocking-disk-io",
    pattern:
      /\bstd::fs::(?:rename\(path, quarantine\)|read_dir\(scopes_root\)|symlink_metadata\(&path\)|remove_file\(candidate\)|remove_dir\(parent\))/,
    maxHits: 5,
    reason:
      "bounded scope quarantine and retention run once during Smart Context proxy registration, before request handling",
  },
  {
    name: "local-rewrite-test-fixture-disk-io",
    file: "crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_tests.rs",
    id: "blocking-disk-io",
    pattern:
      /\bfs::(?:read|read_to_string|write|remove_dir_all|create_dir_all|metadata|set_permissions)\s*\(/,
    maxHits: 71,
    reason:
      "test fixtures inspect audit logs, ledgers, and isolated temp state after proxy requests complete",
  },
  {
    name: "local-rewrite-split-test-fixture-disk-io",
    file: "crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_tests/support.rs",
    id: "blocking-disk-io",
    pattern: /\bfs::(?:read|remove_dir_all|create_dir_all)\s*\(/,
    maxHits: 5,
    reason: "split test fixtures inspect isolated temp state after proxy requests complete",
  },
  {
    name: "local-rewrite-split-test-mock-server-threads",
    file: "crates/prodex-app/src/runtime_launch/proxy_startup/local_rewrite_tests/support.rs",
    id: "blocking-thread-spawn",
    pattern: /\bthread::spawn\s*\(/,
    maxHits: 3,
    reason: "split test-only mock upstream servers run on bounded fixture threads",
  },
]);

function parseArgs(argv) {
  const args = {
    targets: [],
    json: false,
    selfTest: false,
  };

  for (let index = 2; index < argv.length; index += 1) {
    const value = argv[index];
    if (value === "--target") {
      index += 1;
      if (!argv[index]) {
        throw new Error(`${value} requires a value`);
      }
      args.targets.push(argv[index]);
      continue;
    }
    if (value === "--json") {
      args.json = true;
      continue;
    }
    if (value === "--self-test") {
      args.selfTest = true;
      continue;
    }
    if (value === "--help" || value === "-h") {
      args.help = true;
      continue;
    }
    throw new Error(`unknown argument: ${value}`);
  }

  return args;
}

function printHelp() {
  process.stdout.write(
    [
      "Usage: node scripts/ci/runtime-hotpath-guard.mjs [--target <path>] [--json]",
      "",
      "Scans runtime proxy hot-path Rust files for blocking disk I/O and unbounded OS thread spawns.",
      "Test-only #[cfg(test)] items are ignored; production matches require an explicit allowlist entry.",
      "",
      "Default targets:",
      ...DEFAULT_SCAN_TARGETS.map((target) => `  - ${target}`),
      "",
      "  --self-test  run built-in guard parser checks",
    ].join("\n") + "\n",
  );
}

function normalizePath(filePath) {
  return filePath.replaceAll("\\", "/").replace(/^\.\//, "");
}

async function pathExists(filePath) {
  try {
    await fs.access(filePath);
    return true;
  } catch {
    return false;
  }
}

async function rustFilesUnder(targetPath) {
  const absolutePath = path.join(repoRoot, targetPath);
  if (!(await pathExists(absolutePath))) {
    throw new Error(`target does not exist: ${targetPath}`);
  }

  const stat = await fs.stat(absolutePath);
  if (stat.isFile()) {
    return targetPath.endsWith(".rs") ? [normalizePath(targetPath)] : [];
  }

  const files = [];
  const entries = await fs.readdir(absolutePath, { withFileTypes: true });
  for (const entry of entries) {
    const child = normalizePath(path.join(targetPath, entry.name));
    if (entry.isDirectory()) {
      files.push(...(await rustFilesUnder(child)));
      continue;
    }
    if (entry.isFile() && child.endsWith(".rs")) {
      files.push(child);
    }
  }
  return files.sort();
}

function stripStringsAndLineComment(line) {
  let output = "";
  let inString = false;
  let escaped = false;
  for (let index = 0; index < line.length; index += 1) {
    const character = line[index];
    const next = line[index + 1];
    if (!inString && character === "/" && next === "/") {
      break;
    }
    if (character === '"' && !escaped) {
      inString = !inString;
      output += " ";
      continue;
    }
    if (inString) {
      escaped = character === "\\" && !escaped;
      output += " ";
      continue;
    }
    escaped = false;
    output += character;
  }
  return output;
}

function braceDelta(line) {
  let delta = 0;
  for (const character of line) {
    if (character === "{") {
      delta += 1;
    } else if (character === "}") {
      delta -= 1;
    }
  }
  return delta;
}

function cfgTestLine(line) {
  return /^#\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]/.test(line.trim());
}

function fullFileCfgTest(contents) {
  for (const line of contents.split(/\r?\n/)) {
    const trimmed = line.trim();
    if (trimmed === "" || trimmed.startsWith("//")) {
      continue;
    }
    return /^#!\s*\[\s*cfg\s*\(\s*test\s*\)\s*\]/.test(trimmed);
  }
  return false;
}

function scannableLines(contents) {
  const lines = contents.split(/\r?\n/);
  const result = [];
  let pendingCfgTest = false;
  let skipDepth = null;

  for (let index = 0; index < lines.length; index += 1) {
    const rawLine = lines[index];
    const trimmed = rawLine.trim();
    const code = stripStringsAndLineComment(rawLine);

    if (skipDepth !== null) {
      skipDepth += braceDelta(code);
      if (skipDepth <= 0) {
        skipDepth = null;
      }
      continue;
    }

    if (cfgTestLine(rawLine)) {
      pendingCfgTest = true;
      continue;
    }

    if (pendingCfgTest) {
      if (trimmed === "" || trimmed.startsWith("#") || trimmed.startsWith("//")) {
        continue;
      }
      if (code.includes("{")) {
        skipDepth = braceDelta(code);
        if (skipDepth <= 0) {
          skipDepth = null;
        }
      }
      pendingCfgTest = false;
      continue;
    }

    result.push({ lineNumber: index + 1, rawLine, code });
  }

  return result;
}

function allowlistEntryFor(filePath, pattern, code) {
  return ALLOWLIST.find(
    (entry) => entry.file === filePath && entry.id === pattern.id && entry.pattern.test(code),
  );
}

function scanContents(filePath, contents) {
  if (fullFileCfgTest(contents)) {
    return { violations: [], allowlistHits: [] };
  }
  const violations = [];
  const allowlistHits = [];

  for (const line of scannableLines(contents)) {
    for (const pattern of FORBIDDEN_PATTERNS) {
      pattern.pattern.lastIndex = 0;
      if (!pattern.pattern.test(line.code)) {
        continue;
      }
      const allowlistEntry = allowlistEntryFor(filePath, pattern, line.code);
      if (allowlistEntry) {
        allowlistHits.push({
          filePath,
          lineNumber: line.lineNumber,
          id: pattern.id,
          allowlist: allowlistEntry.name,
          reason: allowlistEntry.reason,
        });
        continue;
      }
      violations.push({
        filePath,
        lineNumber: line.lineNumber,
        id: pattern.id,
        description: pattern.description,
        line: line.rawLine.trim(),
      });
    }
  }

  return { violations, allowlistHits };
}

async function scanFile(filePath) {
  const contents = await fs.readFile(path.join(repoRoot, filePath), "utf8");
  return scanContents(filePath, contents);
}

function allowlistOveruseViolations(allowlistHits) {
  const counts = new Map();
  for (const hit of allowlistHits) {
    counts.set(hit.allowlist, (counts.get(hit.allowlist) ?? 0) + 1);
  }

  return ALLOWLIST.flatMap((entry) => {
    const count = counts.get(entry.name) ?? 0;
    if (entry.maxHits === undefined || count <= entry.maxHits) {
      return [];
    }
    return [
      {
        filePath: entry.file,
        lineNumber: 0,
        id: "allowlist-overuse",
        description: `allowlist "${entry.name}" matched ${count} time(s), expected at most ${entry.maxHits}`,
        line: entry.reason,
      },
    ];
  });
}

async function collectScanFiles(
  targets,
  excludedPathPrefixes = [],
  excludedPathSuffixes = [],
) {
  const files = [];
  for (const target of targets) {
    files.push(...(await rustFilesUnder(normalizePath(target))));
  }
  return [...new Set(files)]
    .filter(
      (filePath) =>
        !excludedPathPrefixes.some((prefix) => filePath.startsWith(prefix)) &&
        !excludedPathSuffixes.some((suffix) => filePath.endsWith(suffix)),
    )
    .sort();
}

function printHuman(files, violations, allowlistHits) {
  if (violations.length === 0) {
    process.stdout.write(
      `runtime hot-path guard: ok (${files.length} file(s), ${allowlistHits.length} allowlist hit(s))\n`,
    );
    return;
  }

  process.stderr.write(`runtime hot-path guard: ${violations.length} violation(s)\n`);
  for (const violation of violations) {
    process.stderr.write(
      `${violation.filePath}:${violation.lineNumber}: ${violation.id}: ${violation.description}\n`,
    );
    process.stderr.write(`  ${violation.line}\n`);
  }
  process.stderr.write(
    "\nMove blocking work out of the request/stream hot path, or add a narrow allowlist entry with rationale.\n",
  );
}

function assertSelfTest(condition, message) {
  if (!condition) throw new Error(`self-test failed: ${message}`);
}

function runSelfTest() {
  const production = scanContents(
    "hot.rs",
    `
fn load() {
    let _ = std::fs::read_to_string("state.json");
    std::thread::spawn(|| {});
    tokio::task::spawn_blocking(|| {});
}
`,
  ).violations.map((violation) => violation.id);
  assertSelfTest(production.includes("blocking-disk-io"), "blocking disk I/O was not detected");
  assertSelfTest(production.includes("blocking-thread-spawn"), "thread spawn was not detected");
  assertSelfTest(production.includes("spawn-blocking"), "spawn_blocking was not detected");

  assertSelfTest(
    scanContents(
      "inline-test.rs",
      `
#[cfg(test)]
mod tests {
    fn fixture() {
        let _ = std::fs::read("fixture.json");
    }
}
`,
    ).violations.length === 0,
    "inline cfg(test) block was scanned",
  );
  assertSelfTest(
    scanContents("#![cfg(test)].rs", "#![cfg(test)]\nfn fixture() { std::fs::read(\"x\"); }\n")
      .violations.length === 0,
    "full-file cfg(test) was scanned",
  );
  assertSelfTest(
    scanContents("strings.rs", 'fn f() { let _ = "std::fs::read("; } // thread::spawn(\n')
      .violations.length === 0,
    "comments or strings were scanned",
  );
  assertSelfTest(
    DEFAULT_EXCLUDED_PATH_SUFFIXES.some((suffix) => "split_fixture_tests.rs".endsWith(suffix)),
    "split test files were not excluded",
  );

  const firstAllowlist = ALLOWLIST[0];
  const overuse = allowlistOveruseViolations(
    Array.from({ length: firstAllowlist.maxHits + 1 }, () => ({
      allowlist: firstAllowlist.name,
    })),
  );
  assertSelfTest(overuse.some((violation) => violation.id === "allowlist-overuse"), "allowlist overuse was not detected");
}

async function main() {
  const args = parseArgs(process.argv);
  if (args.help) {
    printHelp();
    return;
  }
  if (args.selfTest) {
    runSelfTest();
    return;
  }

  const usingDefaultTargets = args.targets.length === 0;
  const targets = usingDefaultTargets ? [...DEFAULT_SCAN_TARGETS] : args.targets;
  const files = await collectScanFiles(
    targets,
    usingDefaultTargets ? DEFAULT_EXCLUDED_PATH_PREFIXES : [],
    usingDefaultTargets ? DEFAULT_EXCLUDED_PATH_SUFFIXES : [],
  );
  const violations = [];
  const allowlistHits = [];
  for (const filePath of files) {
    const result = await scanFile(filePath);
    violations.push(...result.violations);
    allowlistHits.push(...result.allowlistHits);
  }
  violations.push(...allowlistOveruseViolations(allowlistHits));

  if (args.json) {
    process.stdout.write(`${JSON.stringify({ files, violations, allowlistHits }, null, 2)}\n`);
  } else {
    printHuman(files, violations, allowlistHits);
  }

  if (violations.length > 0) {
    process.exitCode = 1;
  }
}

try {
  await main();
} catch (error) {
  const message = error instanceof Error ? error.message : String(error);
  process.stderr.write(`runtime-hotpath-guard: ${message}\n`);
  process.exitCode = 1;
}
