import React, { useCallback, useEffect, useState } from "react";
import {
  ClipEntry,
  ConfigResponse,
  KeyPhase,
  LocaleKey,
  PetState,
  ProbeResult,
  SwitchProfile,
  fetchClipboard,
  fetchConfig,
  fetchPet,
  pushClipboard,
  runAccelProbe,
  runChsrcMirror,
  sendKeystroke,
} from "./api/client";
import { mechVibesAudio } from "./audio/mechvibesAudio";

type TabId = "pet" | "clipboard" | "tools";

interface FloatingKeycap {
  id: number;
  label: string;
  phase: KeyPhase;
}

const FALLBACK_I18N: Record<LocaleKey, Record<string, string>> = {
  "zh-CN": {
    app_title: "Lilyco Desk",
    app_subtitle: "跨平台桌面效率桌宠 · MechVibes++ · Keyviz · 剪贴板 · chsrc · GitHub 加速",
    tab_pet: "桌宠 & 音效",
    tab_clipboard: "剪贴板",
    tab_tools: "极客工具箱",
    btn_test_key: "敲击测试 (Key-Down/Up)",
    btn_probe: "一键测速直连节点",
    btn_chsrc: "执行 chsrc 测速",
    btn_save_clip: "保存到剪贴板历史",
    placeholder_clip: "输入或粘贴常用代码/片段...",
    label_soundpack: "机械轴音效包 (MechVibes++)",
    label_level: "桌宠等级",
    label_coins: "摸鱼金币",
    label_keystrokes: "今日敲键",
    label_openapi: "OpenAPI 3.1",
    hint_cross_platform: "支持 Windows · Linux · Android 三端同源",
  },
  "en-US": {
    app_title: "Lilyco Desk",
    app_subtitle: "Cross-Platform Companion · MechVibes++ · Keyviz · Clipboard · chsrc · Direct-IP",
    tab_pet: "Pet & SFX",
    tab_clipboard: "Clipboard",
    tab_tools: "Geek Tools",
    btn_test_key: "Test Keystroke (Down/Up)",
    btn_probe: "Probe Direct-IP Nodes",
    btn_chsrc: "Run chsrc Measure",
    btn_save_clip: "Save to Clipboard History",
    placeholder_clip: "Type or paste a snippet to sync...",
    label_soundpack: "Switch Soundpack (MechVibes++)",
    label_level: "Pet Level",
    label_coins: "Idle Coins",
    label_keystrokes: "Keystrokes",
    label_openapi: "OpenAPI 3.1",
    hint_cross_platform: "Unified across Windows · Linux · Android",
  },
};

export function App() {
  const [tab, setTab] = useState<TabId>("pet");
  const [locale, setLocale] = useState<LocaleKey>("zh-CN");
  const [cfg, setCfg] = useState<ConfigResponse | null>(null);
  const [pet, setPet] = useState<PetState | null>(null);
  const [switchId, setSwitchId] = useState("cherry-blue-pp");
  const [keycaps, setKeycaps] = useState<FloatingKeycap[]>([]);

  const [clips, setClips] = useState<ClipEntry[]>([]);
  const [clipInput, setClipInput] = useState("");
  const [probes, setProbes] = useState<ProbeResult[]>([]);
  const [probing, setProbing] = useState(false);
  const [chsrcTarget, setChsrcTarget] = useState("cargo");
  const [chsrcLog, setChsrcLog] = useState<string>("");

  const t = useCallback(
    (key: string): string => {
      const fromServer = cfg?.config.i18n[locale]?.[key];
      if (fromServer) return fromServer;
      return FALLBACK_I18N[locale][key] ?? key;
    },
    [cfg, locale]
  );

  const switches: SwitchProfile[] = cfg?.switches ?? [
    { id: "cherry-blue-pp", name: "Cherry MX Blue (Down/Up)", down_freq_hz: 1950, up_freq_hz: 2650 },
  ];
  const activeSwitch = switches.find((s) => s.id === switchId) ?? switches[0];

  useEffect(() => {
    fetchConfig()
      .then((c) => {
        setCfg(c);
        if (c.switches.length > 0) setSwitchId(c.switches[0].id);
      })
      .catch(() => {});
    fetchPet().then(setPet).catch(() => {});
    fetchClipboard().then(setClips).catch(() => {});
  }, []);

  const triggerKey = useCallback(
    (label: string, phase: KeyPhase) => {
      mechVibesAudio.play(activeSwitch, phase);
      if (phase === "down") {
        const capId = Date.now() + Math.random();
        setKeycaps((prev) => [...prev.slice(-5), { id: capId, label, phase }]);
        setTimeout(() => {
          setKeycaps((prev) => prev.filter((k) => k.id !== capId));
        }, 900);
      }
      sendKeystroke(label, phase, activeSwitch.id)
        .then((res) => setPet(res.pet))
        .catch(() => {});
    },
    [activeSwitch]
  );

  useEffect(() => {
    const onDown = (e: KeyboardEvent) => {
      if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) return;
      if (e.repeat) return;
      triggerKey(e.key === " " ? "SPACE" : e.key.toUpperCase().slice(0, 8), "down");
    };
    const onUp = (e: KeyboardEvent) => {
      if (e.target instanceof HTMLInputElement || e.target instanceof HTMLTextAreaElement) return;
      triggerKey(e.key === " " ? "SPACE" : e.key.toUpperCase().slice(0, 8), "up");
    };
    window.addEventListener("keydown", onDown);
    window.addEventListener("keyup", onUp);
    return () => {
      window.removeEventListener("keydown", onDown);
      window.removeEventListener("keyup", onUp);
    };
  }, [triggerKey]);

  const handleSaveClip = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!clipInput.trim()) return;
    try {
      await pushClipboard(clipInput.trim(), cfg?.platform_os ?? "web");
      setClipInput("");
      const updated = await fetchClipboard();
      setClips(updated);
    } catch {
      // ignore
    }
  };

  const handleProbe = async () => {
    setProbing(true);
    try {
      const res = await runAccelProbe();
      setProbes(res);
    } finally {
      setProbing(false);
    }
  };

  const handleChsrc = async () => {
    setChsrcLog("Running...");
    try {
      const res = await runChsrcMirror(chsrcTarget, true);
      setChsrcLog(`[exit=${res.exit_code}] ${res.stdout || "OK"}`);
    } catch (err) {
      setChsrcLog(String(err));
    }
  };

  const xpPct = pet ? Math.min(100, Math.round((pet.progress.xp / pet.progress.xp_next) * 100)) : 0;

  return (
    <div className="min-h-screen bg-slate-950 pb-24 text-slate-100 md:pb-8">
      {/* Header */}
      <header className="border-b border-slate-800 bg-slate-950/90 backdrop-blur">
        <div className="mx-auto flex max-w-5xl flex-wrap items-center justify-between gap-2 px-4 py-3">
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <span className="rounded-md bg-sky-500 px-2 py-0.5 text-xs font-black text-slate-950">
                {t("app_title")}
              </span>
              <span className="text-xs text-slate-400">{t("hint_cross_platform")}</span>
            </div>
            <p className="mt-1 truncate text-xs text-slate-400">{t("app_subtitle")}</p>
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => setLocale(locale === "zh-CN" ? "en-US" : "zh-CN")}
              className="min-h-11 rounded-lg border border-slate-700 bg-slate-900 px-3 text-xs font-bold text-slate-200 hover:border-sky-400"
            >
              {locale === "zh-CN" ? "EN" : "中文"}
            </button>
            <a
              href="/openapi.json"
              target="_blank"
              rel="noreferrer"
              className="flex min-h-11 items-center rounded-lg border border-slate-700 bg-slate-900 px-3 text-xs font-bold text-sky-300 hover:border-sky-400"
            >
              {t("label_openapi")}
            </a>
          </div>
        </div>

        {/* Desktop Tabs */}
        <nav className="mx-auto hidden max-w-5xl gap-2 px-4 pb-3 md:flex">
          {(["pet", "clipboard", "tools"] as TabId[]).map((id) => (
            <button
              key={id}
              type="button"
              onClick={() => setTab(id)}
              className={`min-h-11 rounded-xl px-4 text-sm font-bold transition ${
                tab === id
                  ? "bg-sky-500 text-slate-950"
                  : "bg-slate-900 text-slate-300 hover:bg-slate-800"
              }`}
            >
              {t(`tab_${id}`)}
            </button>
          ))}
        </nav>
      </header>

      {/* Main Content */}
      <main className="mx-auto max-w-5xl px-4 py-5">
        {tab === "pet" && (
          <section className="grid gap-4 md:grid-cols-2">
            {/* Pet Stage + Keyviz Overlay */}
            <div className="relative overflow-hidden rounded-2xl border border-slate-800 bg-slate-900/80 p-5">
              <div className="flex items-center justify-between">
                <span className="text-sm font-black text-sky-300">
                  {pet?.name ?? "Lumi"} · Lv.{pet?.progress.level ?? 1}
                </span>
                <span className="rounded-full bg-emerald-500/20 px-2.5 py-0.5 text-xs font-bold text-emerald-300">
                  {pet?.mood ?? "chill"}
                </span>
              </div>

              {/* Keyviz Floating Keycaps */}
              <div className="my-6 flex min-h-28 flex-col items-center justify-center rounded-xl border border-slate-800 bg-slate-950/90 p-4">
                <div className="flex flex-wrap justify-center gap-2">
                  {keycaps.length === 0 ? (
                    <span className="text-xs text-slate-500">Keyviz Overlay Ready</span>
                  ) : (
                    keycaps.map((k) => (
                      <span
                        key={k.id}
                        className="animate-keycap rounded-lg border border-sky-400/60 bg-sky-500/20 px-3 py-1.5 font-mono text-sm font-black text-sky-200 shadow-lg"
                      >
                        {k.label}
                      </span>
                    ))
                  )}
                </div>
              </div>

              {/* Stats Grid */}
              <div className="grid grid-cols-3 gap-2 text-center text-xs">
                <div className="rounded-xl bg-slate-950 p-2.5">
                  <div className="text-slate-400">{t("label_level")}</div>
                  <div className="mt-0.5 font-mono text-base font-black text-white">
                    {pet?.progress.level ?? 1}
                  </div>
                </div>
                <div className="rounded-xl bg-slate-950 p-2.5">
                  <div className="text-slate-400">{t("label_coins")}</div>
                  <div className="mt-0.5 font-mono text-base font-black text-amber-300">
                    {pet?.progress.coins ?? 0}
                  </div>
                </div>
                <div className="rounded-xl bg-slate-950 p-2.5">
                  <div className="text-slate-400">{t("label_keystrokes")}</div>
                  <div className="mt-0.5 font-mono text-base font-black text-sky-300">
                    {pet?.keystrokes ?? 0}
                  </div>
                </div>
              </div>

              <div className="mt-3 h-2 overflow-hidden rounded-full bg-slate-950">
                <div
                  className="h-full bg-gradient-to-r from-sky-400 to-emerald-400 transition-all"
                  style={{ width: `${xpPct}%` }}
                />
              </div>
            </div>

            {/* MechVibes++ Switch Controls */}
            <div className="space-y-4 rounded-2xl border border-slate-800 bg-slate-900/80 p-5">
              <h2 className="text-sm font-black text-white">{t("label_soundpack")}</h2>
              <div className="space-y-2">
                {switches.map((sw) => (
                  <button
                    key={sw.id}
                    type="button"
                    onClick={() => setSwitchId(sw.id)}
                    className={`flex min-h-11 w-full items-center justify-between rounded-xl border px-3 py-2 text-left text-xs font-bold transition ${
                      switchId === sw.id
                        ? "border-sky-400 bg-sky-500/15 text-white"
                        : "border-slate-800 bg-slate-950 text-slate-300"
                    }`}
                  >
                    <span>{sw.name}</span>
                    <span className="font-mono text-[11px] text-slate-400">
                      {sw.down_freq_hz}/{sw.up_freq_hz}Hz
                    </span>
                  </button>
                ))}
              </div>

              <button
                type="button"
                onMouseDown={() => triggerKey("TAP", "down")}
                onMouseUp={() => triggerKey("TAP", "up")}
                className="min-h-12 w-full rounded-xl bg-sky-500 px-4 text-sm font-black text-slate-950 hover:bg-sky-400"
              >
                {t("btn_test_key")}
              </button>
            </div>
          </section>
        )}

        {tab === "clipboard" && (
          <section className="space-y-4 rounded-2xl border border-slate-800 bg-slate-900/80 p-4">
            <form onSubmit={handleSaveClip} className="flex flex-col gap-2 sm:flex-row">
              <input
                value={clipInput}
                onChange={(e) => setClipInput(e.target.value)}
                placeholder={t("placeholder_clip")}
                className="min-h-11 flex-1 rounded-xl border border-slate-700 bg-slate-950 px-3 text-base text-white"
              />
              <button
                type="submit"
                className="min-h-11 rounded-xl bg-sky-500 px-5 text-sm font-black text-slate-950 hover:bg-sky-400"
              >
                {t("btn_save_clip")}
              </button>
            </form>

            <div className="space-y-2">
              {clips.map((c) => (
                <div
                  key={c.id}
                  className="flex items-center justify-between gap-3 rounded-xl border border-slate-800 bg-slate-950 p-3 text-xs"
                >
                  <span className="min-w-0 break-all font-mono text-slate-200">{c.content}</span>
                  <span className="shrink-0 rounded bg-slate-800 px-2 py-0.5 text-[10px] text-slate-400">
                    {c.source_os}
                  </span>
                </div>
              ))}
            </div>
          </section>
        )}

        {tab === "tools" && (
          <section className="grid gap-4 md:grid-cols-2">
            {/* GitHub / Steam Direct-IP Latency Prober */}
            <div className="space-y-3 rounded-2xl border border-slate-800 bg-slate-900/80 p-4">
              <button
                type="button"
                disabled={probing}
                onClick={handleProbe}
                className="min-h-11 w-full rounded-xl bg-emerald-500 px-4 text-sm font-black text-slate-950 hover:bg-emerald-400 disabled:opacity-50"
              >
                {probing ? "..." : t("btn_probe")}
              </button>
              <div className="space-y-2">
                {probes.map((p) => (
                  <div
                    key={p.id}
                    className="flex items-center justify-between rounded-xl border border-slate-800 bg-slate-950 px-3 py-2 text-xs"
                  >
                    <div>
                      <div className="font-bold text-white">{p.label}</div>
                      <div className="font-mono text-[11px] text-slate-400">
                        {p.resolved_ip ?? "timeout"}
                      </div>
                    </div>
                    <span className="font-mono font-black text-emerald-300">
                      {p.latency_ms !== null ? `${p.latency_ms} ms` : "N/A"}
                    </span>
                  </div>
                ))}
              </div>
            </div>

            {/* chsrc External Sidecar Runner */}
            <div className="space-y-3 rounded-2xl border border-slate-800 bg-slate-900/80 p-4">
              <div className="flex gap-2">
                <select
                  value={chsrcTarget}
                  onChange={(e) => setChsrcTarget(e.target.value)}
                  className="min-h-11 flex-1 rounded-xl border border-slate-700 bg-slate-950 px-3 text-base text-white"
                >
                  {["cargo", "pip", "npm", "rustup", "go", "docker", "arch"].map((tgt) => (
                    <option key={tgt} value={tgt}>
                      {tgt}
                    </option>
                  ))}
                </select>
                <button
                  type="button"
                  onClick={handleChsrc}
                  className="min-h-11 rounded-xl bg-amber-400 px-4 text-sm font-black text-slate-950 hover:bg-amber-300"
                >
                  {t("btn_chsrc")}
                </button>
              </div>
              {chsrcLog && (
                <pre className="overflow-x-auto rounded-xl border border-slate-800 bg-slate-950 p-3 font-mono text-xs whitespace-pre-wrap text-slate-300">
                  {chsrcLog}
                </pre>
              )}
            </div>
          </section>
        )}
      </main>

      {/* Mobile Bottom TabBar (Cross-platform Delivery Hardline #1 & #3) */}
      <nav
        className="fixed inset-x-0 bottom-0 z-20 grid grid-cols-3 border-t border-slate-800 bg-slate-950/95 md:hidden"
        style={{ paddingBottom: "env(safe-area-inset-bottom)" }}
      >
        {(["pet", "clipboard", "tools"] as TabId[]).map((id) => (
          <button
            key={id}
            type="button"
            onClick={() => setTab(id)}
            className={`min-h-12 text-xs font-bold ${
              tab === id ? "text-sky-400" : "text-slate-400"
            }`}
          >
            {t(`tab_${id}`)}
          </button>
        ))}
      </nav>
    </div>
  );
}

export default App;
