# AIGateway

**A local AI gateway desktop app with multi-protocol bidirectional conversion**

Point any client tool (Claude Code, OpenCode, Cursor, Cline, ChatBox, custom scripts…) at a single `gw-` key and address, route requests to multiple upstream AI providers, and convert between **OpenAI ⇄ Anthropic** in both directions (streaming included).

[Features](#features) · [Core Mechanics](#core-mechanics) · [Pages](#pages) · [Quick Start](#development) · [Client Setup](#connect-client-tools) · [Testing](#testing) · [Build & Release](#build--release) · [中文](README.md)

[![stars](https://img.shields.io/badge/⭐-If_this_helps_you,_please_star_it-ffc83d?style=for-the-badge&logo=starship)](../../stargazers)

---

## Preview

| Dashboard | Routing | Request Logs |
|:---:|:---:|:---:|
| ![Dashboard](01.jpg) | ![Routing](02.jpg) | ![Request Logs](03.jpg) |

> Dual themes (light/dark), ECharts charts, live request logs with usage/cost stats.

---

## Features

| | Non-streaming | Streaming |
|---|---|---|
| Same protocol (OpenAI→OpenAI / Anthropic→Anthropic) | ✅ Pass-through | ✅ Pass-through |
| Cross-protocol (OpenAI ⇄ Anthropic) | ✅ IR conversion | ✅ Event conversion |

**At a glance:**

- **Multi-protocol bidirectional conversion**: OpenAI / Anthropic requests and responses convert through a canonical "protocol → IR → protocol" representation. Same-protocol requests pass through fully: request body verbatim (only the model alias is rewritten — `cache_control` / `metadata` / `user` and other extension fields are preserved), request headers forwarded from the client (including `Cookie` / `anthropic-beta`; gateway credentials swapped for the provider key), and responses returned verbatim (status / headers / body; a side-channel parse only extracts usage). Cross-protocol requests go through IR reconstruction.
- **Model alias routing + failover**: one alias maps to an ordered candidate list of (provider + upstream model + weight), with `fallback` / `round-robin` / `weighted` / `least-used` strategies; failed candidates auto-fall back to the next, and per-candidate exponential-backoff retries handle 5xx / timeouts / network errors.
- **Key pool**: multiple keys per provider with automatic rotation and health management — 429 / 401 / 403 / 408 / 5xx auto-cooldown (respecting the upstream `Retry-After` header), automatic switch to available keys while cooling down, state persisted across restarts.
- **Usage / cost stats**: real tokens recorded (preferring upstream `usage`), built-in pricing for popular models (editable), billing broken down into input / output / cache-write / cache-read, aggregated by key, provider, model, and time window.
- **Request logs**: candidate-level errors logged individually (intermediate failed attempts included), model column split into "requested alias + upstream model", failed rows highlighted with copyable errors, auto-cleaned by retention days.
- **Environments**: custom outbound request headers applied per provider with override semantics (same-name headers replace defaults and forwarded client headers; `cookie` / `authorization` etc. are configurable for reverse-proxy auth), with `{key}` placeholders replaced by the currently selected key.
- **Subscription usage**: OpenCode Go / Kimi / Volcengine (Ark) unified accounts and live usage queries — credentials encrypted at rest, snapshot cached (last good data kept on failure).
- **Config import/export**: full snapshot export with secrets stripped for safe cross-machine migration.
- **System management**: runtime hot-reload of the gateway listen address, DB backup / VACUUM / reset, log file management, tray-resident operation.

---

## Core Mechanics

### Architecture layering

Dependencies flow strictly top-down; the core is pure logic with zero I/O and is unit-testable in isolation:

```
┌───────────────────────────────────────────────┐
│  app (Tauri assembly layer)                    │
│  Tauri commands · gateway lifecycle · tray     │
│  hot reload                                    │
├───────────────────────────────────────────────┤
│  infra (infrastructure)                        │
│  axum gateway server · reqwest upstream client │
│  SQLite storage · AES-256-GCM crypto · tracing │
├───────────────────────────────────────────────┤
│  protocols (protocol adapters)                 │
│  OpenAI / Anthropic Ingress + Egress codecs    │
│  streaming SSE event conversion (dec/enc)      │
├───────────────────────────────────────────────┤
│  core (pure logic)                             │
│  IR · routing sort · auth hashing · cost calc  │
└───────────────────────────────────────────────┘
```

### Request pipeline

The full path of a request through the gateway:

```
Client request
  → ① Auth: extract gw-key (Bearer / x-api-key) → sha256 hash compare
  → ② Parse into IR (per ingress protocol: OpenAI / Anthropic)
  → ③ Model check: unconfigured alias → 404, logged for visibility
  → ④ Resolve candidates: route rule → strategy sort → ordered candidates
  → ⑤ Candidate loop (failover):
       ├─ Same-candidate retry: 5xx / timeout / network → exp backoff (up to retry_max)
       ├─ 429 → respect Retry-After, cooldown key, move to next candidate
       ├─ 401/403 → cooldown key (may be invalid), move to next candidate
       └─ All failed → last upstream error returned verbatim (failures that never reached an upstream return a 502 summary)
  → ⑥ Upstream call: same-protocol full pass-through (client headers incl. Cookie forwarded, key swapped for auth) / cross-protocol IR rebuild; env headers override last
  → ⑦ Response: same-protocol verbatim (side-channel parse only extracts usage) / cross-protocol non-streaming decode/encode, streaming chunk-by-chunk event convert
  → ⑧ Async persist: candidate-level usage + logs + cost
```

### Streaming conversion (where bugs hide)

Upstream SSE bytes → `SseParser` → protocol `StreamDecoder` → canonical `ChatEvent` → client-protocol `StreamEncoder` → client SSE bytes. **Every chunk is converted and forwarded as it arrives — never buffered wholesale.** Same-protocol streams skip the encoder: upstream bytes are forwarded verbatim with only a side-channel `SseParser` + `StreamDecoder` pass to extract usage.

- OpenAI uses `delta` + `[DONE]`; Anthropic uses multiple event types (`message_start` / `content_block_delta` / `message_stop`…). Event-model differences are mapped per event.
- Tool-call delta concatenation: OpenAI `tool_calls[].function.arguments` fragments ↔ Anthropic `input_json_delta` fragments, translated on the fly without breaking streaming semantics.
- OpenAI streaming does not return usage by default; the gateway injects `stream_options.include_usage: true` so token stats stay accurate.
- If the upstream errors mid-stream, an in-stream error event ends the response gracefully (OpenAI-style error event / Anthropic-style error event) so clients don't misreport "model returned nothing".

### Protocol conversion highlights

| Dimension | Handling |
|---|---|
| System prompt | multiple `role:system` merged into one; aggregated to top-level `system` for Anthropic |
| Tool calls | OpenAI `tool_calls` ↔ Anthropic `tool_use` / `tool_result` blocks, keeping `id` pairing |
| Roles | `tool` ↔ `tool_result` blocks; `tool` messages immediately follow `assistant.tool_calls` (not interleaved by user text) |
| max_tokens | required by Anthropic; carried through IR when absent on the OpenAI side |
| Stop sequences | `stop` ↔ `stop_sequences` |
| Usage | `prompt_tokens` ↔ `input_tokens`; `cached_tokens` ↔ `cache_creation / cache_read` (billing-normalized) |
| Finish reason | `finish_reason` ↔ `stop_reason` enum mapping |
| Reasoning content | OpenAI `reasoning_content` (DeepSeek) ↔ Anthropic `thinking` blocks, passed through cross-protocol |
| Anthropic built-in tools | `web_search` / `computer` / `text_editor` / `bash` / `web_fetch` etc.: restored verbatim same-protocol, dropped when converting to OpenAI (OpenAI-compatible upstreams can't handle them) |
| Thinking config | Anthropic request-level `thinking`: passed through same-protocol, dropped to OpenAI (semantics don't map) |
| Tool schemas | normalized to top-level `type: "object"` to avoid validation 400s from DeepSeek and similar upstreams |

### Routing strategies

| Strategy | Behavior |
|---|---|
| `fallback` | deterministic failover by position ascending |
| `round-robin` | position ascending + in-memory rotation counter for the start index |
| `weighted` | weighted random sampling without replacement: high-weight candidates lead, distribution converges to the weight ratio over time |
| `least-used` | ascending by accumulated successful calls per candidate (by provider + upstream model); zero-record candidates go first |

- A matching route rule means "configured"; empty candidates (all providers disabled) return 503 instead of silently falling back to the first provider.
- `GET /v1/models` returns the gateway's actually routable **enabled aliases** (not hard-coded), with `owned_by` from the strategy's primary candidate — Cursor / Cline / ChatBox etc. can auto-discover.

### Key pool state machine

```
                    429 / 401 / 403 / 408 / 5xx (retryable)      cooldown expiry / Retry-After
      ┌──────────────────────────────────────────┐   ┌────────────────────┐
      ▼                                          │   ▼                     │
   [active] ── 401/403 (key invalid) ─────────→ [disabled]           [cooldown]
      │   normal rotation                                              ▲
      └──────────────────────────────────────────────────────────────┘
```

- Cooldown duration: prefers the upstream 429 `Retry-After` header (both seconds and HTTP-date forms), otherwise a fixed 30s, all capped to avoid pathological freezes.
- 400 / 404 / 422 client errors do **not** cooldown the key (retrying with another key gives the same result), but still try the next candidate.
- Key health state persists across restarts; the cooldown toggle is global in Settings.

---

## Pages

| Page | Description |
|---|---|
| **Dashboard** | KPI cards (today's requests / tokens / cost with MoM delta, mini sparklines, success-rate and token three-segment bars), 7-day trend, per-model bar chart, provider share donut, provider health panel, recent requests, subscription usage card |
| **Request Logs** | paged table: time / protocol / status / latency / tokens (in+out+cache) / cost / model alias / upstream model / provider / error; filter by protocol, success, keyword; failed rows highlighted, errors copyable in one click |
| **Subscription Usage** | OpenCode Go / Kimi / Volcengine account management (add / edit / delete / set default), one-click query all, per-account loading, threshold color coding, reset countdowns, snapshot cache |
| **Providers** | upstream provider CRUD (OpenAI/Anthropic protocol, BaseURL, timeout, weight, bound environment), multi-key management per provider (encrypted add / disable / enable / delete), key-pool health & cooldown display |
| **Model Routing** | alias → candidate targets (provider + model + weight) editing, strategy selection, enable switch |
| **Gateway Keys** | the `gw-` credentials clients use to call the gateway: create (plaintext shown once) / copy / enable-disable / delete |
| **Environments** | named sets of outbound request headers (User-Agent / vendor headers / Cookie / auth headers), clone / edit / delete; override semantics (same-name replace), transport-header protection |
| **Settings** | network (listen address / port, hot-reload at runtime), key cooldown toggle, retry-backoff params, logging (body capture / retention days / file logging), config import/export |
| **Storage** | data file info (DB / master key / data dir), open dir / backup / VACUUM / reset all data, log files (purge expired / clear all) |

---

## Tech Stack

- **Desktop framework**: Tauri 2 + Rust (workspace: `core` pure logic / `protocols` adapters / `infra` infrastructure / `app` assembly)
- **Frontend**: Vue 3 + TypeScript + Vite + Naive UI + Pinia + Vue Router + ECharts (+ @vicons/ionicons5)
- **Backend**: axum (gateway HTTP server) + reqwest (upstream client) + tokio (async runtime) + tracing (structured logging)
- **Persistence**: SQLite + sqlx (compile-time checked SQL)
- **Crypto**: AES-256-GCM (provider keys / subscription credentials), master key in a local file
- **Platforms**: Windows + macOS

---

## Development

Requires: Node 20+, Rust (stable), platform WebView2 (Win) / WebKit (mac).

```bash
# Install dependencies (root Tauri CLI + frontend)
npm install
cd ui && npm install && cd ..

# Dev (launches the Tauri desktop shell with hot-reload frontend)
npm run dev
```

The first Rust build is slow (several minutes); incremental builds are fast afterwards. Once the window opens, the local gateway is running (default `127.0.0.1:8787`, changeable in Settings with hot reload at runtime — no app restart needed).

### Frontend-only preview (mock data, no Tauri required)

```bash
cd ui && npm run dev   # http://localhost:5174, falls back to mock data
```

### Local mock upstream (no real API key needed)

```bash
node scripts/mock-upstream.mjs   # mock upstream at http://127.0.0.1:9099 (streaming SSE included)
```

Point a provider's BaseURL at `http://127.0.0.1:9099` to exercise the gateway's pass-through / conversion / logging / usage path end to end.

---

## Configure Upstream Keys

After launch, open the **Providers** page and click "Set Key" to enter your real upstream key (encrypted at rest). You can also seed via environment variables on first launch:

| Env var | Purpose |
|---|---|
| `OPENAI_API_KEY` | Upstream key for the default OpenAI provider |
| `OPENAI_BASE_URL` | BaseURL of the default provider (any OpenAI-compatible endpoint) |
| `GATEWAY_KEY` | Default gateway key (defaults to `gw-dev-123456`) |
| `BAD_BASE_URL` | Debug only: seeds a dead-port provider to test failover |
| `KIMI_BASE_URL` | Debug only: override the Kimi usage API base (default `https://api.kimi.com`) |
| `VOLCENGINE_BASE_URL` | Debug only: override the Volcengine usage API base (default `https://console.volcengine.com`) |

## Connect Client Tools

Point your tool's API address at the gateway and use the gateway key:

- OpenAI style: `base_url=http://127.0.0.1:8787/v1`, `api_key=gw-xxxxx`
- Anthropic style: `base_url=http://127.0.0.1:8787`, `x-api-key=gw-xxxxx`

Examples:
```bash
# OpenAI style (the model name is an alias you configured under Routing)
curl http://127.0.0.1:8787/v1/chat/completions \
  -H "Authorization: Bearer gw-dev-123456" -H "Content-Type: application/json" \
  -d '{"model":"gpt-4o-mini","messages":[{"role":"user","content":"hi"}]}'

# List available models (= enabled route aliases; auto-discovered by Cursor / Cline etc.)
curl http://127.0.0.1:8787/v1/models -H "Authorization: Bearer gw-dev-123456"
```

Cross-protocol requests (OpenAI client → Anthropic upstream and vice versa) are converted automatically by the gateway.

## Testing

```bash
cargo test --workspace     # protocol conversion / routing / cost / streaming golden tests
```

Coverage includes: IR round-trip conversion, OpenAI ⇄ Anthropic field-mapping edge cases (tool-message ordering, reasoning_content round-trip, cache billing normalization), routing strategies (fallback / weighted distribution / least-used ordering), failover & cooldown decisions (5xx retryable vs 429 cooldown), exponential backoff sequences, idempotent legacy DB migration.

## Build & Release

```bash
npm run build     # = tauri build: frontend + Rust release + platform installers
```

Artifacts land in `src-tauri/target/release/bundle/`:
- Windows: `nsis/*.exe`, `msi/*.msi`
- macOS: `dmg/*.dmg` (must be built on macOS)

> macOS packages must be built on a macOS host; this environment only produces Windows packages.

---

### ⭐ Leave a Star

If this project helps you, consider giving it a **Star** — your stars keep it going!

[![Star](https://img.shields.io/badge/⭐-Star_this_project-ffc83d?style=for-the-badge&logo=starship)](../../stargazers)
