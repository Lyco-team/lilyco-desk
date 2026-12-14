# Colibri 理念在端侧 TTS 上的落地架构（`ZONOS3-Mini` GGML + 零干扰网关）

## 1. Colibri 核心理念如何 1:1 映射到 TTS？
| Colibri (LLM) 核心理念 | ZONOS3-Mini (`servers/ggml`) TTS 对应实现 |
|---|---|
| **稀疏 MoE 低激活算力**（只算少量专家） | **11 层 Gated DeltaNet + Top-2/64 稀疏 MoE**（总参 800M，每 token 仅激活 **0.1B**） |
| **热专家驻留 RAM + 冷专家 NVMe `mmap` 流式** | **`backbone-ptq.gguf`（仅 0.66 GB，Q4_0 专家 / Q8_0 Mixer）** 原生 `mmap` 映射，绝不爆内存 |
| **纯 C/C++/Rust 零 Python 运行时** | `zonos3.cpp` (C++/GGML) + `zyphra-textnorm` (Rust)，无需 Python / PyTorch 即可跑 44.1 kHz 音色克隆 |
| **随身助手零干扰调度** | Lilyco Desk 以 `nice -n 19 ionice -c 3` 拉起在 `127.0.0.1:8001`，支持一键休眠释放内存，未启动时自动降级浏览器 `Web Speech API` |

## 2. 本机一键构建 `ZONOS3-Mini` (`servers/ggml`)
```bash
git clone --depth 1 https://github.com/Zyphra/ZONOS3-Mini ~/work/ZONOS3-Mini
cd ~/work/ZONOS3-Mini
git submodule update --init --depth 1 servers/ggml/ggml third_party/zyphra-textnorm
cd servers/ggml
cmake -B build -DCMAKE_BUILD_TYPE=Release && cmake --build build -j
# 下载仅 0.66 GB 稀疏 MoE 主干 + 轻量解码器 + 声纹编码器（支持 HF-Mirror）
HF_ENDPOINT=https://hf-mirror.com hf download Zyphra/ZONOS3-Mini \
  gguf/backbone-ptq.gguf gguf/zac-keep2.gguf gguf/spk-encoder.gguf --local-dir .
```
完成后，在 Lilyco Desk「大脑与生态」点击 **「▶ 低优先级启动 ZONOS3」** 即可无缝切换至 44.1 kHz 零样本角色音色克隆朗读（并自动联动 **「👂 听力」** 人类感官开关）。
