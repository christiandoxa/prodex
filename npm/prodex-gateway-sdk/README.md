# Archived Prodex Enterprise Gateway SDK

This private JavaScript package preserves the former enterprise gateway client
contract. Its administration, billing, and SCIM examples require the retired
service. See the repository [gateway documentation](../../README.md#supported-providers)
for the provider bridge shipped with the current CLI.

```js
import { ProdexGatewayClient } from "@christiandoxa/prodex-gateway-sdk";

const gateway = new ProdexGatewayClient({
  baseUrl: "http://127.0.0.1:4000",
  token: process.env.PRODEX_GATEWAY_TOKEN,
});

const created = await gateway.createKey(
  { name: "team-a", budget_usd: 10 },
  { idempotencyKey: crypto.randomUUID() },
);
const response = await gateway.createResponse({
  model: "prodex-fast",
  input: "hello",
});
const stream = await gateway.createResponse(
  { model: "prodex-fast", input: "hello", stream: true },
  { stream: true },
);
for await (const chunk of stream) {
  process.stdout.write(new TextDecoder().decode(chunk));
}
const ledger = await gateway.ledger();
const summary = await gateway.billingSummary();
const summaryCsv = await gateway.billingSummaryCsv();
const metrics = await gateway.metrics();
const observability = await gateway.observability();
const guardrails = await gateway.guardrails();
const providers = await gateway.providers();
```

The client covers the OpenAI-compatible `/v1/responses` gateway path plus Prodex admin endpoints for virtual keys, SCIM users, usage, billing ledger records and summaries, CSV exports, Prometheus metrics, provider contract discovery, observability and guardrail config, and OpenAPI discovery.

Every high-level admin mutation helper requires a stable `idempotencyKey`. Reuse the same value when retrying the same logical mutation; raw `request` calls may provide the equivalent `Idempotency-Key` header.

Non-stream requests default to a 30-second deadline and an 8 MiB response limit; override them with `timeoutMs` and `maxResponseBytes`, or pass an `AbortSignal` for caller-owned cancellation. Streaming requests apply the default deadline only until response headers arrive.
