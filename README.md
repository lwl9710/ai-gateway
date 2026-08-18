<div align="center">

# AIGateway

**一个支持多协议双向转换的本地 AI 网关桌面程序**

任意客户端工具（Claude Code、OpenCode、Cursor、自写脚本…）用统一的 `gw-` 密钥和地址，经网关访问多个上游 AI 服务商，并在 **OpenAI ⇄ Anthropic** 之间双向转换（含流式）。

[能力](#能力) · [快速开始](#开发运行) · [客户端接入](#让客户端工具接入) · [English](README_EN.md)

[![stars](https://img.shields.io/badge/⭐-如果这个项目对你有帮助，点亮一颗 Star-ffc83d?style=for-the-badge&logo=starship)](../../stargazers)

</div>

---

## 预览

| 总览仪表盘 | 请求日志 | 供应商 |
|:---:|:---:|:---:|
| ![总览仪表盘](01.jpg) | ![请求日志](02.jpg) | ![供应商](03.jpg) |

> 双主题（亮/暗）切换，ECharts 图表，实时请求日志与用量/费用统计。

## 能力

| | 非流式 | 流式 |
|---|---|---|
| 同协议（OpenAI→OpenAI / Anthropic→Anthropic） | ✅ 透传 | ✅ 透传 |
| 跨协议（OpenAI ⇄ Anthropic） | ✅ IR 转换 | ✅ 事件转换 |

- 模型别名路由 + 权重/故障转移（候选循环，失败自动冷却/回退）
- 密钥池（AES-256-GCM 加密落盘，主密钥存系统密钥库）
- 用量 / 费用统计（内置主流模型单价，可编辑）
- 配置导入/导出（剥离密钥）

## 技术栈

- **Tauri 2 + Rust**（核心）｜ **Vue 3 + Naive UI + Pinia + ECharts**（前端）｜ **SQLite**
- **平台**：Windows + macOS

## 开发运行

需要：Node 20+、Rust（stable）、平台 WebView2（Win）/ WebKit（mac）。

```bash
# 安装依赖（根目录 Tauri CLI + 前端）
npm install
cd ui && npm install && cd ..

# 开发（启动 Tauri 桌面壳 + 热更新前端）
npm run dev
```

首次 Rust 编译较慢（数分钟），之后增量很快。窗口打开后即为本机网关（默认 `127.0.0.1:8787`）。

### 仅前端预览（模拟数据，不依赖 Tauri）

```bash
cd ui && npm run dev   # http://localhost:5174，自动回退到 mock 数据
```

## 配置上游密钥

启动后在 **供应商** 页点「设置密钥」填入真实 OpenAI key（加密入库）。也可用环境变量在首次启动时 seed：

| 环境变量 | 用途 |
|---|---|
| `OPENAI_API_KEY` | 默认 OpenAI provider 的上游密钥 |
| `OPENAI_BASE_URL` | 默认 provider 的 BaseURL（指向任意 OpenAI 兼容端点） |
| `GATEWAY_KEY` | 默认网关密钥（默认 `gw-dev-123456`） |
| `BAD_BASE_URL` | 仅联调：seed 一个死端口 provider 用于测试故障转移 |

## 让客户端工具接入

把工具的 API 地址指向网关、密钥用网关密钥：

- OpenAI 风格：`base_url=http://127.0.0.1:8787/v1`，`api_key=gw-xxxxx`
- Anthropic 风格：`base_url=http://127.0.0.1:8787`，`x-api-key=gw-xxxxx`

例：
```bash
curl http://127.0.0.1:8787/v1/chat/completions \
  -H "Authorization: Bearer gw-dev-123456" -H "Content-Type: application/json" \
  -d '{"model":"gpt-4o-mini","messages":[{"role":"user","content":"hi"}]}'
```

跨协议（OpenAI 客户端打 Anthropic 上游、反之）由网关自动转换。

## 测试

```bash
cargo test --workspace     # 协议转换 / 路由 / 费用 / 流式 golden 测试
```

## 打包发布

```bash
npm run build     # = tauri build：构建前端 + Rust release + 平台安装包
```

产物位于 `src-tauri/target/release/bundle/`：
- Windows：`nsis/*.exe`、`msi/*.msi`
- macOS：`dmg/*.dmg`、`mas?…`（需在 macOS 上构建）

> macOS 包需在 macOS 主机上执行；当前环境只能产出 Windows 包。

---

<div align="center">

### ⭐ 点亮 Star

如果这个项目对你有帮助，欢迎点一枚 **Star** 支持一下 —— 你的 Star 是持续更新的动力！

[![Star](https://img.shields.io/badge/⭐-Star_这个项目-ffc83d?style=for-the-badge&logo=starship)](../../stargazers)

</div>
