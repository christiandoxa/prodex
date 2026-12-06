# Runtime Proxy Load Harness

Load assets for local runtime proxy checks and the lightweight CI smoke.

Use `tests/load/mock-upstream.mjs` as a ChatGPT-like upstream and `tests/load/runtime-proxy-load.mjs` as the load driver. Scenario defaults live in `tests/load/scenarios.json`.

`--start-proxy` removes its temporary home and runtime log directory after the run. Pass `--prodex-home` and/or `--runtime-log-dir` when those directories should remain available.

Common commands:

```bash
node tests/load/runtime-proxy-load.mjs --scenario baseline --start-mock
node tests/load/runtime-proxy-load.mjs --scenario baseline --start-mock --start-proxy --prodex ./target/debug/prodex
node tests/load/runtime-proxy-load.mjs --scenario slow-client --start-mock --start-proxy --prodex ./target/debug/prodex
node tests/load/runtime-proxy-load.mjs --scenario slow-upstream --start-mock --start-proxy --prodex ./target/debug/prodex
node tests/load/runtime-proxy-load.mjs --scenario long-stream --start-mock --start-proxy --prodex ./target/debug/prodex
node tests/load/runtime-proxy-load.mjs --scenario stress --start-mock --start-proxy --prodex ./target/debug/prodex --profiles 4
node tests/load/runtime-proxy-load.mjs --scenario spike --target http://127.0.0.1:9901/backend-api
node tests/load/mock-upstream.mjs --self-test && node tests/load/runtime-proxy-load.mjs --self-test
node tests/load/runtime-proxy-load.mjs --scenario long-stream --dry-run
```

The driver reports request error rate, TTFT percentiles, latency percentiles, status mix, route mix, and admission-pressure evidence from local responses plus runtime log markers when `--runtime-log-dir` or `--start-proxy` is used. The slow-client case delays response-body reads, slow-upstream delays every first byte and chunk, and long-stream emits 64 ordered output deltas. Scenario validation caps concurrency, duration/request count, delays, per-request timeout, chunk count, chunk size, and total mock stream bytes.

Every summary also reports `performance_evidence`. With `--start-proxy`, the
harness reads the authenticated broker metrics endpoint before and after the
load. An instrumented binary reports process-wide allocation start/end snapshots
and deltas. `allocationOperationsPerRequest` is `(alloc_calls delta +
realloc_calls delta) / attempted requests`; `requestedBytesPerRequest` is
`(allocated_bytes delta + reallocated_bytes delta) / attempted requests`.
Attempted requests include failures. These are process-level normalizations, not
proof that a specific request owned every allocation in the interval. The
harness accepts only non-negative JavaScript safe-integer counters. Normal builds
and direct-target runs report allocation evidence as unsupported.

`--gateway-binary PATH` supports previously built enterprise gateway binaries
that expose `serve` and `/readyz`. Use `--start-proxy --prodex PATH` for the
current CLI and its broker metrics.

Build and run an allocation-instrumented proxy with:

```bash
cargo build --features allocation-bench-support
node tests/load/runtime-proxy-load.mjs --scenario baseline --start-mock --start-proxy --prodex ./target/debug/prodex
```

Allocator instrumentation changes runtime overhead. Use its allocation fields as
instrumented evidence; do not treat wall-time, TTFT, or latency results as
equivalent to a normal build or compare instrumented and normal runs as
like-for-like wall-time measurements.

The harness also reports admission wait, long-lived queue wait, and runtime-state
lock wait separately. Each captured item includes cumulative start/end snapshots
and a process-level delta with total nanoseconds, wait count, the cumulative
maximum at the end of the run, and mean nanoseconds per newly observed wait. The
maximum counter cannot be differenced into an interval maximum, and the final
read-only metrics snapshot contributes to runtime-state lock wait. Direct-target
and mock-only runs report these broker-only durations as not captured; pressure
markers remain pressure evidence rather than queue-latency estimates.

CI smoke:

```bash
node tests/load/mock-upstream.mjs --self-test && node tests/load/runtime-proxy-load.mjs --self-test && node scripts/ci/runtime-load-smoke.mjs
```

The command defaults to a small mock-only baseline with zero tolerated request errors and admission pressure, plus a bounded p95 TTFT threshold. The heavy CI job builds an instrumented `prodex` binary and runs proxy mode. For equivalent local proxy coverage after `cargo build`, use:

```bash
node tests/load/mock-upstream.mjs --self-test && node tests/load/runtime-proxy-load.mjs --self-test && node scripts/ci/runtime-load-smoke.mjs --mode proxy --prodex ./target/debug/prodex
```
