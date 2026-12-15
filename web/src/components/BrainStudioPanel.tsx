import React, { useCallback, useEffect, useRef, useState } from "react";
import { useI18n } from "../i18n";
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

const HUMAN_TOOL_IDS = ["vision", "hearing", "touch", "thinking", "knowledge_refs"] as const;
const HUMAN_TOOL_LABEL_KEYS: Record<(typeof HUMAN_TOOL_IDS)[number], string> = {
  vision: "brain_tool_vision",
  hearing: "brain_tool_hearing",
  touch: "brain_tool_touch",
  thinking: "brain_tool_thinking",
  knowledge_refs: "brain_tool_refs",
};
const QUICK_PROMPT_KEYS = [
  "brain_quick_1",
  "brain_quick_2",
  "brain_quick_3",
  "brain_quick_4",
  "brain_quick_5",
  "brain_quick_6",
] as const;

export const BrainStudioPanel: React.FC = () => {
  const { t, tr } = useI18n();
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
  const [humanTools, setHumanTools] = useState<string[]>([...HUMAN_TOOL_IDS]);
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
          prompt: activePrompt || t("brain_prev_turn"),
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
        (id) => t(HUMAN_TOOL_LABEL_KEYS[id as keyof typeof HUMAN_TOOL_LABEL_KEYS] ?? id)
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
            {t("brain_hero_kicker")}
          </p>
          <h1 className="mt-1 text-[28px] font-semibold tracking-[-0.03em]">
            {t("brain_title")}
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
              ? t("brain_status_online", { engine: status.active_engine || status.minicpm_model })
              : t("brain_status_idle")}
          </span>
          <a
            href="/api/ai/manifest"
            target="_blank"
            rel="noreferrer"
            className="moji-pill-btn inline-flex min-h-11 items-center gap-1.5 px-3 font-mono"
          >
            {t("brain_ai_manifest")}
          </a>
          <span className="moji-pill-btn inline-flex items-center gap-1.5 px-3 py-1.5">
            <Database className="h-3.5 w-3.5" />
            {status?.turso_synced
              ? t("brain_turso_synced")
              : t("brain_sqlite_count", { n: status?.memory_count ?? 0 })}
          </span>
        </div>
      </header>

      {/* Main Agent Command Bar (Moji Pill Style) */}
      <div className="moji-card min-w-0 space-y-4 p-5">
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
            placeholder={t("brain_placeholder")}
            className="min-h-11 min-w-0 flex-1 bg-transparent text-[var(--moji-text)] outline-none placeholder:text-[var(--moji-muted)] text-base sm:text-sm"
          />
          {busy ? (
            <button
              type="button"
              onClick={sse.abort}
              className="inline-flex min-h-11 items-center gap-1.5 rounded-full bg-rose-600 px-4 text-xs font-semibold text-white transition hover:opacity-90"
            >
              <Square className="h-3 w-3" />
              <span>{t("brain_stop")}</span>
            </button>
          ) : (
            <button
              type="submit"
              disabled={!prompt.trim()}
              className="inline-flex min-h-11 items-center gap-1.5 rounded-full bg-[var(--moji-text)] px-4 text-xs font-semibold text-[var(--moji-rail)] transition hover:opacity-90 disabled:opacity-40"
            >
              <Send className="h-3.5 w-3.5" />
              <span>{t("brain_stream")}</span>
            </button>
          )}
        </form>

        <div className="flex flex-wrap items-center gap-1.5 text-[11px]">
          <span className="font-mono text-[var(--moji-muted)]">{t("brain_human_tools")}</span>
          {HUMAN_TOOL_IDS.map((id) => {
            const active = humanTools.includes(id);
            return (
              <button
                key={id}
                type="button"
                onClick={() =>
                  setHumanTools((prev) =>
                    prev.includes(id) ? prev.filter((x) => x !== id) : [...prev, id]
                  )
                }
                className={`min-h-11 rounded-full border px-2.5 py-0.5 font-mono transition ${
                  active
                    ? "border-emerald-500/40 bg-emerald-500/10 text-emerald-600 dark:text-emerald-400"
                    : "border-[var(--moji-line)] bg-[var(--moji-inset)] text-[var(--moji-muted)] line-through opacity-60"
                }`}
              >
                {t(HUMAN_TOOL_LABEL_KEYS[id])}
              </button>
            );
          })}
        </div>

        <div className="flex flex-wrap gap-1.5">
          {QUICK_PROMPT_KEYS.map((key) => (
            <button
              key={key}
              type="button"
              disabled={busy}
              onClick={() => void handleAsk(t(key), true)}
              className="min-h-11 moji-pill-btn px-3 py-1.5 text-xs"
            >
              {t(key)}
            </button>
          ))}
        </div>

        {err && <Callout variant="danger" title={t("brain_response_failed")} description={err} />}

        {(sse.streaming || sse.content || sse.tools.length > 0) && (
          <HarnessSseTurn
            title={
              activePrompt
                ? `Lilyco Harness · ${activePrompt.slice(0, 36)}`
                : t("brain_stream_title")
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
          <div className="grid min-w-0 gap-3 border-t border-[var(--moji-line)] pt-3 sm:grid-cols-2">
            <div className="rounded-xl border border-[var(--moji-line)] bg-[var(--moji-canvas)] p-3 text-xs">
              <div className="mb-1.5 font-mono text-[11px] font-semibold text-[var(--moji-muted)]">
                {t("brain_profiles_title", { n: profiles.length })}
              </div>
              {profiles.length === 0 ? (
                <p className="text-[11px] text-[var(--moji-muted)]">
                  {t("brain_profiles_empty")}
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
                {t("brain_providers_title", { n: providers.length })}
              </div>
              <div className="flex flex-wrap gap-1.5">
                {providers.map((prov) => {
                  const pkey = prov.id.replace(/-/g, "_");
                  return (
                    <span
                      key={prov.id}
                      className="rounded-full border border-[var(--moji-line)] bg-[var(--moji-inset)] px-2.5 py-0.5 font-mono text-[11px]"
                      title={tr(`provider_${pkey}_desc`, prov.description)}
                    >
                      {tr(`provider_${pkey}_name`, prov.name)} · {t("brain_provider_tools", { n: prov.tools.length })}
                    </span>
                  );
                })}
              </div>
            </div>
          </div>
        )}

        {/* Historical Harness Turns (ToolCallTree + tok/s TurnUsagePanel preserved per turn) */}
        {turnHistory.length > 0 && (
          <details className="rounded-xl border border-[var(--moji-line)] bg-[var(--moji-inset)] p-3 text-xs">
            <summary className="cursor-pointer font-mono font-semibold text-[var(--moji-muted)]">
              {t("brain_history_summary", { n: turnHistory.length })}
            </summary>
            <div className="mt-3 space-y-3">
              {turnHistory.map((turn) => (
                <HarnessSseTurn
                  key={turn.id}
                  title={t("brain_ask_prefix", { q: turn.prompt })}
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
            <span className="font-medium">{t("brain_engine_headline")}</span>
            <div className="flex flex-wrap items-center gap-1.5">
              <button
                type="button"
                disabled={llmBusy !== null}
                onClick={async () => {
                  setLlmBusy(t("brain_colibri_busy"));
                  setVaultToast(null);
                  try {
                    await launchColibriEngine();
                    setEndpoint("http://127.0.0.1:8000/v1/chat/completions");
                    setModel("bonsai-4b");
                    window.setTimeout(() => void reloadAll(memQuery), 1500);
                    setVaultToast(t("brain_colibri_toast"));
                  } catch (e) {
                    setVaultToast(String(e));
                  } finally {
                    setLlmBusy(null);
                  }
                }}
                className="min-h-11 rounded-full bg-[var(--moji-text)] px-3.5 py-1 text-xs font-semibold text-[var(--moji-rail)] disabled:opacity-40"
              >
                {status?.colibri_online ? t("brain_colibri_online") : t("brain_colibri_launch")}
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
                    setVaultToast(t("brain_colibri_sleep_toast"));
                  }}
                  className="min-h-11 moji-pill-btn px-3 py-1 text-xs font-medium"
                >
                  {t("brain_colibri_sleep")}
                </button>
              )}
              <button
                type="button"
                disabled={llmBusy !== null}
                onClick={async () => {
                  setEndpoint("http://127.0.0.1:4897/v1/chat/completions");
                  setModel("MiniCPM4-0.5B-Q4_K_M");
                  setVaultToast(t("brain_minicpm_toast"));
                }}
                className="min-h-11 moji-pill-btn px-3 py-1 text-xs font-medium"
              >
                {t("brain_switch_minicpm")}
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
                      setVaultToast(t("voice_zonos_stop_toast"));
                    } else {
                      await launchZonosTts();
                      window.setTimeout(() => void reloadAll(memQuery), 1500);
                      setVaultToast(t("voice_zonos_start_toast"));
                    }
                  } catch (e) {
                    const mode = await speakWithTtsFallback(t("voice_ready_line"));
                    setVaultToast(`${String(e)}${t("brain_tts_fallback_suffix", { mode })}`);
                  }
                }}
                className="min-h-11 moji-pill-btn px-3 py-1 text-xs font-medium"
              >
                {ttsStatus?.zonos_online
                  ? t("voice_zonos_online")
                  : ttsStatus?.local_tts_installed
                    ? t("voice_kokoro_btn")
                    : t("voice_zonos_try")}
              </button>
              <button
                type="button"
                disabled={llmBusy !== null || voiceLearnBusy !== null}
                onClick={async () => {
                  setVoiceLearnBusy(t("voice_learn_busy"));
                  setVaultToast(null);
                  try {
                    const resp = await learnVoiceReference({
                      char_id: ttsStatus?.reference_char_id ?? "char_002_amiya",
                      lang: "cn",
                      clips: [1, 2, 3],
                      limit: 3,
                    });
                    setVoiceLearnedText(
                      t("voice_learn_done", {
                        char: resp.char_id,
                        text: resp.reference_text,
                        clips: resp.clips.length,
                        transcribed: resp.transcribed,
                        downloaded: resp.downloaded,
                      })
                    );
                    await reloadAll(memQuery);
                    const mode = await speakWithTtsFallback(t("voice_learn_demo_line"), {
                      backend: "zipvoice",
                      charId: resp.char_id,
                    });
                    setVaultToast(t("voice_learn_toast", { mode }));
                  } catch (e) {
                    setVaultToast(String(e));
                  } finally {
                    setVoiceLearnBusy(null);
                  }
                }}
                className="min-h-11 moji-pill-btn px-3 py-1 text-xs font-medium"
              >
                {t("voice_learn_btn")}
              </button>
              <button
                type="button"
                disabled={llmBusy !== null}
                onClick={async () => {
                  setLlmBusy(t("brain_gguf_busy"));
                  setVaultToast(null);
                  try {
                    await downloadMiniCpmGguf();
                    await reloadAll(memQuery);
                    setVaultToast(t("brain_gguf_toast"));
                  } catch (e) {
                    setVaultToast(String(e));
                  } finally {
                    setLlmBusy(null);
                  }
                }}
                className="min-h-11 moji-pill-btn px-3 py-1 text-xs font-medium"
              >
                {secrets?.gguf_downloaded ? t("brain_gguf_ready") : t("brain_gguf_download")}
              </button>
              <button
                type="button"
                disabled={llmBusy !== null}
                onClick={async () => {
                  setVaultToast(null);
                  try {
                    await openKuakeLogin();
                    setVaultToast(t("brain_kuake_toast"));
                  } catch (e) {
                    setVaultToast(String(e));
                  }
                }}
                className="min-h-11 moji-pill-btn px-3 py-1 text-xs font-medium"
              >
                {t("brain_kuake_open")}
              </button>
              <button
                type="button"
                disabled={llmBusy !== null}
                onClick={async () => {
                  setLlmBusy(t("brain_ambient_busy"));
                  setVaultToast(null);
                  try {
                    const res = await triggerAmbientCompanion({
                      operator_id: "char_002_amiya",
                      operator_name: t("brain_ambient_name"),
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
                className="min-h-11 moji-pill-btn px-3 py-1 text-xs font-medium"
              >
                {t("brain_ambient_btn")}
              </button>
              <button
                type="button"
                disabled={llmBusy !== null}
                onClick={async () => {
                  setLlmBusy(t("brain_llama_busy"));
                  setVaultToast(null);
                  try {
                    await launchEmbeddedLlama();
                    window.setTimeout(() => void reloadAll(memQuery), 1500);
                    setVaultToast(t("brain_llama_toast"));
                  } catch (e) {
                    setVaultToast(String(e));
                  } finally {
                    setLlmBusy(null);
                  }
                }}
                className="min-h-11 rounded-full bg-[var(--moji-text)] px-3.5 py-1 text-xs font-semibold text-[var(--moji-rail)] disabled:opacity-40"
              >
                {t("brain_llama_launch")}
              </button>
            </div>
          </div>

          {llmBusy && (
            <div className="flex items-center gap-2 text-xs text-[var(--moji-muted)]">
              <DotMatrixLoader variant="compact" size={16} />
              <span>{llmBusy}</span>
            </div>
          )}

          {vaultToast && <Callout variant="info" title={t("voice_toast_title")} description={vaultToast} />}

          {(voiceLearnBusy || voiceLearnedText || ttsStatus?.reference_source) && (
            <div className="rounded-xl border border-[var(--moji-line)] bg-[var(--moji-inset)] p-3 text-[11px]">
              <div className="mb-1 flex flex-wrap items-center gap-2 font-mono text-[var(--moji-muted)]">
                <span>{t("voice_stack_title")}</span>
                <span className="rounded-full border border-emerald-500/40 bg-emerald-500/10 px-2 py-0.5 text-emerald-600 dark:text-emerald-400">
                  {ttsStatus?.active_backend ?? t("voice_probe")}
                </span>
                {ttsStatus?.local_tts_voices ? (
                  <span>{t("voice_kokoro_voices", { n: ttsStatus.local_tts_voices })}</span>
                ) : null}
                {ttsStatus?.asr_installed ? <span>{t("voice_asr_ready")}</span> : null}
                {ttsStatus?.zipvoice_installed ? <span>{t("voice_clone_ready")}</span> : null}
              </div>
              {voiceLearnBusy && <div className="text-[var(--moji-muted)]">{voiceLearnBusy}</div>}
              {voiceLearnedText && <div className="text-emerald-600 dark:text-emerald-400">{voiceLearnedText}</div>}
              {ttsStatus?.reference_source && (
                <div className="break-all text-[var(--moji-muted)]">
                  {t("voice_ref_current", {
                    char: ttsStatus.reference_char_id ?? "",
                    clips: ttsStatus.reference_clips,
                    source: ttsStatus.reference_source ?? "",
                  })}
                </div>
              )}
            </div>
          )}

          <div className="grid min-w-0 gap-2 sm:grid-cols-2">
            <label className="space-y-1 text-xs">
              <span className="text-[var(--moji-muted)]">{t("brain_endpoint_label")}</span>
              <input
                value={endpoint}
                onChange={(e) => setEndpoint(e.target.value)}
                className="moji-control min-h-11 w-full min-w-0 rounded-xl px-3 font-mono text-base sm:text-sm"
              />
            </label>
            <label className="space-y-1 text-xs">
              <span className="text-[var(--moji-muted)]">{t("brain_model_label")}</span>
              <input
                value={model}
                onChange={(e) => setModel(e.target.value)}
                className="moji-control min-h-11 w-full min-w-0 rounded-xl px-3 font-mono text-base sm:text-sm"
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
              setVaultToast(t("brain_secrets_toast"));
            }}
            className="grid min-w-0 gap-2 border-t border-[var(--moji-line)] pt-3 sm:grid-cols-4"
          >
            <input
              type="password"
              value={kuakeCookieInput}
              onChange={(e) => setKuakeCookieInput(e.target.value)}
              placeholder={secrets?.kuake_cookie_set ? t("brain_kuake_ph_set") : t("brain_kuake_ph")}
              className="moji-control min-h-11 min-w-0 rounded-xl px-3 font-mono text-base sm:text-sm"
            />
            <input
              value={tursoUrlInput}
              onChange={(e) => setTursoUrlInput(e.target.value)}
              placeholder={secrets?.turso_configured ? t("brain_turso_ph_set") : t("brain_turso_ph")}
              className="moji-control min-h-11 min-w-0 rounded-xl px-3 font-mono text-base sm:text-sm"
            />
            <input
              type="password"
              value={tursoTokenInput}
              onChange={(e) => setTursoTokenInput(e.target.value)}
              placeholder={t("brain_turso_token_ph")}
              className="moji-control min-h-11 min-w-0 rounded-xl px-3 font-mono text-base sm:text-sm"
            />
            <button
              type="submit"
              className="moji-pill-btn min-h-11 px-3 text-xs font-semibold"
            >
              {t("brain_save_secrets")}
            </button>
          </form>
        </div>
      </div>

      {/* Lilyco Agent Tool Market & Custom Tool Registration */}
      <div className="moji-card min-w-0 space-y-4 p-5">
        <div className="flex flex-wrap items-center justify-between gap-2">
          <div className="flex min-w-0 items-center gap-2 text-sm font-semibold">
            <Package className="h-4 w-4 text-[var(--moji-muted)]" />
            <span>{t("brain_market_title")}</span>
          </div>
          <span className="font-mono text-[11px] text-[var(--moji-muted)]">
            {t("brain_market_summary", {
              installed: marketTools.filter((tool) => tool.installed).length,
              total: marketTools.length,
            })}
          </span>
        </div>

        <div className="grid min-w-0 gap-2.5 sm:grid-cols-2 lg:grid-cols-3">
          {marketTools.map((marketTool) => (
            <div
              key={marketTool.name}
              className="flex min-w-0 flex-col justify-between gap-2 rounded-xl border border-[var(--moji-line)] bg-[var(--moji-canvas)] p-3 text-xs"
            >
              <div>
                <div className="flex items-center justify-between gap-2">
                  <span className="font-mono font-semibold">{marketTool.name}</span>
                  <span className="rounded-full bg-[var(--moji-control)] px-2 py-0.5 font-mono text-[10px] text-[var(--moji-muted)]">
                    {marketTool.kind} · {marketTool.provider}
                  </span>
                </div>
                <p className="mt-1 text-[11px] leading-relaxed text-[var(--moji-muted)]">
                  {tr(`tool_${marketTool.name}_desc`, marketTool.description)}
                </p>
              </div>
              <div className="flex items-center justify-between gap-2 pt-1">
                <span className="min-w-0 flex-1 truncate font-mono text-[10px] text-[var(--moji-muted)]">
                  {marketTool.endpoint_or_cmd}
                </span>
                {marketTool.installed ? (
                  <span className="shrink-0 rounded-full bg-emerald-500/15 px-2.5 py-0.5 font-mono text-[10px] text-emerald-400">
                    {t("brain_market_installed_badge")}
                  </span>
                ) : (
                  <button
                    type="button"
                    onClick={async () => {
                      setVaultToast(null);
                      try {
                        await installMarketTool(marketTool.name);
                        await reloadAll(memQuery);
                        setVaultToast(t("brain_market_install_toast", { name: marketTool.name }));
                      } catch (e) {
                        setVaultToast(String(e));
                      }
                    }}
                    className="min-h-11 moji-pill-btn shrink-0 px-2.5 py-0.5 text-[11px] font-medium"
                  >
                    {t("brain_market_install")}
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
                description: newToolDesc.trim() || t("brain_custom_tool_default"),
                endpoint_or_cmd: newToolEndpoint.trim(),
              });
              setNewToolName("");
              setNewToolDesc("");
              setNewToolEndpoint("");
              await reloadAll(memQuery);
              setVaultToast(t("brain_tool_register_toast"));
            } catch (errReg) {
              setVaultToast(String(errReg));
            }
          }}
          className="grid min-w-0 gap-2 border-t border-[var(--moji-line)] pt-3 sm:grid-cols-12"
        >
          <input
            value={newToolName}
            onChange={(e) => setNewToolName(e.target.value)}
            placeholder={t("brain_market_name_ph")}
            className="moji-control min-h-11 min-w-0 rounded-xl px-3 font-mono text-base sm:col-span-2 sm:text-sm"
          />
          <select
            value={newToolKind}
            onChange={(e) => setNewToolKind(e.target.value as "http" | "cli")}
            className="moji-control min-h-11 min-w-0 rounded-xl px-2.5 font-mono text-base sm:col-span-2 sm:text-sm"
          >
            <option value="http">{t("brain_market_kind_http")}</option>
            <option value="cli">{t("brain_market_kind_cli")}</option>
          </select>
          <input
            value={newToolDesc}
            onChange={(e) => setNewToolDesc(e.target.value)}
            placeholder={t("brain_market_desc_ph")}
            className="moji-control min-h-11 min-w-0 rounded-xl px-3 text-base sm:col-span-3 sm:text-sm"
          />
          <input
            value={newToolEndpoint}
            onChange={(e) => setNewToolEndpoint(e.target.value)}
            placeholder={t("brain_market_endpoint_ph")}
            className="moji-control min-h-11 min-w-0 rounded-xl px-3 font-mono text-base sm:col-span-3 sm:text-sm"
          />
          <button
            type="submit"
            disabled={!newToolName.trim() || !newToolEndpoint.trim()}
            className="moji-pill-btn inline-flex min-h-11 items-center justify-center gap-1 px-3 text-xs font-semibold disabled:opacity-40 sm:col-span-2"
          >
            <Plus className="h-3.5 w-3.5" />
            <span>{t("brain_market_register")}</span>
          </button>
        </form>
      </div>

      {/* Two-Column Grid: Left Ecosystem Tools + Daily Schedule, Right Human-Brain Memory Index */}
      <div className="grid min-w-0 gap-6 md:grid-cols-2">
        <div className="space-y-6">
          <div className="moji-card min-w-0 space-y-3 p-5">
            <div className="flex min-w-0 items-center gap-2 text-sm font-semibold">
              <Wrench className="h-4 w-4 text-[var(--moji-muted)]" />
              <span>{t("brain_tools_title")}</span>
            </div>
            <div className="divide-y divide-[var(--moji-line)]">
              {(status?.tools ?? []).map((toolItem) => (
                <div key={toolItem.id} className="flex items-center justify-between py-2.5 text-xs">
                  <div>
                    <div className="font-medium">{tr(`eco_${toolItem.id.replace(/-/g, "_")}_name`, toolItem.name)}</div>
                    <div className="text-[11px] text-[var(--moji-muted)]">
                      {tr(`eco_${toolItem.id.replace(/-/g, "_")}_desc`, toolItem.description)}
                    </div>
                  </div>
                  <span
                    className={`rounded-full px-2.5 py-0.5 font-mono text-[10px] ${
                      toolItem.available
                        ? "bg-emerald-500/15 text-emerald-400"
                        : "bg-[var(--moji-control)] text-[var(--moji-muted)]"
                    }`}
                  >
                    {toolItem.available ? t("brain_tool_ready") : t("brain_tool_missing")}
                  </span>
                </div>
              ))}
            </div>
          </div>

          <div className="moji-card min-w-0 space-y-3 p-5">
            <div className="flex min-w-0 items-center gap-2 text-sm font-semibold">
              <Calendar className="h-4 w-4 text-[var(--moji-muted)]" />
              <span>{t("brain_schedules_title")}</span>
            </div>
            {schedules.length === 0 ? (
              <p className="text-xs text-[var(--moji-muted)]">
                {t("brain_schedules_empty")}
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
                    className="min-h-11 flex w-full items-center gap-2.5 py-2.5 text-left text-xs hover:opacity-80"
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
        <div className="moji-card min-w-0 space-y-3 p-5">
          <div className="flex items-center justify-between">
            <div className="flex min-w-0 items-center gap-2 text-sm font-semibold">
              <Database className="h-4 w-4 text-[var(--moji-muted)]" />
              <span>{t("brain_memory_title")}</span>
            </div>
            <span className="font-mono text-[11px] text-[var(--moji-muted)]">
              {t("brain_memory_count", { n: memories.length })}
            </span>
          </div>
          <input
            value={memQuery}
            onChange={(e) => {
              setMemQuery(e.target.value);
              void reloadAll(e.target.value);
            }}
            placeholder={t("brain_memory_search_ph")}
            className="moji-control min-h-11 w-full rounded-full px-4 text-base sm:text-sm"
          />
          <div className="max-h-[420px] space-y-2 overflow-y-auto pr-1">
            {memories.length === 0 ? (
              <p className="py-6 text-center text-xs text-[var(--moji-muted)]">
                {t("brain_memory_empty")}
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
                      {t("brain_memory_recall", { tool: m.source_tool, n: m.recall_count })}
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
