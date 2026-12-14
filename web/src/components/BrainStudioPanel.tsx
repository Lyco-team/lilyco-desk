import React, { useCallback, useEffect, useState } from "react";
import { Brain, Calendar, CheckCircle2, Circle, Database, Send, Wrench } from "lucide-react";
import {
  BrainChatResponse,
  BrainMemory,
  BrainSchedule,
  BrainStatus,
  fetchBrainMemories,
  fetchBrainSchedules,
  fetchBrainStatus,
  sendBrainChat,
  toggleBrainSchedule,
} from "../api/client";
import { Callout, DotMatrixLoader } from "@lyco-team/lilyco-ui/openui";

interface BrainStudioPanelProps {
  isEn: boolean;
}

const QUICK_PROMPTS = [
  "帮我看看夸克网盘的内容，找一下我的营业执照",
  "帮我安排明天上午 10 点整理 Lilyco 生态发布清单",
  "回忆一下我之前查过的营业执照和网盘文件",
];

export const BrainStudioPanel: React.FC<BrainStudioPanelProps> = ({ isEn }) => {
  const [status, setStatus] = useState<BrainStatus | null>(null);
  const [memories, setMemories] = useState<BrainMemory[]>([]);
  const [schedules, setSchedules] = useState<BrainSchedule[]>([]);
  const [memQuery, setMemQuery] = useState("");
  const [prompt, setPrompt] = useState("");
  const [endpoint, setEndpoint] = useState("");
  const [model, setModel] = useState("");
  const [busy, setBusy] = useState(false);
  const [lastResp, setLastResp] = useState<BrainChatResponse | null>(null);
  const [err, setErr] = useState<string | null>(null);

  const reloadAll = useCallback(async (q = "") => {
    try {
      const [st, mems, scheds] = await Promise.all([
        fetchBrainStatus(),
        fetchBrainMemories(q),
        fetchBrainSchedules(),
      ]);
      setStatus(st);
      setMemories(mems);
      setSchedules(scheds);
      setEndpoint((prev) => prev || st.minicpm_endpoint);
      setModel((prev) => prev || st.minicpm_model);
    } catch {
      /* backend starting */
    }
  }, []);

  useEffect(() => {
    void reloadAll();
  }, [reloadAll]);

  const handleAsk = async (text: string) => {
    const clean = text.trim();
    if (!clean) return;
    setBusy(true);
    setErr(null);
    try {
      const resp = await sendBrainChat(clean, endpoint, model);
      setLastResp(resp);
      setPrompt("");
      await reloadAll(memQuery);
    } catch (e) {
      setErr(String(e));
    } finally {
      setBusy(false);
    }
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
              ? `MiniCPM 在线 (${status.minicpm_model})`
              : "本地工具编排就绪（MiniCPM 可随时接入）"}
          </span>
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
            onChange={(e) => setPrompt(e.target.value)}
            placeholder="例如：帮我看看夸克网盘的内容，找一下我的营业执照并 OCR 提取信息..."
            className="min-h-10 min-w-0 flex-1 bg-transparent text-sm text-[var(--moji-text)] outline-none placeholder:text-[var(--moji-muted)]"
          />
          <button
            type="submit"
            disabled={busy || !prompt.trim()}
            className="inline-flex min-h-9 items-center gap-1.5 rounded-full bg-[var(--moji-text)] px-4 text-xs font-semibold text-[var(--moji-rail)] transition hover:opacity-90 disabled:opacity-40"
          >
            <Send className="h-3.5 w-3.5" />
            <span>{busy ? "执行中" : "执行"}</span>
          </button>
        </form>

        <div className="flex flex-wrap gap-1.5">
          {QUICK_PROMPTS.map((q) => (
            <button
              key={q}
              type="button"
              disabled={busy}
              onClick={() => void handleAsk(q)}
              className="moji-pill-btn px-3 py-1.5 text-xs"
            >
              {q}
            </button>
          ))}
        </div>

        {busy && (
          <div className="flex items-center gap-3 py-2 text-xs text-[var(--moji-muted)]">
            <DotMatrixLoader variant="compact" />
            <span>正在检索仿人脑记忆并调用生态工具（kuake / OCR / MiniCPM）...</span>
          </div>
        )}

        {err && <Callout variant="danger" title="执行失败" description={err} />}

        {lastResp && (
          <div className="space-y-3 rounded-xl border border-[var(--moji-line)] bg-[var(--moji-canvas)] p-4">
            <div className="flex items-center justify-between text-xs text-[var(--moji-muted)]">
              <span className="font-semibold text-[var(--moji-text)]">
                {lastResp.used_minicpm ? "MiniCPM 端侧回复" : "工具编排执行结果"}
              </span>
              {lastResp.saved_memory_id && (
                <span className="font-mono">已写入仿人脑索引 #{lastResp.saved_memory_id}</span>
              )}
            </div>
            <p className="text-sm leading-relaxed whitespace-pre-wrap">{lastResp.reply}</p>
            {lastResp.steps.length > 0 && (
              <div className="space-y-1.5 border-t border-[var(--moji-line)] pt-3">
                {lastResp.steps.map((s, idx) => (
                  <div key={idx} className="rounded-lg bg-[var(--moji-inset)] p-2.5 text-xs">
                    <div className="flex items-center justify-between font-mono">
                      <span>
                        {s.ok ? "✓" : "•"} {s.tool} · {s.action}
                      </span>
                    </div>
                    <pre className="mt-1 max-h-36 overflow-auto font-mono text-[11px] whitespace-pre-wrap text-[var(--moji-muted)]">
                      {s.output_preview}
                    </pre>
                  </div>
                ))}
              </div>
            )}
          </div>
        )}

        {/* MiniCPM Local Endpoint Config */}
        <div className="grid gap-2 border-t border-[var(--moji-line)] pt-3 sm:grid-cols-2">
          <label className="space-y-1 text-xs">
            <span className="text-[var(--moji-muted)]">MiniCPM OpenAI 兼容地址 (Ollama / llama.cpp)</span>
            <input
              value={endpoint}
              onChange={(e) => setEndpoint(e.target.value)}
              className="moji-control min-h-9 w-full rounded-xl px-3 font-mono text-xs"
            />
          </label>
          <label className="space-y-1 text-xs">
            <span className="text-[var(--moji-muted)]">端侧小模型名 (如 openbmb/minicpm4:0.5b)</span>
            <input
              value={model}
              onChange={(e) => setModel(e.target.value)}
              className="moji-control min-h-9 w-full rounded-xl px-3 font-mono text-xs"
            />
          </label>
        </div>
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
