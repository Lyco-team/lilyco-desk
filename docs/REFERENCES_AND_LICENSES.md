# 参考来源与开源许可防火墙清单（References & License Firewall）

> 本清单记录 `Lilyco Desk` 参照的全部上游开源项目、真实仓库地址、许可证状态、我们具体借鉴的设计点，以及**商业发行到 Steam 时的许可隔离策略**。  
> 所有参考仓库均浅克隆在本地 `.gitignore`d 目录 `references/` 下仅供学习与架构对标，**绝不直接混入本仓库源码树**。

---

## 1. 核心参考项目矩阵（全部经 `gh api` 核实，2026-12）

| 模块 | 仓库 | Stars | 最近活跃 | 许可证 | 我们的使用方式（许可防火墙） |
| :--- | :--- | ---: | :--- | :--- | :--- |
| **透明穿透桌宠 + Tauri v2 壳** | [ayangweb/BongoCat](https://github.com/ayangweb/BongoCat) | 25,192 | 2026-12-14 | **Apache-2.0** | **直接参照架构**：Tauri v2 透明无边框置顶窗口、鼠标穿透、全局键鼠监听与多平台打包配置 |
| **机械键盘音效（Rust 主体）** | [hainguyents13/mechvibes](https://github.com/hainguyents13/mechvibes) | 488 | 2026-12-13 | **MIT** | **直接参照 Rust 音频管线**：低延迟按键音频解码、混音与 `config.json` 音效包解析 |
| **双段按键音效（按下+抬起）** | [PyroCalzone/MechVibesPlusPlus](https://github.com/PyroCalzone/MechVibesPlusPlus) | 117 | 2026-12-08 | **MIT** | **兼容其 Key-Down + Key-Up 音效包规范**：同时播放按下（press）与回弹（release）双段真实机械轴声 |
| **按键可视化特效** | [mulaRahul/keyviz](https://github.com/mulaRahul/keyviz) | 9,855 | 2026-12-04 | **GPL-3.0** | **仅参考交互与视觉设计，净室自研**：用 React + CSS 动画基于同一套全局键盘事件自写键帽浮窗，避免 GPL 传染 |
| **跨平台截图与贴图** | [lilyco-42/snow-shot](https://github.com/lilyco-42/snow-shot) (fork of `mg-chao/snow-shot`) | 8,702 | 2026-12-13 | 非标准 MIT | **参考选区截图/贴图/OCR 体验，Rust 净室实现**：使用 MIT/Apache 的 `xcap` + `arboard` + Tauri 置顶贴图窗 |
| **全平台一键换源** | [lilyco-42/chsrc](https://github.com/lilyco-42/chsrc) (fork of `RubyMetric/chsrc`) | 6,932 | 2026-12-09 | **GPL-3.0** | **独立 CLI Sidecar 进程调用**：不静态链接源码，通过外部子进程执行 `chsrc set <target>` 并流式回显结果 |
| **GitHub / Steam 直连加速** | [BeyondDimension/SteamTools](https://github.com/BeyondDimension/SteamTools) (Watt Toolkit) | 28,276 | 2026-12-13 | **GPL-3.0** | **参考 SNI/优选 IP 原理，独立网络诊断插件**：提供合法的 GitHub/Steam 节点测速与本地 Hosts/代理助手，不抄 GPL 代码 |
| **Steam 桌宠与创意工坊标杆** | [LorisYounger/VPet](https://github.com/LorisYounger/VPet) | 7,374 | 2026-12-12 | **Apache-2.0** | **参考产品与创意工坊设计**：数值循环、陪伴反馈、Steam Workshop 目录规范与 Mod 打包标准 |
| **Spine 3.8 桌宠参考** | [isHarryh/Ark-Pets](https://github.com/isHarryh/Ark-Pets) | 1,186 | 2026-12-12 | **GPL-3.0** | **仅参考 Spine 3.8 桌宠交互状态机**；渲染层直接复用我们自己在 `lilyco-arena` 已验证的 Spine 3.8/4.2 双引擎 |
| **进程内 TTS/ASR 语音栈** | [k2-fsa/sherpa-onnx](https://github.com/k2-fsa/sherpa-onnx) | 16,620 | 2026-12-14 | **Apache-2.0** | **动态库 ABI 调用**：纯 Rust 经 `libloading` dlopen 调用 `libsherpa-onnx-c-api.so`（不混入其源码）；模型 Kokoro-82M v1.1-zh（Apache-2.0）、ZipVoice（Apache-2.0）为用户本机可选模型 |
| **中文语音识别 (ASR)** | [QwenAudio/SenseVoice](https://github.com/QwenAudio/SenseVoice) | 9,925 | 2026-12-14 | **MIT** | 通过 sherpa-onnx 调用 SenseVoiceSmall int8 ONNX，用于「听力」转写与方舟语音参考自动学习 |

---

## 2. 本地一键拉取参考源码（供研发对照）

以下命令已全部纳入本地 `references/`（`.gitignore` 隔离，不会提交到本仓库）：

```bash
mkdir -p references && cd references
git clone --depth 1 https://github.com/ayangweb/BongoCat.git
git clone --depth 1 https://github.com/hainguyents13/mechvibes.git
git clone --depth 1 https://github.com/PyroCalzone/MechVibesPlusPlus.git
git clone --depth 1 https://github.com/mulaRahul/keyviz.git
git clone --depth 1 https://github.com/lilyco-42/snow-shot.git
git clone --depth 1 https://github.com/lilyco-42/chsrc.git
```

> 注：`BeyondDimension/SteamTools`（28k★ C# 大型工程）体积较大，仅按需查阅其在线文档与 SNI 代理原理，默认不整库克隆。

---

## 3. Steam 商业发行的 3 条合规红线

1. **主程序许可证纯净（Apache-2.0 / 自研）**：严禁将任何 GPL-3.0 仓库（`keyviz`、`chsrc`、`SteamTools`、`Ark-Pets`）的源代码直接复制进本仓库核心代码。
2. **第三方工具走外部进程插件槽（Sidecar）**：`chsrc` 等 CLI 工具以独立可执行文件/用户可选插件形式通过 `std::process::Command` 调用，主程序与其完全解耦。
3. **内置素材 100% 原创/合规**：Steam 上架包仅内置原创 Spine 角色与开源/自录机械轴音效；第三方 IP（如明日方舟等）仅支持玩家通过本地文件夹或 Steam 创意工坊自行加载。
