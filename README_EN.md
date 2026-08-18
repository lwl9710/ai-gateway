<div align="center">

# AIGateway

**A local AI gateway desktop app with multi-protocol bidirectional conversion**

Point any client tool (Claude Code, OpenCode, Cursor, custom scripts…) at a single `gw-` key and address, route requests to multiple upstream AI providers, and convert between **OpenAI ⇄ Anthropic** in both directions (streaming included).

[Features](#features) · [Quick Start](#development) · [Client Setup](#connect-client-tools) · [中文](README.md)

[![stars](https://img.shields.io/badge/⭐-If_this_helps_you,_please_star_it-ffc83d?style=for-the-badge&logo=starship)](../../stargazers)

</div>

---

## Preview

| Dashboard | Request Logs | Providers |
|:---:|:---:|:---:|
| ![Dashboard](01.jpg) | ![Request Logs](02.jpg) | ![Providers](03.jpg) |

> Dual themes (light/dark), ECharts charts, live request logs with usage/cost stats.

## Features

| | Non-streaming | Streaming |
|---|---|---|
| Same protocol (OpenAI→OpenAI / Anthropic→Anthropic) | ✅ Pass-through | ✅ Pass-through |
| Cross-protocol (OpenAI ⇄ Anthropic) | ✅ IR conversion | ✅ Event conversion |

- Model alias routing + weighting / failover (candidate cycling, automatic cooldown & fallback on failure)
- Key pool (AES-256-GCM encrypted at rest, master key kept in the system keychain)
- Usage / cost stats (built-in pricing for popular models, editable)
- Config import/export (secrets stripped)

## Tech Stack

- **Tauri 2 + Rust** (core) | **Vue 3 + Naive UI + Pinia + ECharts** (frontend) | **SQLite**
- **Platforms**: Windows + macOS

## Development

Requires: Node 20+, Rust (stable), platform WebView2 (Win) / WebKit (mac).

```bash
# Install dependencies (root Tauri CLI + frontend)
npm install
cd ui && npm install && cd ..

# Dev (launches the Tauri desktop shell with hot-reload frontend)
npm run dev
```

The first Rust build is slow (several minutes); incremental builds are fast afterwards. Once the window opens, the local gateway is running (default `127.0.0.1:8787`).

### Frontend-only preview (mock data, no Tauri required)

```bash
cd ui && npm run dev   # http://localhost:5174, falls back to mock data
```

## Configure Upstream Keys

After launch, open the **Providers** page and click "Set Key" to enter your real OpenAI key (encrypted at rest). You can also seed via environment variables on first launch:

| Env var | Purpose |
|---|---|
| `OPENAI_API_KEY` | Upstream key for the default OpenAI provider |
| `OPENAI_BASE_URL` | BaseURL of the default provider (any OpenAI-compatible endpoint) |
| `GATEWAY_KEY` | Default gateway key (defaults to `gw-dev-123456`) |
| `BAD_BASE_URL` | Debug only: seeds a dead-port provider to test failover |

## Connect Client Tools

Point your tool's API address at the gateway and use the gateway key:

- OpenAI style: `base_url=http://127.0.0.1:8787/v1`, `api_key=gw-xxxxx`
- Anthropic style: `base_url=http://127.0.0.1:8787`, `x-api-key=gw-xxxxx`

Example:
```bash
curl http://127.0.0.1:8787/v1/chat/completions \
  -H "Authorization: Bearer gw-dev-123456" -H "Content-Type: application/json" \
  -d '{"model":"gpt-4o-mini","messages":[{"role":"user","content":"hi"}]}'
```

Cross-protocol requests (OpenAI client → Anthropic upstream and vice versa) are converted automatically by the gateway.

## Testing

```bash
cargo test --workspace     # protocol conversion / routing / cost / streaming golden tests
```

## Build & Release

```bash
npm run build     # = tauri build: frontend + Rust release + platform installers
```

Artifacts land in `src-tauri/target/release/bundle/`:
- Windows: `nsis/*.exe`, `msi/*.msi`
- macOS: `dmg/*.dmg`, `mas?…` (must be built on macOS)

> macOS packages must be built on a macOS host; this environment only produces Windows packages.

---

<div align="center">

### ⭐ Leave a Star

If this project helps you, consider giving it a **Star** — your stars keep it going!

[![Star](https://img.shields.io/badge/⭐-Star_this_project-ffc83d?style=for-the-badge&logo=starship)](../../stargazers)

</div>
