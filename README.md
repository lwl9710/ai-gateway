# AIGateway

**一个支持多协议双向转换的本地 AI 网关桌面程序**

任意客户端工具（Claude Code、OpenCode、Cursor、Cline、ChatBox、自写脚本…）用统一的 `gw-` 密钥和地址，经网关访问多个上游 AI 服务商，并在 **OpenAI ⇄ Anthropic** 之间双向转换（含流式）。

[能力](#能力) · [核心机制](#核心机制) · [页面导览](#页面导览) · [快速开始](#开发运行) · [客户端接入](#让客户端工具接入) · [测试](#测试) · [打包发布](#打包发布) · [English](README_EN.md)

[![stars](https://img.shields.io/badge/⭐-如果这个项目对你有帮助，点亮一颗_Star-ffc83d?style=for-the-badge&logo=starship)](../../stargazers)

---

## 预览

| 总览仪表盘 | 模型路由 | 请求日志 |
|:---:|:---:|:---:|
| ![总览仪表盘](01.jpg) | ![模型路由](02.jpg) | ![请求日志](03.jpg) |

> 双主题（亮/暗）切换，ECharts 图表，实时请求日志与用量/费用统计。

---

## 能力

| | 非流式 | 流式 |
|---|---|---|
| 同协议（OpenAI→OpenAI / Anthropic→Anthropic） | ✅ 透传 | ✅ 透传 |
| 跨协议（OpenAI ⇄ Anthropic） | ✅ IR 转换 | ✅ 事件转换 |

**核心能力一览：**

- **多协议双向转换**：OpenAI / Anthropic 请求与响应互转，走统一的「协议 → IR → 协议」中间表示。同协议完整透传：请求体原样（只改写 model 别名，保留 `cache_control` / `metadata` / `user` 等扩展字段），请求头透传客户端原值（含 `Cookie` / `anthropic-beta` 等，网关凭据替换为供应商密钥），响应的状态码 / 头 / 体原样返回（旁路解析仅提取用量）。跨协议走 IR 重建。
- **模型别名路由 + 故障转移**：一个别名映射到「供应商 + 上游模型 + 权重」的有序候选列表，支持 `fallback` / `round-robin` / `weighted` / `least-used` 四种策略；候选失败自动回退下一个，同候选对 5xx / 超时 / 网络错误做指数退避重试。
- **密钥池**：每个供应商可配置多把密钥，自动轮换与健康管理——429 / 401 / 403 / 408 / 5xx 自动冷却（尊重上游 `Retry-After`），冷却中自动切换可用密钥，状态持久化重启不丢。
- **用量 / 费用统计**：真实 token 入库（优先上游 `usage`），内置主流模型单价（可编辑），Token 按「输入 / 输出 / 缓存写入 / 缓存命中」四段计费，按密钥、供应商、模型、时间窗口聚合。
- **请求日志**：候选级错误逐条入库（含中间失败尝试），模型列拆分「请求别名 + 上游模型」，失败行高亮、错误信息可复制，按保留天数自动清理。
- **环境管理**：自定义出站请求头按供应商套用，覆盖语义（同名头替换默认值与透传的客户端头，`cookie` / `authorization` 等均可配，适配反代鉴权），请求头值支持 `{key}` 占位符替换为当次选中的密钥。
- **订阅用量**：OpenCode Go / Kimi / 火山方舟 多平台统一账号与用量查询，凭据加密落库、快照缓存（失败不丢上次数据）。
- **配置导入 / 导出**：整体快照（剥离密钥）导出，跨机器安全迁移。
- **系统管理**：网关监听地址运行时热重载、数据库备份 / VACUUM / 重置、日志文件管理、托盘常驻。

---

## 核心机制

### 架构分层

依赖方向严格自上而下，核心纯逻辑零 I/O 依赖、可独立单测：

```
┌───────────────────────────────────────────────┐
│  app（Tauri 装配层）                            │
│  Tauri commands · 网关生命周期 · 托盘 · 热重载    │
├───────────────────────────────────────────────┤
│  infra（基础设施）                              │
│  axum 网关 server · reqwest 上游 client         │
│  SQLite 存储 · AES-256-GCM 加密 · tracing 日志   │
├───────────────────────────────────────────────┤
│  protocols（协议适配器）                        │
│  OpenAI / Anthropic 的 Ingress 解析 + Egress    │
│  编码 · 流式 SSE 事件转换（decoder/encoder）     │
├───────────────────────────────────────────────┤
│  core（纯逻辑）                                 │
│  中间表示 IR · 路由排序 · 认证哈希 · 费用计算     │
└───────────────────────────────────────────────┘
```

### 请求处理管道

一个请求经网关的完整路径：

```
客户端请求
  → ① 认证：提取 gw-key（Bearer / x-api-key）→ sha256 哈希比对
  → ② 解析为 IR（按入口协议：OpenAI / Anthropic）
  → ③ 模型校验：未配置的别名直接 404，并入库留痕
  → ④ 解析候选：路由规则 → 策略排序 → 有序候选列表
  → ⑤ 候选循环（故障转移）：
       ├─ 同候选重试：5xx / 超时 / 网络错 → 指数退避重试（上限 retry_max）
       ├─ 429 → 尊重 Retry-After 冷却密钥，切下一候选
       ├─ 401/403 → 冷却密钥（密钥可能失效），切下一候选
       └─ 全部失败 → 最后一次上游错误原样返回（未达上游的失败返回 502 汇总）
  → ⑥ 上游调用：同协议完整透传（请求头含 Cookie 等透传，密钥替换鉴权）/ 跨协议 IR 重建，环境头最后覆盖
  → ⑦ 响应：同协议原样返回（旁路解析仅提取用量）/ 跨协议非流式解码编码、流式逐 chunk 事件转换转发
  → ⑧ 异步落库：候选级用量 + 日志 + 费用
```

### 流式转换（最容易出 bug 的地方）

上游 SSE 字节流 → `SseParser` → 协议 `StreamDecoder` → 统一 `ChatEvent` → 客户端协议 `StreamEncoder` → 客户端 SSE 字节流。**逐 chunk 收到即转即发，不整段缓冲。**同协议时跳过编码器：上游字节原样转发，仅旁路 `SseParser` + `StreamDecoder` 提取用量。

- OpenAI 用 `delta` + `[DONE]`；Anthropic 用多类事件（`message_start` / `content_block_delta` / `message_stop`…），事件模型差异按事件粒度映射。
- 工具调用增量拼接：OpenAI 的 `tool_calls[].function.arguments` 分片 ↔ Anthropic 的 `input_json_delta` 分片，边收边转不破坏流式语义。
- OpenAI 流式默认不返回 usage，网关自动补 `stream_options.include_usage: true`，保证 token 统计准确。
- 流中途上游出错：生成一条「流内错误事件」优雅结束（OpenAI 风格 error 事件 / Anthropic 风格 error 事件），避免客户端误报「模型未返回内容」。

### 协议转换要点

| 维度 | 转换处理 |
|---|---|
| system 提示 | 多条 `role:system` 合并为单条；出 Anthropic 聚合为顶层 `system` |
| 工具调用 | OpenAI `tool_calls` ↔ Anthropic `tool_use` / `tool_result` 块，保留 `id` 配对 |
| 角色 | `tool` ↔ `tool_result` 块互转；`tool` 消息紧跟 `assistant.tool_calls`（不被 user 文本夹断） |
| max_tokens | Anthropic 必填：缺省时按客户端协议处理（OpenAI→Anthropic 语义由 IR 承载） |
| 停止序列 | `stop` ↔ `stop_sequences` |
| 用量 | `prompt_tokens` ↔ `input_tokens`；`cached_tokens` ↔ `cache_creation / cache_read`（计费口径归一化） |
| 结束原因 | `finish_reason` ↔ `stop_reason` 枚举映射 |
| 思考内容 | OpenAI `reasoning_content`（DeepSeek）↔ Anthropic `thinking` 块，跨协议透传 |
| Anthropic 内置工具 | `web_search` / `computer` / `text_editor` / `bash` / `web_fetch` 等：同协议原样还原，跨协议转 OpenAI 时剔除（OpenAI 兼容上游无法理解） |
| 思考配置 | Anthropic 请求级 `thinking` 配置：同协议透传，跨协议转 OpenAI 丢弃（语义不映射） |
| 工具 Schema | 归一化保证顶层 `type: "object"`，避免被 DeepSeek 等上游校验拒（400） |

### 路由策略

| 策略 | 行为 |
|---|---|
| `fallback` | 按 position 升序确定性故障转移 |
| `round-robin` | position 升序 + 进程内内存计数器轮转起点 |
| `weighted` | 加权随机不放回采样：高权重候选优先作首候选，长期按权重比例分布 |
| `least-used` | 按各候选累计成功调用数升序（按 供应商+上游模型 聚合），无记录者最优先 |

- 命中路由规则即视为「已配置」；候选为空（供应商全禁用）返回 503，不回退到首个供应商以免静默误路由。
- `GET /v1/models` 返回网关实际可路由的**启用别名**（而非写死），`owned_by` 取策略首选候选——Cursor / Cline / ChatBox 等工具可自动拉取。

### 密钥池状态机

```
                    429 / 401 / 403 / 408 / 5xx（可重试）      冷却到期 / Retry-After 到
      ┌──────────────────────────────────────────┐   ┌────────────────────┐
      ▼                                          │   ▼                     │
   [active] ── 401/403（密钥失效）─────────────→ [disabled]           [cooldown]
      │   正常轮换使用                                                ▲
      └──────────────────────────────────────────────────────────────┘
```

- 冷却时长：优先读取上游 429 的 `Retry-After`（秒数 / HTTP-date 均支持），否则固定 30s，均设上限防异常值冻结过久。
- 400 / 404 / 422 等客户端错误**不冷却**（换密钥重试结果相同），但仍尝试下一候选。
- 密钥健康状态持久化，重启不丢；冷却开关可在设置中全局关闭。

---

## 页面导览

| 页面 | 说明 |
|---|---|
| **总览 Dashboard** | KPI 三卡（今日请求 / Token / 费用，含环比、迷你走势、成功率与 Token 三段占比条）、7 日趋势图、按模型累计条图、供应商请求占比环图、供应商健康面板、最近请求、订阅用量卡 |
| **请求日志** | 分页表格：时间 / 协议 / 状态 / 延迟 / Token（输入+输出+缓存）/ 成本 / 模型别名 / 上游模型 / 供应商 / 错误；支持按协议、成功与否、关键词筛选；失败行高亮，错误一键复制 |
| **订阅用量** | OpenCode Go / Kimi / 火山方舟 多平台账号管理（添加 / 编辑 / 删除 / 设默认），一键查询全部，每账号独立加载、阈值变色、重置倒计时、快照缓存 |
| **供应商** | 上游供应商 CRUD（协议 OpenAI/Anthropic、BaseURL、超时、权重、绑定环境），每供应商多把密钥管理（加密添加 / 禁用 / 启用 / 删除），密钥池健康状态与冷却展示 |
| **模型路由** | 别名 → 候选目标（供应商 + 模型 + 权重）的编辑，策略选择，启用开关 |
| **网关密钥** | 客户端调用网关的 `gw-` 凭证：新建（明文仅展示一次）/ 复制 / 启停 / 删除 |
| **环境管理** | 命名的出站请求头集合（User-Agent / 厂商头 / Cookie / 鉴权头），克隆 / 编辑 / 删除；覆盖语义（同名替换），传输头保护名单拦截 |
| **系统设置** | 网络（监听地址 / 端口，运行时热重载）、密钥冷却开关、重试退避参数、日志（正文记录开关 / 保留天数 / 落盘开关）、配置导入 / 导出 |
| **缓存管理** | 数据文件信息（数据库 / 主密钥 / 数据目录）、打开目录 / 备份 / VACUUM / 重置全部数据、日志文件（清理过期 / 全部清空） |

---

## 技术栈

- **桌面框架**：Tauri 2 + Rust（workspace 分层：`core` 纯逻辑 / `protocols` 协议适配 / `infra` 基础设施 / `app` 装配）
- **前端**：Vue 3 + TypeScript + Vite + Naive UI + Pinia + Vue Router + ECharts（+ @vicons/ionicons5 图标）
- **后端**：axum（网关 HTTP 服务）+ reqwest（上游客户端）+ tokio（异步运行时）+ tracing（结构化日志）
- **持久化**：SQLite + sqlx（编译期校验 SQL）
- **加密**：AES-256-GCM（业务密钥 / 订阅凭据），主密钥存本地文件
- **平台**：Windows + macOS

---

## 开发运行

需要：Node 20+、Rust（stable）、平台 WebView2（Win）/ WebKit（mac）。

```bash
# 安装依赖（根目录 Tauri CLI + 前端）
npm install
cd ui && npm install && cd ..

# 开发（启动 Tauri 桌面壳 + 热更新前端）
npm run dev
```

首次 Rust 编译较慢（数分钟），之后增量很快。窗口打开后即为本机网关（默认 `127.0.0.1:8787`，可在「系统设置」修改并在运行时热重载，无需重启应用）。

### 仅前端预览（模拟数据，不依赖 Tauri）

```bash
cd ui && npm run dev   # http://localhost:5174，自动回退到 mock 数据
```

### 本地联调 mock 上游（无需真实 API key）

```bash
node scripts/mock-upstream.mjs   # 启动 mock 上游于 http://127.0.0.1:9099（含流式 SSE）
```

把供应商 BaseURL 指到 `http://127.0.0.1:9099` 即可联调网关的透传 / 转换 / 日志 / 用量链路。

---

## 配置上游密钥

启动后在 **供应商** 页点「设置密钥」填入真实上游 key（加密入库）。也可用环境变量在首次启动时 seed：

| 环境变量 | 用途 |
|---|---|
| `OPENAI_API_KEY` | 默认 OpenAI provider 的上游密钥 |
| `OPENAI_BASE_URL` | 默认 provider 的 BaseURL（指向任意 OpenAI 兼容端点） |
| `GATEWAY_KEY` | 默认网关密钥（默认 `gw-dev-123456`） |
| `BAD_BASE_URL` | 仅联调：seed 一个死端口 provider 用于测试故障转移 |
| `KIMI_BASE_URL` | 仅联调：覆盖 Kimi 订阅用量查询地址（默认 `https://api.kimi.com`） |
| `VOLCENGINE_BASE_URL` | 仅联调：覆盖火山方舟用量查询地址（默认 `https://console.volcengine.com`） |

## 让客户端工具接入

把工具的 API 地址指向网关、密钥用网关密钥：

- OpenAI 风格：`base_url=http://127.0.0.1:8787/v1`，`api_key=gw-xxxxx`
- Anthropic 风格：`base_url=http://127.0.0.1:8787`，`x-api-key=gw-xxxxx`

例：
```bash
# OpenAI 风格（模型名即你在「路由」里配置的别名）
curl http://127.0.0.1:8787/v1/chat/completions \
  -H "Authorization: Bearer gw-dev-123456" -H "Content-Type: application/json" \
  -d '{"model":"gpt-4o-mini","messages":[{"role":"user","content":"hi"}]}'

# 拉取可用模型列表（= 已启用的路由别名，Cursor / Cline 等自动发现）
curl http://127.0.0.1:8787/v1/models -H "Authorization: Bearer gw-dev-123456"
```

跨协议（OpenAI 客户端打 Anthropic 上游、反之）由网关自动转换。

## 测试

```bash
cargo test --workspace     # 协议转换 / 路由 / 费用 / 流式 golden 测试
```

测试覆盖：IR 往返转换、OpenAI ⇄ Anthropic 字段映射易错点（tool 消息顺序、reasoning_content 往返、缓存计费归一化）、路由策略（fallback / weighted 分布 / least-used 排序）、故障转移与冷却判定（5xx 可重试 vs 429 走冷却）、指数退避序列、旧库数据迁移幂等。

## 打包发布

```bash
npm run build     # = tauri build：构建前端 + Rust release + 平台安装包
```

产物位于 `src-tauri/target/release/bundle/`：
- Windows：`nsis/*.exe`、`msi/*.msi`
- macOS：`dmg/*.dmg`（需在 macOS 上构建）

> macOS 包需在 macOS 主机上执行；当前环境只能产出 Windows 包。

---

### ⭐ 点亮 Star

如果这个项目对你有帮助，欢迎点一枚 **Star** 支持一下 —— 你的 Star 是持续更新的动力！

[![Star](https://img.shields.io/badge/⭐-Star_这个项目-ffc83d?style=for-the-badge&logo=starship)](../../stargazers)
