# Colibri 理念在端侧 ASR + TTS 语音栈的落地架构（零 Python 运行时）

> 目标：解决中文 TTS 机械感、数字/多音字读错，并让 AI 具备「👂 听力」与「音色自动学习」能力。
> 架构对标 [JustVugg/colibri](https://github.com/JustVugg/colibri)：**热模型常驻 RAM、低优先级零干扰、纯 Rust/C++ 零 Python 运行时、优雅降级**。

## 1. 逻辑链路

```
用户文本 / AI 回复
   │
   ├─ normalize_zh_text()  (Rust 纯文本规范化)
   │    2026年 → 二零二六年 · 2025-06-18 → 二零二五年六月十八日
   │    2点30分 → 二点三十分 · 3.5 → 三点五 · 12.5% → 百分之十二点五
   │    18601200909 → 逐位读 · ℃ → 摄氏度
   │
   ├─ split_chunks() (按句切分，防长句音色崩塌)
   │
   ├─ TTS 后端选择 (POST /api/tts/speak, backend=auto|kokoro|zipvoice|zonos)
   │    ① Kokoro-82M v1.1-zh 进程内推理（103 音色，含 55 中文女声 + 45 中文男声）
   │       + number-zh.fst 规则 FST + 24 kHz WAV
   │    ② ZipVoice distill-int8 零样本克隆（用本地缓存的明日方舟语音参考）
   │    ③ ZONOS3-Mini GGML sidecar (:8001, 向后兼容)
   │    ④ 失败 → SidecarUnavailable → 前端 Web Speech API 兜底
   │
   ├─ POST /api/tts/reference/learn
   │    下载 torappu.prts.wiki 官方中文 MP3 → ffmpeg 16k mono WAV
   │    → SenseVoice int8 自动转写 transcript
   │    → local_ark_cache/<char_id>/voices/cn/reference_cn.json（仅本地学习，不入发行包）
   │
   └─ POST /api/asr/transcribe · /api/asr/transcribe-url
        SenseVoiceSmall-int8 (zh/yue/en/ja/ko, ITN, 情感/事件标签) → 文本 + 时长 + RTF
```

## 2. Colibri 理念 1:1 映射

| Colibri (LLM) 核心理念 | Lilyco Desk 语音栈实现 |
|---|---|
| **稀疏低激活算力** | Kokoro-82M 小模型 CPU 4 线程 RTF≈0.24–0.30；ZipVoice int8 蒸馏 4 步流匹配 RTF≈0.3–0.8 |
| **热驻留 RAM + 冷 mmap** | 模型懒加载：首次调用才 `dlopen` + `SherpaOnnxCreateOfflineTts`，之后常驻进程，未用零占用 |
| **纯 Rust/C++ 零 Python 运行时** | `crates/desk-tools/src/sherpa.rs` 通过 `libloading` 直接调用 `libsherpa-onnx-c-api.so` C API（`#[repr(C)]` + ABI 单元测试断言），不依赖 Python/venv |
| **零干扰调度** |推理在 `tokio::task::spawn_blocking` 中执行，线程内 `libc::setpriority(PRIO_PROCESS, 0, 19)`；ZONOS3 仍走 `nice -n 19 ionice -c 3` |
| **优雅降级** | Kokoro → ZipVoice → ZONOS3 HTTP → 前端 Web Speech API，逐级兜底，任一环缺失不崩溃 |

## 3. 调研结论（2026-12 实测 & 许可核实）

| 候选 | 真实仓库 | Stars | 最近活跃 | 许可证 | 结论 |
| :--- | :--- | ---: | :--- | :--- | :--- |
| **sherpa-onnx** | [k2-fsa/sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) | 16,620 | 2026-12-14 | Apache-2.0 | **采用**：单 C API 同时承载 Kokoro / ZipVoice / SenseVoice，本机已有 2.0.1 动态库 |
| **Kokoro-82M v1.1-zh** | [hexgrad/kokoro](https://github.com/hexgrad/kokoro) | 10,802 | 2025-08-06 | Apache-2.0 | **采用默认离线 TTS**：103 音色，中文数字 FST 后回环 ASR 完全一致，RTF 0.25 |
| **ZipVoice** | [k2-fsa/ZipVoice](https://github.com/k2-fsa/ZipVoice) | 1,126 | 2025-12-02 | Apache-2.0 | **采用零样本克隆**：配合 Rust 数字规范化 + 48 字分句后，阿米娅参考音 ASR 100% 匹配 |
| **SenseVoice** | [QwenAudio/SenseVoice](https://github.com/QwenAudio/SenseVoice) | 9,925 | 2026-12-14 | MIT | **采用 ASR**：int8 229MB，中文转写 RTF≈0.02–0.08，自带 ITN/情感/事件 |
| **ZONOS3-Mini** | [Zyphra/ZONOS3-Mini](https://github.com/Zyphra/ZONOS3-Mini) | 448 | 2026-12-14 | MIT | **保留兜底**：本机未构建 GGML 产物，中文机械感为原问题，不再作为默认 |
| edge-tts | [rany2/edge-tts](https://github.com/rany2/edge-tts) | 12,821 | 2026-12-08 | 非标准（微软服务条款） | 不内置为默认：依赖云服务且许可不适配离线桌面发行 |
| Piper | [rhasspy/piper](https://github.com/rhasspy/piper) | 11,347 | 2025-08-26 | MIT | 不选：此前实测中文 CER 0.105、1 个音色，机械感更重 |
| MeloTTS | [myshell-ai/MeloTTS](https://github.com/myshell-ai/MeloTTS) | 7,749 | 2024-12-24 | MIT | 不选：中文 CER 0.360 且吞数字 |
| FunASR | [modelscope/FunASR](https://github.com/modelscope/FunASR) | 21,309 | 2026-12-14 | MIT | 不选为运行时：依赖 Python/PyTorch，SenseVoice ONNX 已覆盖 |

## 4. 明日方舟语音参考自动学习

- 官方语音 URL 模板（2026-12-15 实测 HTTP 200）：
  `https://torappu.prts.wiki/assets/audio/voice_{cn,jp,en,kr}/{char_id}/{lang}_{NNN}.mp3`
- 干员 ID 来源：`char_id` 如 `char_002_amiya`、`char_103_angel`、`char_350_surtr`。
- 自动学习流程（`POST /api/tts/reference/learn`）：
  1. 下载 MP3 到 `local_ark_cache/<char_id>/voices/<lang>/<clip>.mp3`；
  2. `ffmpeg` 转 16kHz 单声道 WAV（读缓存跳过重复下载）；
  3. SenseVoice int8 自动转写每段台词（含标点/ITN）；
  4. 选 2.0–10.0s 且转写非空的最优片段作为 ZipVoice 参考；
  5. 写入 `reference_<lang>.json`，`/api/tts/speak` 指定 `backend=zipvoice` + `char_id` 即可零样本克隆。
- **合规红线**：明日方舟音频属第三方 IP，`local_ark_cache/` 已在 `.gitignore` 中，仅用户本机学习使用，不随 Steam 发行包分发（见 `docs/REFERENCES_AND_LICENSES.md`）。

## 5. 实测数据（CPU 4 线程，Rust 进程内调用）

| 链路 | 输入 | 输出/耗时 |
|---|---|---|
| Kokoro TTS（`zf_002`） | 「博士，现在是2026年12月15日凌晨2点30分，外面气温3.5度，价格是123元。」 | 12.2s 音频，RTF≈0.25，ASR 回环数字/日期/小数全对 |
| ZipVoice 零样本（阿米娅 `cn_001` 参考） | 「博士，晚上好。今天的任务已经全部完成了，一起去休息吧。」 | 5.09s 音频，总耗时 2.6s，ASR 回环 100% 一致 |
| SenseVoice ASR | 10.2s Kokoro 音频 | 耗时 ≈1.0s（首帧含加载），RTF 0.08；热身后 5.09s 音频仅 0.10s（RTF 0.02） |
| 方舟自动学习 | Amiya cn_001..003 | 下载 3 段 + 自动转写 3 段，零跳过；参考文本「博士，您工作辛苦了。」 |

## 6. API 一览（OpenAPI 3.1 自动注册）

| Method | Path | 说明 |
|---|---|---|
| GET | `/api/tts/status` | 进程内语音栈状态（runtime/Kokoro/ZipVoice/SenseVoice/参考片段/规范化规则） |
| GET | `/api/tts/diagnostics` | 模型路径与 `dlopen` 运行时诊断 |
| POST | `/api/tts/speak` | 合成 WAV（`backend=auto|kokoro|zipvoice|zonos`，`sid`/`char_id`/`voice`/`speed`） |
| POST | `/api/tts/speak/meta` | 返回归一化文本、采样率、时长、RTF 与 base64 WAV |
| GET | `/api/tts/reference?char_id=` | 已学习的方舟语音参考列表与当前参考 |
| POST | `/api/tts/reference/learn` | 下载 + ASR 自动转写 + 持久化参考音色 |
| GET | `/api/asr/status` | SenseVoice ASR 可用性 |
| POST | `/api/asr/transcribe` | base64 WAV/MP3 → 文本、语言、情感、事件、RTF |
| POST | `/api/asr/transcribe-url` | 音频 URL → 转写文本 |

## 7. 外置配置（`config/voice.toml`）与环境变量

所有模型文件名、候选路径、PRTS URL 模板、门限（字数/分句/时长/limit/speed clamp/线程数/nice 级别）、
数字规范化参数与展示文案均外置在 `config/voice.toml`，由 `desk-core::config::VoiceConfig` 强类型反序列化
（`#[serde(deny_unknown_fields)]`，嵌入兜底 + 进程级 `OnceLock` 缓存），运维调参无需重新编译 Rust。

- `voice.toml [paths].*_env` 指定的环境变量名可覆盖对应路径：
  - `LYLI_TTS_MODEL_DIR`：TTS 模型根目录（默认 `~/work/lilyco-tts/models`，其次 `~/tts-lab/models`）
  - `SENSEVOICE_MODEL_DIR`：SenseVoice ONNX 目录（默认 `~/.dsh/speech-to-text/sensevoice/models/sensevoice-onnx`）
  - `SHERPA_ONNX_LIB` / `SHERPA_ONNX_LIB_DIR`：`libsherpa-onnx-c-api.so` 路径（默认按 `[paths].lib_candidates` 通配探测）
  - `SHERPA_NUM_THREADS`：推理线程数（默认 `[ffi].default_threads=4`，上限 `max_threads=16`）
  - `ZONOS3_GGML_DIR` / `TTS_API_URL`：ZONOS3-Mini 兜底 sidecar 配置
- 前端所有文案（含语音栈面板）均由 `config/desk.toml [i18n.zh-CN]/[i18n.en-US]` 下发，`web/src/i18n.tsx` 提供
  `useI18n()` 与 `{placeholder}` 插值，桌面与移动端均支持语言切换且不丢失状态。
