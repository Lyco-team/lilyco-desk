# Lilyco Desk — 项目立案书（Project Charter）

> **仓库**：`https://github.com/Lyco-team/lilyco-desk`  
> **定位**：面向 Steam 买断制（28–36 元，首发折后 22 元）+ 创意工坊 UGC 的「六合一二次元桌面效率搭子」  
> **状态**：M0 正式立案与参考架构调研完成（2026-12-14）

---

## 1. 一句话愿景与差异化壁垒

> **把「Spine 桌面挂机桌宠 + MechVibes++ 按下/抬起双段机械键盘音效 + Keyviz 按键特效浮窗 + 跨平台剪贴板/截图贴图 + `chsrc` 一键换源 + GitHub/Steam 直连加速」融合为一个 ~15MB 的 Rust + Tauri v2 轻量桌面神器。**

### 为什么比普通桌宠或网页游戏更能赚钱？
1. **100% 高频刚需留存**：普通卖萌桌宠 3 天就被卸载；而只要你在电脑前打字、写代码、截图、复制、拉取 GitHub，**每一秒都在触发桌宠敲击互动 + 机械键盘音效 + 按键浮窗 + 挂机能量收菜**。
2. **定价与 ROI 跃升**：
   - 现金投入极低（Steam 上架费 $100 + 3 个原创高颜值 Spine 角色美术 ≈ 1,700–7,000 元）；
   - 六合一实用价值支撑 **28–36 元 Steam 买断价**（每份净到手 ~10–15 元）；
   - 科技区 + 游戏区 + 桌搭区（B 站 / 小红书 / V2EX）天然自带传播标题；
   - **Steam 创意工坊零版权风险**：本体只自带 3–4 个 100% 原创 Spine 形象与开源音效包；第三方二次元角色/键帽皮肤/音效包全由玩家在创意工坊或本地目录自发分享热加载。

---

## 2. 六大核心功能模块（统一运行在一个 Rust + Tauri v2 壳内）

```mermaid
flowchart TB
  subgraph Overlay["Tauri v2 透明置顶穿透窗口 (Apache-2.0 架构)"]
    Pet["Spine 3.8 / 4.2 双引擎桌宠 + 底部挂机牧场/番茄钟"]
    Keyviz["Keyviz 风格按键可视化浮窗（支持创意工坊键帽皮肤）"]
    Pin["SnowShot 风格置顶贴图浮窗"]
  end

  subgraph CoreRust["Rust 原生核心服务 (MIT / Apache-2.0)"]
    Hook["全局键鼠事件监听 (rdev / device_query)"]
    Audio["MechVibes++ 双段音效引擎 (Key-Down + Key-Up 零延迟混音)"]
    Clip["跨平台剪贴板历史 (arboard) + 截图 (xcap)"]
    Workshop["Steam Workshop (ISteamUGC) + 本地 Mod 目录热扫描"]
  end

  subgraph Sidecar["GPL 隔离外部 CLI 插件槽（独立进程调用，无传染风险）"]
    Chsrc["chsrc 一键测速换源 (pip/npm/cargo/docker/brew)"]
    Accel["GitHub / Steam 优选 IP 直连测速与本地加速"]
  end

  Hook --> Audio
  Hook --> Keyviz
  Hook --> Pet
  Clip --> Pin
  CoreRust -. "外部进程调用" .-> Sidecar
```

---

## 3. 里程碑规划（M0–M4）

| 阶段 | 目标 | 硬性验收标准（DoD） |
| :--- | :--- | :--- |
| **M0 立案与参考归档** | 明确商业模型、许可防火墙、克隆全部参考仓库到本地研究 | `docs/PROJECT_CHARTER.md` 与 `docs/REFERENCES_AND_LICENSES.md` 落库；参考源码克隆至 `.gitignore`d `references/` |
| **M1 桌宠 + 音效 + 按键浮窗 MVP** | Tauri v2 透明置顶穿透窗口 + Spine 3.8/4.2 桌宠 + MechVibes++ 按下/抬起音效 + Keyviz 按键特效 + 全局敲键攒挂机能量 | Linux/Windows 实机打字实时出声、按键浮窗跟手、桌宠同步互动、空闲区域鼠标穿透正常 |
| **M2 效率工具套件** | 跨平台剪贴板历史 + 截图贴图浮窗 + 番茄钟/底部挂机收菜 | 复制文本/图片可回溯粘贴；快捷键截图并置顶贴在桌面；挂机金币可解锁装饰 |
| **M3 极客插件槽（Sidecar）** | 面板内一键调用 `chsrc` 换源 + GitHub/Steam 优选 IP 测速直连 | 独立子进程执行、实时回显测速日志、主程序保持 100% Apache-2.0/MIT 纯净 |
| **M4 Steamworks & 创意工坊** | 接入 `steamworks-rs` (`ISteamUGC`) + `tauri-plugin-steam-overlay-surface` + 3 套原创 Spine 角色 | Steam Shift+Tab 覆盖层正常；订阅创意工坊 Mod 后免重启热加载角色/音效/键帽皮肤 |
