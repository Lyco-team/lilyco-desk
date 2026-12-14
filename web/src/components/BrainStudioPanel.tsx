import React, { useCallback, useEffect, useRef, useState } from "react";
import {
  Brain,
  Calendar,
  CheckCircle2,
  Circle,
  Database,
  Package,
  Plus,
  Send,
  Square,
  Wrench,
} from "lucide-react";
import {
  BrainMemory,
  BrainSchedule,
  BrainStatus,
  MarketToolSpec,
  ProfileEntry,
  ProviderManifestSummary,
  SecretsStatus,
  TtsStatus,
  learnVoiceReference,
  downloadMiniCpmGguf,
  fetchAiProviders,
  fetchBrainMemories,
  fetchBrainProfile,
  fetchBrainSchedules,
  fetchBrainStatus,
  fetchSecretsStatus,
  fetchToolMarket,
  fetchTtsStatus,
  installMarketTool,
  launchColibriEngine,
  launchEmbeddedLlama,
  launchZonosTts,
  openKuakeLogin,
  registerCustomTool,
  saveBrainSecrets,
  speakWithTtsFallback,
  stopAllTtsPlayback,
  stopColibriEngine,
  stopZonosTts,
  toggleBrainSchedule,
  triggerAmbientCompanion,
} from "../api/client";
import {
  Callout,
  DotMatrixLoader,
  HarnessSseTurn,
  type HarnessHumanUsage,
  type HarnessToolCallItem,
  type HarnessTurnUsage,
  useHarnessSseStream,
} from "@lyco-team/lilyco-ui/openui";

interface CompletedTurnRecord {
  id: string;
  prompt: string;
  content: string;
  tools: HarnessToolCallItem[];
  usage?: HarnessTurnUsage;
  memoryId?: number | null;
}

interface BrainStudioPanelProps {
  isEn: boolean;
}

const HUMAN_TOOL_PRESETS = [
  { id: "vision", label: "👁 视力" },
  { id: "hearing", label: "👂 听力" },
  { id: "touch", label: "✋ 触觉键鼠" },
  { id: "thinking", label: "🧠 思考" },
  { id: "knowledge_refs", label: "📚 百科/梗参考" },
] as const;

const QUICK_PROMPTS = [
  "看看我 Moji 书架有哪些漫画",
  "帮我用 OCR 一起看看孤独小姐第 2 页画了什么",
  "帮我挑首周杰伦的歌",
  "帮我查一下夜曲的歌词",
  "现在几点了",
  "帮我看看夸克网盘的内容，找一下我的营业执照",
];

export const BrainStudioPanel: React.FC<BrainStudioPanelProps> = ({ isEn }) => {
  const [status, setStatus] = useState<BrainStatus | null>(null);
  const [secrets, setSecrets] = useState<SecretsStatus | null>(null);
  const [kuakeCookieInput, setKuakeCookieInput] = useState("");
  const [tursoUrlInput, setTursoUrlInput] = useState("");
  const [tursoTokenInput, setTursoTokenInput] = useState("");
  const [llmBusy, setLlmBusy] = useState<string | null>(null);
  const [vaultToast, setVaultToast] = useState<string | null>(null);
  const [memories, setMemories] = useState<BrainMemory[]>([]);
  const [schedules, setSchedules] = useState<BrainSchedule[]>([]);
  const [marketTools, setMarketTools] = useState<MarketToolSpec[]>([]);
  const [profiles, setProfiles] = useState<ProfileEntry[]>([]);
  const [providers, setProviders] = useState<ProviderManifestSummary[]>([]);
  const [ttsStatus, setTtsStatus] = useState<TtsStatus | null>(null);
  const [voiceLearnBusy, setVoiceLearnBusy] = useState<string | null>(null);
  const [voiceLearnedText, setVoiceLearnedText] = useState<string | null>(null);
  const [turnHistory, setTurnHistory] = useState<CompletedTurnRecord[]>([]);
  const [activePrompt, setActivePrompt] = useState("");
  const [humanTools, setHumanTools] = useState<string[]>([
    "vision",
    "hearing",
    "touch",
    "thinking",
    "knowledge_refs",
  ]);
  const [activeHumanUsage, setActiveHumanUsage] = useState<HarnessHumanUsage | undefined>(undefined);
  const firstKeyAtRef = useRef<number | null>(null);
  const lastAiDoneAtRef = useRef<number | null>(null);
  const [newToolName, setNewToolName] = useState("");
  const [newToolKind, setNewToolKind] = useState<"http" | "cli">("http");
  const [newToolDesc, setNewToolDesc] = useState("");
  const [newToolEndpoint, setNewToolEndpoint] = useState("");
  const [memQuery, setMemQuery] = useState("");
  const [prompt, setPrompt] = useState("");
  const [endpoint, setEndpoint] = useState("");
  const [model, setModel] = useState("");
  const sse = useHarnessSseStream();
  const busy = sse.streaming;
  const err = sse.error;

  const reloadAll = useCallback(async (q = "") => {
    try {
      const [st, sec, mems, scheds, mkt, profs, provs, tts] = await Promise.all([
        fetchBrainStatus(),
        fetchSecretsStatus(),
        fetchBrainMemories(q),
        fetchBrainSchedules(),
        fetchToolMarket(),
        fetchBrainProfile(),
        fetchAiProviders(),
        fetchTtsStatus(),
      ]);
      setStatus(st);
      setSecrets(sec);
      setMemories(mems);
      setSchedules(scheds);
      setMarketTools(mkt);
      setProfiles(profs);
      setProviders(provs);
      setTtsStatus(tts);
      setEndpoint((prev) => prev || st.minicpm_endpoint);
      setModel((prev) => prev || st.minicpm_model);
    } catch {
      /* backend starting */
    }
  }, []);

  useEffect(() => {
    void reloadAll();
  }, [reloadAll]);

  const lastSpokenRef = useRef<string>("");

  // Auto-speak completed AI reply when Human `👂 听力` tool is enabled
  useEffect(() => {
    if (!sse.streaming && sse.content && humanTools.includes("hearing")) {
      if (sse.content !== lastSpokenRef.current) {
        lastSpokenRef.current = sse.content;
        void speakWithTtsFallback(sse.content);
      }
    }
  }, [sse.streaming, sse.content, humanTools]);

  useEffect(() => {
    if (!humanTools.includes("hearing")) {
      stopAllTtsPlayback();
    }
  }, [humanTools]);

  const handleAsk = async (text: string, isQuickPrompt = false) => {
    const clean = text.trim();
    if (!clean) return;
    const now = performance.now();
    const composeMs = isQuickPrompt
      ? 250
      : Math.max(200, now - (firstKeyAtRef.current ?? now - 1000));
    const replyLatencyMs =
      lastAiDoneAtRef.current !== null ? Math.max(0, now - lastAiDoneAtRef.current) : undefined;
    const chars = clean.length;
    const estTokens = Math.max(1, Math.round(chars / 1.5));
    const humanMetrics: HarnessHumanUsage = {
      chars,
      tokens: estTokens,
      composeMs,
      tokensPerSec: estTokens / (composeMs / 1000),
      charsPerMin: Math.round((chars / (composeMs / 1000)) * 60),
      replyLatencyMs,
    };
    firstKeyAtRef.current = null;

    if (sse.content || sse.tools.length > 0) {
      setTurnHistory((prev) => [
        {
          id: `${Date.now()}`,
          prompt: activePrompt || "上一轮对话",
          content: sse.content,
          tools: sse.tools,
          usage: sse.usage ? { ...sse.usage, human: activeHumanUsage } : activeHumanUsage ? { human: activeHumanUsage } : undefined,
          memoryId: sse.memoryId,
        },
        ...prev.slice(0, 7),
      ]);
    }
    setActivePrompt(clean);
    setActiveHumanUsage(humanMetrics);
    setPrompt("");
    await sse.startStream("/api/brain/chat/stream", {
      prompt: clean,
      minicpm_endpoint: endpoint || undefined,
      minicpm_model: model || undefined,
      human_tools: humanTools.map(
        (id) => HUMAN_TOOL_PRESETS.find((p) => p.id === id)?.label ?? id
      ),
    });
    lastAiDoneAtRef.current = performance.now();
    await reloadAll(memQuery);
  };

  return (
    <section className="animate-panel space-y-8">
      <header className="flex flex-wrap items-end justify-between gap-4">
        <div>
          <p className="text-xs font-medium tracking-wider text-[var(--moji-muted)] uppercase">
            MINICPM EDGE AGENT · KUAKE CLI · OCR · TURSODB / SQLITE FTS5 MEMORY
          </p>
          <h1 className="mt-1 text-[28px] font-semibold tracking-[-0.03em]">
            {isEn ? "MiniCPM Edge Brain & Memory" : "端侧小模型大脑与仿人脑记忆索引"}
          </h1>
        </div>
        <div className="flex flex-wrap items-center gap-2 text-xs">
          <span className="moji-pill-btn inline-flex items-center gap-1.5 px-3 py-1.5">
            <span
              className={`h-2 w-2 rounded-full ${
                status?.minicpm_online ? "bg-emerald-500" : "bg-amber-400"
              }`}
            />
            {status?.minicpm_online
              ? `${status.active_engine || status.minicpm_model} 在线`
              : "本地工具编排就绪（可一键启动 Colibri / MiniCPM）"}
          </span>
          <a
            href="/api/ai/manifest"
            target="_blank"
            rel="noreferrer"
            className="moji-pill-btn inline-flex items-center gap-1.5 px-3 py-1.5 font-mono"
          >
            AI Manifest ↗
          </a>
          <span className="moji-pill-btn inline-flex items-center gap-1.5 px-3 py-1.5">
            <Database className="h-3.5 w-3.5" />
            {status?.turso_synced ? "TursoDB + FTS5 已同步" : `SQLite FTS5 (${status?.memory_count ?? 0} 记忆)`}
          </span>
        </div>
      </header>

      {/* Main Agent Command Bar (Moji Pill Style) */}
      <div className="moji-card space-y-4 p-5">
        <form
          onSubmit={(e) => {
            e.preventDefault();
            void handleAsk(prompt);
          }}
          className="moji-search-pill flex items-center gap-2 py-1 pr-1.5 pl-4"
        >
          <Brain className="h-4 w-4 shrink-0 text-[var(--moji-muted)]" />
          <input
            value={prompt}
            onChange={(e) => {
              const v = e.target.value;
              if (v.length > 0 && firstKeyAtRef.current === null) {
                firstKeyAtRef.current = performance.now();
              } else if (v.length === 0) {
                firstKeyAtRef.current = null;
              }
              setPrompt(v);
            }}
            placeholder="例如：帮我看看夸克网盘的内容，找一下我的营业执照并 OCR 提取信息..."
            className="min-h-10 min-w-0 flex-1 bg-transparent text-sm text-[var(--moji-text)] outline-none placeholder:text-[var(--moji-muted)]"
          />
          {busy ? (
            <button
              type="button"
              onClick={sse.abort}
              className="inline-flex min-h-9 items-center gap-1.5 rounded-full bg-rose-600 px-4 text-xs font-semibold text-white transition hover:opacity-90"
            >
              <Square className="h-3 w-3" />
              <span>停止</span>
            </button>
          ) : (
            <button
              type="submit"
              disabled={!prompt.trim()}
              className="inline-flex min-h-9 items-center gap-1.5 rounded-full bg-[var(--moji-text)] px-4 text-xs font-semibold text-[var(--moji-rail)] transition hover:opacity-90 disabled:opacity-40"
            >
              <Send className="h-3.5 w-3.5" />
              <span>流式执行</span>
            </button>
          )}
        </form>

        <div className="flex flex-wrap items-center gap-1.5 text-[11px]">
          <span className="font-mono text-[var(--moji-muted)]">人类已启用工具：</span>
          {HUMAN_TOOL_PRESETS.map((ht) => {
            const active = humanTools.includes(ht.id);
            return (
              <button
                key={ht.id}
                type="button"
                onClick={() =>
                  setHumanTools((prev) =>
                    prev.includes(ht.id) ? prev.filter((x) => x !== ht.id) : [...prev, ht.id]
                  )
                }
                className={`rounded-full border px-2.5 py-0.5 font-mono transition ${
                  active
                    ? "border-emerald-500/40 bg-emerald-500/10 text-emerald-600 dark:text-emerald-400"
                    : "border-[var(--moji-line)] bg-[var(--moji-inset)] text-[var(--moji-muted)] line-through opacity-60"
                }`}
              >
                {ht.label}
              </button>
            );
          })}
        </div>

        <div className="flex flex-wrap gap-1.5">
          {QUICK_PROMPTS.map((q) => (
            <button
              key={q}
              type="button"
              disabled={busy}
              onClick={() => void handleAsk(q, true)}
              className="moji-pill-btn px-3 py-1.5 text-xs"
            >
              {q}
            </button>
          ))}
        </div>

        {err && <Callout variant="danger" title="执行失败" description={err} />}

        {(sse.streaming || sse.content || sse.tools.length > 0) && (
          <HarnessSseTurn
            title={
              activePrompt
                ? `Lilyco Harness · ${activePrompt.slice(0, 36)}`
                : "Lilyco Harness · 端侧流式推理"
            }
            statusText={sse.statusText}
            content={sse.content}
            streaming={sse.streaming}
            tools={sse.tools}
            usage={
              sse.usage || activeHumanUsage
                ? { ...(sse.usage ?? {}), human: activeHumanUsage }
                : undefined
            }
            memoryId={sse.memoryId}
          />
        )}

        {/* Essential Live Telemetry & Semantic Profile + Hot-Loaded TOML Providers Strip */}
        {(profiles.length > 0 || providers.length > 0) && (
          <div className="grid gap-3 border-t border-[var(--moji-line)] pt-3 sm:grid-cols-2">
            <div className="rounded-xl border border-[var(--moji-line)] bg-[var(--moji-canvas)] p-3 text-xs">
              <div className="mb-1.5 font-mono text-[11px] font-semibold text-[var(--moji-muted)]">
                长期用户画像记忆 ({profiles.length})
              </div>
              {profiles.length === 0 ? (
                <p className="text-[11px] text-[var(--moji-muted)]">
                  直接告诉阿米娅你的常住地或偏好（如「记住我在合肥」），将永久沉淀于此。
                </p>
              ) : (
                <div className="flex flex-wrap gap-1.5">
                  {profiles.map((p) => (
                    <span
                      key={p.key}
                      className="rounded-full border border-[var(--moji-line)] bg-[var(--moji-inset)] px-2.5 py-0.5 font-mono text-[11px]"
                    >
                      <span className="text-[var(--moji-muted)]">{p.key}:</span> {p.value}
                    </span>
                  ))}
                </div>
              )}
            </div>
            <div className="rounded-xl border border-[var(--moji-line)] bg-[var(--moji-canvas)] p-3 text-xs">
              <div className="mb-1.5 font-mono text-[11px] font-semibold text-[var(--moji-muted)]">
                热加载 TOML Providers ({providers.length} · config/providers/)
              </div>
              <div className="flex flex-wrap gap-1.5">
                {providers.map((prov) => (
                  <span
                    key={prov.id}
                    className="rounded-full border border-[var(--moji-line)] bg-[var(--moji-inset)] px-2.5 py-0.5 font-mono text-[11px]"
                    title={prov.description}
                  >
                    {prov.id} · {prov.tools.length} tools
                  </span>
                ))}
              </div>
            </div>
          </div>
        )}

        {/* Historical Harness Turns (ToolCallTree + tok/s TurnUsagePanel preserved per turn) */}
        {turnHistory.length > 0 && (
          <details className="rounded-xl border border-[var(--moji-line)] bg-[var(--moji-inset)] p-3 text-xs">
            <summary className="cursor-pointer font-mono font-semibold text-[var(--moji-muted)]">
              本次会话历史工具调用与 tok/s 回溯 ({turnHistory.length} 轮)
            </summary>
            <div className="mt-3 space-y-3">
              {turnHistory.map((turn) => (
                <HarnessSseTurn
                  key={turn.id}
                  title={`问：${turn.prompt}`}
                  content={turn.content}
                  streaming={false}
                  tools={turn.tools}
                  usage={turn.usage}
                  memoryId={turn.memoryId}
                />
              ))}
            </div>
          </details>
        )}

        {/* Dual Engine Switcher: Colibri bonsai-4b (1.4GB low-priority) vs Embedded llama.cpp MiniCPM (254MB) */}
        <div className="space-y-3 border-t border-[var(--moji-line)] pt-3">
          <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
            <span className="font-medium">
              随身零干扰双引擎（Colibri `bonsai-4b` 1.4GB 高智商 · 内嵌 `MiniCPM4-0.5B` 254MB 极省电）
            </span>
            <div className="flex flex-wrap items-center gap-1.5">
              <button
                type="button"
                disabled={llmBusy !== null}
                onClick={async () => {
                  setLlmBusy("正在以低优先级 (nice -n 19) 启动 Colibri bonsai-4b (:8000)...");
                  setVaultToast(null);
                  try {
                    await launchColibriEngine();
                    setEndpoint("http://127.0.0.1:8000/v1/chat/completions");
                    setModel("bonsai-4b");
                    window.setTimeout(() => void reloadAll(memQuery), 1500);
                    setVaultToast("已低优先级拉起 Colibri bonsai-4b (:8000)，仅占 ~1.4GB 内存！");
                  } catch (e) {
                    setVaultToast(String(e));
                  } finally {
                    setLlmBusy(null);
                  }
                }}
                className="rounded-full bg-[var(--moji-text)] px-3.5 py-1 text-xs font-semibold text-[var(--moji-rail)] disabled:opacity-40"
              >
                {status?.colibri_online ? "✓ Colibri bonsai-4b 在线" : "▶ 低优先级启动 Colibri (4B)"}
              </button>
              {status?.colibri_online && (
                <button
                  type="button"
                  disabled={llmBusy !== null}
                  onClick={async () => {
                    await stopColibriEngine();
                    setEndpoint("http://127.0.0.1:4897/v1/chat/completions");
                    setModel("MiniCPM4-0.5B-Q4_K_M");
                    window.setTimeout(() => void reloadAll(memQuery), 800);
                    setVaultToast("Colibri 已休眠并释放 1.4GB 内存，已无缝切回极省电 MiniCPM！");
                  }}
                  className="moji-pill-btn px-3 py-1 text-xs font-medium"
                >
                  💤 休眠释放内存
                </button>
              )}
              <button
                type="button"
                disabled={llmBusy !== null}
                onClick={async () => {
                  setEndpoint("http://127.0.0.1:4897/v1/chat/completions");
                  setModel("MiniCPM4-0.5B-Q4_K_M");
                  setVaultToast("已切换至内嵌 llama.cpp MiniCPM4-0.5B (:4897, 254MB)");
                }}
                className="moji-pill-btn px-3 py-1 text-xs font-medium"
              >
                切回 MiniCPM (254MB)
              </button>
              <button
                type="button"
                disabled={llmBusy !== null}
                onClick={async () => {
                  setVaultToast(null);
                  try {
                    if (ttsStatus?.zonos_online) {
                      await stopZonosTts();
                      await reloadAll(memQuery);
                      setVaultToast("ZONOS3-Mini TTS 已休眠释放内存，已切回进程内 Kokoro-82M 中文语音");
                    } else {
                      await launchZonosTts();
                      window.setTimeout(() => void reloadAll(memQuery), 1500);
                      setVaultToast("已低优先级启动 ZONOS3-Mini (0.1B MoE GGML :8001)！");
                    }
                  } catch (e) {
                    const mode = await speakWithTtsFallback("博士，阿米娅语音通道已就绪，随时为您朗读！");
                    setVaultToast(`${String(e)}（已用 ${mode} 完成语音试听）`);
                  }
                }}
                className="moji-pill-btn px-3 py-1 text-xs font-medium"
              >
                {ttsStatus?.zonos_online
                  ? "🔊 ZONOS3 0.1B TTS 在线 (点击休眠)"
                  : ttsStatus?.local_tts_installed
                    ? "🔊 试听 Kokoro 82M 中文 TTS (进程内)"
                    : "🔊 试听 / 启动 ZONOS3 TTS"}
              </button>
              <button
                type="button"
                disabled={llmBusy !== null || voiceLearnBusy !== null}
                onClick={async () => {
                  setVoiceLearnBusy("正在从 PRTS 下载阿米娅中文语音 + SenseVoice 自动转写...");
                  setVaultToast(null);
                  try {
                    const resp = await learnVoiceReference({
                      char_id: ttsStatus?.reference_char_id ?? "char_002_amiya",
                      lang: "cn",
                      clips: [1, 2, 3],
                      limit: 3,
                    });
                    setVoiceLearnedText(
                      `${resp.char_id} · 参考「${resp.reference_text}」 (${resp.clips.length} 段，自动转写 ${resp.transcribed}/${resp.downloaded})`
                    );
                    await reloadAll(memQuery);
                    const mode = await speakWithTtsFallback("博士，晚上好。今天的任务已经全部完成了，一起去休息吧。", {
                      backend: "zipvoice",
                      charId: resp.char_id,
                    });
                    setVaultToast(`音色参考学习完成，已用 ${mode} 试听零样本克隆！`);
                  } catch (e) {
                    setVaultToast(String(e));
                  } finally {
                    setVoiceLearnBusy(null);
                  }
                }}
                className="moji-pill-btn px-3 py-1 text-xs font-medium"
              >
                🎙 学习方舟中文音色 (自动转写)
              </button>
              <button
                type="button"
                disabled={llmBusy !== null}
                onClick={async () => {
                  setLlmBusy("正在从 HF-Mirror 下载 MiniCPM4-0.5B GGUF...");
                  setVaultToast(null);
                  try {
                    await downloadMiniCpmGguf();
                    await reloadAll(memQuery);
                    setVaultToast("MiniCPM4-0.5B-Q4_K_M.gguf 下载完成！");
                  } catch (e) {
                    setVaultToast(String(e));
                  } finally {
                    setLlmBusy(null);
                  }
                }}
                className="moji-pill-btn px-3 py-1 text-xs font-medium"
              >
                {secrets?.gguf_downloaded ? "✓ GGUF 模型已就绪" : "↓ 一键下载 MiniCPM4-0.5B"}
              </button>
              <button
                type="button"
                disabled={llmBusy !== null}
                onClick={async () => {
                  setVaultToast(null);
                  try {
                    await openKuakeLogin();
                    setVaultToast("已调用浏览器打开夸克网盘登录页，登录后粘贴 Cookie 即可！");
                  } catch (e) {
                    setVaultToast(String(e));
                  }
                }}
                className="moji-pill-btn px-3 py-1 text-xs font-medium"
              >
                🌐 打开夸克登录页
              </button>
              <button
                type="button"
                disabled={llmBusy !== null}
                onClick={async () => {
                  setLlmBusy("MiniCPM 正在感知当前时间与活跃应用...");
                  setVaultToast(null);
                  try {
                    const res = await triggerAmbientCompanion({
                      operator_id: "char_002_amiya",
                      operator_name: "阿米娅",
                      trigger: "manual",
                    });
                    setVaultToast(
                      `[${res.context.local_time} · ${res.context.inferred_activity} · ${res.voice_key}${res.used_minicpm ? " · MiniCPM" : ""}] ${res.bubble_text}`
                    );
                    if ("speechSynthesis" in window) {
                      window.speechSynthesis.cancel();
                    }
                    await speakWithTtsFallback(res.bubble_text);
                  } catch (e) {
                    setVaultToast(String(e));
                  } finally {
                    setLlmBusy(null);
                  }
                }}
                className="moji-pill-btn px-3 py-1 text-xs font-medium"
              >
                ✨ 事件感知 + 语音播报
              </button>
              <button
                type="button"
                disabled={llmBusy !== null}
                onClick={async () => {
                  setLlmBusy("正在启动内嵌 llama.cpp 推理服务 (127.0.0.1:4897)...");
                  setVaultToast(null);
                  try {
                    await launchEmbeddedLlama();
                    window.setTimeout(() => void reloadAll(memQuery), 1500);
                    setVaultToast("已拉起内嵌 llama.cpp 服务 (http://127.0.0.1:4897)！");
                  } catch (e) {
                    setVaultToast(String(e));
                  } finally {
                    setLlmBusy(null);
                  }
                }}
                className="rounded-full bg-[var(--moji-text)] px-3.5 py-1 text-xs font-semibold text-[var(--moji-rail)] disabled:opacity-40"
              >
                ▶ 启动内嵌 llama.cpp
              </button>
            </div>
          </div>

          {llmBusy && (
            <div className="flex items-center gap-2 text-xs text-[var(--moji-muted)]">
              <DotMatrixLoader variant="compact" size={16} />
              <span>{llmBusy}</span>
            </div>
          )}

          {vaultToast && <Callout variant="info" title="推理与凭证状态" description={vaultToast} />}

          {(voiceLearnBusy || voiceLearnedText || ttsStatus?.reference_source) && (
            <div className="rounded-xl border border-[var(--moji-line)] bg-[var(--moji-inset)] p-3 text-[11px]">
              <div className="mb-1 flex flex-wrap items-center gap-2 font-mono text-[var(--moji-muted)]">
                <span>🎙 端侧语音栈</span>
                <span className="rounded-full border border-emerald-500/40 bg-emerald-500/10 px-2 py-0.5 text-emerald-600 dark:text-emerald-400">
                  {ttsStatus?.active_backend ?? "探测中"}
                </span>
                {ttsStatus?.local_tts_voices ? (
                  <span>Kokoro {ttsStatus.local_tts_voices} 音色</span>
                ) : null}
                {ttsStatus?.asr_installed ? <span>SenseVoice ASR 就绪</span> : null}
                {ttsStatus?.zipvoice_installed ? <span>ZipVoice 零样本克隆就绪</span> : null}
              </div>
              {voiceLearnBusy && <div className="text-[var(--moji-muted)]">{voiceLearnBusy}</div>}
              {voiceLearnedText && <div className="text-emerald-600 dark:text-emerald-400">{voiceLearnedText}</div>}
              {ttsStatus?.reference_source && (
                <div className="text-[var(--moji-muted)]">
                  当前方舟音色参考：{ttsStatus.reference_char_id} · {ttsStatus.reference_clips} 段 · {ttsStatus.reference_source}
                </div>
              )}
            </div>
          )}

          <div className="grid gap-2 sm:grid-cols-2">
            <label className="space-y-1 text-xs">
              <span className="text-[var(--moji-muted)]">推理地址 (默认内嵌 llama.cpp :4897)</span>
              <input
                value={endpoint}
                onChange={(e) => setEndpoint(e.target.value)}
                className="moji-control min-h-9 w-full rounded-xl px-3 font-mono text-xs"
              />
            </label>
            <label className="space-y-1 text-xs">
              <span className="text-[var(--moji-muted)]">模型名称</span>
              <input
                value={model}
                onChange={(e) => setModel(e.target.value)}
                className="moji-control min-h-9 w-full rounded-xl px-3 font-mono text-xs"
              />
            </label>
          </div>

          {/* Kuake Cookie & TursoDB Local Vault */}
          <form
            onSubmit={async (e) => {
              e.preventDefault();
              await saveBrainSecrets({
                kuake_cookie: kuakeCookieInput || undefined,
                turso_url: tursoUrlInput || undefined,
                turso_token: tursoTokenInput || undefined,
              });
              setKuakeCookieInput("");
              setTursoTokenInput("");
              await reloadAll(memQuery);
              setVaultToast("本地凭证已加密存入 SQLite，现在可直接调用 kuake 网盘与 TursoDB 同步！");
            }}
            className="grid gap-2 border-t border-[var(--moji-line)] pt-3 sm:grid-cols-4"
          >
            <input
              type="password"
              value={kuakeCookieInput}
              onChange={(e) => setKuakeCookieInput(e.target.value)}
              placeholder={secrets?.kuake_cookie_set ? "KUAKE_COOKIE (已配置)" : "粘贴 KUAKE_COOKIE"}
              className="moji-control min-h-9 rounded-xl px-3 font-mono text-xs"
            />
            <input
              value={tursoUrlInput}
              onChange={(e) => setTursoUrlInput(e.target.value)}
              placeholder={secrets?.turso_configured ? "Turso URL (已配置)" : "libsql://... (可选)"}
              className="moji-control min-h-9 rounded-xl px-3 font-mono text-xs"
            />
            <input
              type="password"
              value={tursoTokenInput}
              onChange={(e) => setTursoTokenInput(e.target.value)}
              placeholder="Turso Auth Token (可选)"
              className="moji-control min-h-9 rounded-xl px-3 font-mono text-xs"
            />
            <button
              type="submit"
              className="moji-pill-btn min-h-9 px-3 text-xs font-semibold"
            >
              保存本地凭证
            </button>
          </form>
        </div>
      </div>

      {/* Lilyco Agent Tool Market & Custom Tool Registration */}
      <div className="moji-card space-y-4 p-5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex items-center gap-2 text-sm font-semibold">
            <Package className="h-4 w-4 text-[var(--moji-muted)]" />
            <span>
              {isEn
                ? "Lilyco Agent Tool Market & Self-Discovery"
                : "Lilyco Agent 工具市场 & 自定义工具注册"}
            </span>
          </div>
          <span className="font-mono text-[11px] text-[var(--moji-muted)]">
            {marketTools.filter((t) => t.installed).length} / {marketTools.length} 已装配 · Agent
            自主阅读并调用
          </span>
        </div>

        <div className="grid gap-2.5 sm:grid-cols-2 lg:grid-cols-3">
          {marketTools.map((tool) => (
            <div
              key={tool.name}
              className="flex flex-col justify-between gap-2 rounded-xl border border-[var(--moji-line)] bg-[var(--moji-canvas)] p-3 text-xs"
            >
              <div>
                <div className="flex items-center justify-between gap-2">
                  <span className="font-mono font-semibold">{tool.name}</span>
                  <span className="rounded-full bg-[var(--moji-control)] px-2 py-0.5 font-mono text-[10px] text-[var(--moji-muted)]">
                    {tool.kind} · {tool.provider}
                  </span>
                </div>
                <p className="mt-1 text-[11px] leading-relaxed text-[var(--moji-muted)]">
                  {tool.description}
                </p>
              </div>
              <div className="flex items-center justify-between gap-2 pt-1">
                <span className="truncate font-mono text-[10px] text-[var(--moji-muted)]">
                  {tool.endpoint_or_cmd}
                </span>
                {tool.installed ? (
                  <span className="shrink-0 rounded-full bg-emerald-500/15 px-2.5 py-0.5 font-mono text-[10px] text-emerald-400">
                    ✓ 已安装
                  </span>
                ) : (
                  <button
                    type="button"
                    onClick={async () => {
                      setVaultToast(null);
                      try {
                        await installMarketTool(tool.name);
                        await reloadAll(memQuery);
                        setVaultToast(
                          `已从市场安装工具 \`${tool.name}\`，MiniCPM 现在可以直接自主调用它！`
                        );
                      } catch (e) {
                        setVaultToast(String(e));
                      }
                    }}
                    className="moji-pill-btn shrink-0 px-2.5 py-0.5 text-[11px] font-medium"
                  >
                    + 安装
                  </button>
                )}
              </div>
            </div>
          ))}
        </div>

        {/* Register custom HTTP API or local CLI tool */}
        <form
          onSubmit={async (e) => {
            e.preventDefault();
            if (!newToolName.trim() || !newToolEndpoint.trim()) return;
            setVaultToast(null);
            try {
              await registerCustomTool({
                name: newToolName.trim(),
                kind: newToolKind,
                description: newToolDesc.trim() || "自定义 Lilyco Agent 工具",
                endpoint_or_cmd: newToolEndpoint.trim(),
              });
              setNewToolName("");
              setNewToolDesc("");
              setNewToolEndpoint("");
              await reloadAll(memQuery);
              setVaultToast("自定义工具已注册到本地 SQLite，Agent 将立即发现并自主调用！");
            } catch (errReg) {
              setVaultToast(String(errReg));
            }
          }}
          className="grid gap-2 border-t border-[var(--moji-line)] pt-3 sm:grid-cols-12"
        >
          <input
            value={newToolName}
            onChange={(e) => setNewToolName(e.target.value)}
            placeholder="工具名 (如 exchange_rate)"
            className="moji-control min-h-9 rounded-xl px-3 font-mono text-xs sm:col-span-2"
          />
          <select
            value={newToolKind}
            onChange={(e) => setNewToolKind(e.target.value as "http" | "cli")}
            className="moji-control min-h-9 rounded-xl px-2.5 font-mono text-xs sm:col-span-2"
          >
            <option value="http">云端 HTTP API</option>
            <option value="cli">本地 CLI 命令</option>
          </select>
          <input
            value={newToolDesc}
            onChange={(e) => setNewToolDesc(e.target.value)}
            placeholder="给 Agent 阅读的用途说明"
            className="moji-control min-h-9 rounded-xl px-3 text-xs sm:col-span-3"
          />
          <input
            value={newToolEndpoint}
            onChange={(e) => setNewToolEndpoint(e.target.value)}
            placeholder="URL (支持 {arg}) 或 CLI 命令"
            className="moji-control min-h-9 rounded-xl px-3 font-mono text-xs sm:col-span-3"
          />
          <button
            type="submit"
            disabled={!newToolName.trim() || !newToolEndpoint.trim()}
            className="moji-pill-btn inline-flex min-h-9 items-center justify-center gap-1 px-3 text-xs font-semibold disabled:opacity-40 sm:col-span-2"
          >
            <Plus className="h-3.5 w-3.5" />
            <span>注册工具</span>
          </button>
        </form>
      </div>

      {/* Two-Column Grid: Left Ecosystem Tools + Daily Schedule, Right Human-Brain Memory Index */}
      <div className="grid gap-6 md:grid-cols-2">
        <div className="space-y-6">
          <div className="moji-card space-y-3 p-5">
            <div className="flex items-center gap-2 text-sm font-semibold">
              <Wrench className="h-4 w-4 text-[var(--moji-muted)]" />
              <span>已发现的 Lilyco 生态工具</span>
            </div>
            <div className="divide-y divide-[var(--moji-line)]">
              {(status?.tools ?? []).map((t) => (
                <div key={t.id} className="flex items-center justify-between py-2.5 text-xs">
                  <div>
                    <div className="font-medium">{t.name}</div>
                    <div className="text-[11px] text-[var(--moji-muted)]">{t.description}</div>
                  </div>
                  <span
                    className={`rounded-full px-2.5 py-0.5 font-mono text-[10px] ${
                      t.available
                        ? "bg-emerald-500/15 text-emerald-400"
                        : "bg-[var(--moji-control)] text-[var(--moji-muted)]"
                    }`}
                  >
                    {t.available ? "已就绪" : "未安装"}
                  </span>
                </div>
              ))}
            </div>
          </div>

          <div className="moji-card space-y-3 p-5">
            <div className="flex items-center gap-2 text-sm font-semibold">
              <Calendar className="h-4 w-4 text-[var(--moji-muted)]" />
              <span>日常安排与提醒</span>
            </div>
            {schedules.length === 0 ? (
              <p className="text-xs text-[var(--moji-muted)]">
                暂无日程，直接对阿米娅说「帮我安排明天上午 10 点开会」即可自动录入。
              </p>
            ) : (
              <div className="divide-y divide-[var(--moji-line)]">
                {schedules.map((sc) => (
                  <button
                    key={sc.id}
                    type="button"
                    onClick={async () => {
                      await toggleBrainSchedule(sc.id);
                      await reloadAll(memQuery);
                    }}
                    className="flex w-full items-center gap-2.5 py-2.5 text-left text-xs hover:opacity-80"
                  >
                    {sc.done ? (
                      <CheckCircle2 className="h-4 w-4 shrink-0 text-emerald-500" />
                    ) : (
                      <Circle className="h-4 w-4 shrink-0 text-[var(--moji-muted)]" />
                    )}
                    <span className="font-mono text-[11px] text-[var(--moji-muted)]">
                      [{sc.time_slot}]
                    </span>
                    <span className={sc.done ? "line-through opacity-50" : ""}>{sc.title}</span>
                  </button>
                ))}
              </div>
            )}
          </div>
        </div>

        {/* Right: Human-Brain Memory Index */}
        <div className="moji-card space-y-3 p-5">
          <div className="flex items-center justify-between">
            <div className="flex items-center gap-2 text-sm font-semibold">
              <Database className="h-4 w-4 text-[var(--moji-muted)]" />
              <span>仿人脑情景与知识索引</span>
            </div>
            <span className="font-mono text-[11px] text-[var(--moji-muted)]">
              {memories.length} 条
            </span>
          </div>
          <input
            value={memQuery}
            onChange={(e) => {
              setMemQuery(e.target.value);
              void reloadAll(e.target.value);
            }}
            placeholder="检索记忆（如：营业执照 / 夸克 / 日程）..."
            className="moji-control min-h-9 w-full rounded-full px-4 text-xs"
          />
          <div className="max-h-[420px] space-y-2 overflow-y-auto pr-1">
            {memories.length === 0 ? (
              <p className="py-6 text-center text-xs text-[var(--moji-muted)]">
                暂无记忆条目，每次调用 kuake / OCR / 日程都会自动沉淀于此（支持 TursoDB 同步）。
              </p>
            ) : (
              memories.map((m) => (
                <div
                  key={m.id}
                  className="rounded-xl border border-[var(--moji-line)] bg-[var(--moji-canvas)] p-3 text-xs"
                >
                  <div className="flex items-center justify-between gap-2">
                    <span className="font-semibold">{m.title}</span>
                    <span className="font-mono text-[10px] text-[var(--moji-muted)]">
                      {m.source_tool} · 召回 {m.recall_count}×
                    </span>
                  </div>
                  <p className="mt-1 line-clamp-3 whitespace-pre-wrap text-[11px] text-[var(--moji-muted)]">
                    {m.content}
                  </p>
                </div>
              ))
            )}
          </div>
        </div>
      </div>
    </section>
  );
};
