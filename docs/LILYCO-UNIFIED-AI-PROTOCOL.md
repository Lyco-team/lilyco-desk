# Lilyco Unified AI Provider & Data Protocol (`lilyco-ai-manifest/v1`)

为了避免在 Rust 后端硬编码耦合各个应用（`moji`、`lyco_music`、`lyblive`、`kuake-studio` 及任意第三方应用），Lilyco Desk 采用 **声明式 TOML Provider 插件架构**。

## 1. 核心原则（遵循 `/lyco_dev`）
- **零代码侵入接入第三方**：在 [`config/providers/`](../config/providers/) 目录丢入一个 `.toml` 文件（或调用 `POST /api/ai/providers/register`），**无需修改 Rust 代码或重启服务**，Agent（Colibri `bonsai-4b` / MiniCPM / 外部 MCP 客户端）即可热加载发现并自主调用。
- **4 种通用可组合原语 (`kind`)**：
  1. `http`：通用 HTTP GET（支持 `{arg}` 模板、`fallback_endpoint`，以及离线时的 `sqlite_db` + `sqlite_query` 只读兜底）。
  2. `cli`：跨平台本地命令行调用（自动查找 PATH / `~/.local/bin` / `.exe`，如 `lyblive`、`chsrc`、`kuake`）。
  3. `sqlite_ro`：只读 SQLite `SELECT` 查询（强制只读打开 + 拒绝任何非 `SELECT` 语句）。
  4. `ocr_image`：通用图像 OCR 共读管线（支持本地路径或阅读器缓存目录，自动走 `Umi-OCR` → `Tesseract` 提取台词供 AI 共读）。

## 2. 统一 AI 发现入口
- `GET /api/ai/manifest`：返回当前推理引擎状态（Colibri `bonsai-4b` `:8000` / 内嵌 `llama.cpp` `:4897`）、所有已加载 Provider 及激活工具列表。
- `GET /api/ai/providers`：列出全部热加载的 Provider 清单。
- `POST /api/ai/providers/register`：运行时注册并持久化新的第三方 TOML Provider。
- `POST /api/ai/tools/{name}/run`：直接调用任意已注册工具（便于测试、脚本或外部 Agent 集成）。

## 3. 预置生态 Provider（全部外置为 TOML）
- `config/providers/moji.toml`：`moji_shelf`（`:8787` + `~/.config/moji/moji.db` 只读兜底）、`moji_read_ocr`（漫画单页 OCR 共读）。
- `config/providers/lyco_music.toml`：`music_search`（Lyco Music 本机服务 + 公共曲库兜底）、`music_lyrics`（歌词共赏）。
- `config/providers/lyblive.toml`：`lyblive_status`（CLI）、`lyblive_danmaku`（`:8769` 弹幕统计）。
- `config/providers/cloud_market.toml`：`weather`、`ip_geo`、`gh_repo`、`chsrc_ls`。
