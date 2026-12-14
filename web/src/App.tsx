import React, { useCallback, useEffect, useState } from "react";
import {
  AccelReport,
  ArknightsOperatorInfo,
  ClipEntry,
  ConfigResponse,
  DEFAULT_BEHAVIOR,
  KeyPhase,
  LocaleKey,
  MonitorSummary,
  PetBehaviorConfig,
  PetBehaviorHooks,
  PetState,
  ScreenshotResult,
  SwitchProfile,
  captureScreenshot,
  copyClipboardToOs,
  deleteClipboardItem,
  downloadArknightsOperator,
  fetchArknightsOperators,
  fetchClipboard,
  fetchConfig,
  fetchMonitors,
  fetchPet,
  fetchPetBehavior,
  launchNativeOverlay,
  pushClipboard,
  runAccelProbe,
  runChsrcMirror,
  savePetBehavior,
  sendKeystroke,
  syncOsClipboard,
  toggleClipboardPin,
} from "./api/client";
import "@lyco-team/lilyco-ui/openui.css";
import {
  BarChartCondensed,
  Callout,
  DotMatrixLoader,
  ThemeProvider,
} from "@lyco-team/lilyco-ui/openui";
import { labelToMechVibesCode, mechVibesAudio } from "./audio/mechvibesAudio";
import { PetEventSignal, SpinePetCanvas } from "./components/SpinePetCanvas";

type TabId = "pet" | "clipboard" | "screenshot" | "tools";
type KeyvizStyle = "mechanical" | "elevated" | "flat" | "neon";

interface FloatingKeycap {
  id: number;
  label: string;
  count: number;
}

const CHSRC_TARGETS = [
  "cargo",
  "rustup",
  "pip",
  "npm",
  "pnpm",
  "go",
  "docker",
  "brew",
  "apt",
  "ubuntu",
  "arch",
  "conda",
  "flutter",
];

const KEYVIZ_CLASSES: Record<KeyvizStyle, string> = {
  mechanical:
    "border-b-4 border-sky-400 bg-slate-800 text-sky-100 shadow-lg ring-1 ring-slate-600",
  elevated: "bg-white text-slate-950 shadow-xl ring-1 ring-slate-300",
  flat: "border border-slate-600 bg-slate-900 text-slate-100",
  neon: "border border-fuchsia-400 bg-fuchsia-950/80 text-fuchsia-200 shadow-[0_0_16px_rgba(232,121,249,0.5)]",
};

export function App() {
  const urlParams = new URLSearchParams(window.location.search);
  const isOverlayMode = urlParams.get("mode") === "overlay";
  const initialOp = urlParams.get("op") || "char_002_amiya";

  const [tab, setTab] = useState<TabId>("pet");
  const [locale, setLocale] = useState<LocaleKey>("zh-CN");
  const [cfg, setCfg] = useState<ConfigResponse | null>(null);
  const [pet, setPet] = useState<PetState | null>(null);
  const [operators, setOperators] = useState<ArknightsOperatorInfo[]>([]);
  const [activeOperator, setActiveOperator] = useState<string>(initialOp);
  const [customOpId, setCustomOpId] = useState<string>("");
  const [opBusy, setOpBusy] = useState<string | null>(null);
  const [overlayNotice, setOverlayNotice] = useState<string | null>(null);
  const [customSpineFiles, setCustomSpineFiles] = useState<FileList | null>(null);
  const [behavior, setBehavior] = useState<PetBehaviorConfig>(DEFAULT_BEHAVIOR);
  const [discoveredAnims, setDiscoveredAnims] = useState<string[]>([]);
  const [eventSignal, setEventSignal] = useState<PetEventSignal>({
    kind: "keystroke",
    nonce: 0,
  });
  const [globalHookConnected, setGlobalHookConnected] = useState(false);

  // MechVibes++ & Keyviz 1:1 settings
  const [switchId, setSwitchId] = useState("cherrymx-blue-pbt");
  const [mouseSfxEnabled, setMouseSfxEnabled] = useState(true);
  const [volume, setVolume] = useState(75);
  const [keyvizStyle, setKeyvizStyle] = useState<KeyvizStyle>("mechanical");
  const [shortcutsOnly, setShortcutsOnly] = useState(false);
  const [keycaps, setKeycaps] = useState<FloatingKeycap[]>([]);

  // Pomodoro Timer
  const [pomoSecs, setPomoSecs] = useState(25 * 60);
  const [pomoRunning, setPomoRunning] = useState(false);

  // Clipboard (arboard + SQLite)
  const [clips, setClips] = useState<ClipEntry[]>([]);
  const [clipInput, setClipInput] = useState("");
  const [clipSearch, setClipSearch] = useState("");
  const [clipToast, setClipToast] = useState<string | null>(null);

  // Screenshot (xcap + SnowShot Pin)
  const [monitors, setMonitors] = useState<MonitorSummary[]>([]);
  const [pinnedShots, setPinnedShots] = useState<ScreenshotResult[]>([]);
  const [shotBusy, setShotBusy] = useState(false);
  const [shotError, setShotError] = useState<string | null>(null);

  // Geek Tools (chsrc + Watt Direct-IP)
  const [accelReport, setAccelReport] = useState<AccelReport | null>(null);
  const [probing, setProbing] = useState(false);
  const [chsrcAction, setChsrcAction] = useState("measure");
  const [chsrcTarget, setChsrcTarget] = useState("cargo");
  const [chsrcLog, setChsrcLog] = useState("");

  const isEn = locale === "en-US";
  const switches: SwitchProfile[] = cfg?.switches ?? [];
  const activeSwitch = switches.find((s) => s.id === switchId) ?? switches[0];
  const mouseProfile = switches.find((s) => s.kind === "mouse") ?? activeSwitch;

  useEffect(() => {
    fetchConfig()
      .then((c) => {
        setCfg(c);
        for (const sw of c.switches) {
          if (sw.pack_url) void mechVibesAudio.preloadPack(sw);
        }
      })
      .catch(() => {});
    fetchPet().then(setPet).catch(() => {});
    fetchClipboard().then(setClips).catch(() => {});
    fetchMonitors().then(setMonitors).catch(() => {});
  }, []);

  useEffect(() => {
    if (!pomoRunning) return;
    const timer = window.setInterval(() => {
      setPomoSecs((s) => (s > 0 ? s - 1 : 0));
    }, 1000);
    return () => window.clearInterval(timer);
  }, [pomoRunning]);

  const triggerInputEvent = useCallback(
    (label: string, phase: KeyPhase, isShortcut: boolean, isMouse = false) => {
      const profile = isMouse ? mouseProfile : activeSwitch;
      if (profile) {
        mechVibesAudio.volume = volume / 100;
        mechVibesAudio.play(profile, phase, labelToMechVibesCode(label, isMouse));
      }
      if (phase === "down") {
        setEventSignal({ kind: "keystroke", nonce: Date.now() + Math.random() });
        if (!shortcutsOnly || isShortcut) {
          setKeycaps((prev) => {
            const last = prev[prev.length - 1];
            if (last && last.label === label) {
              return [...prev.slice(0, -1), { ...last, count: last.count + 1 }];
            }
            const id = Date.now() + Math.random();
            setTimeout(() => {
              setKeycaps((cur) => cur.filter((k) => k.id !== id));
            }, 1400);
            return [...prev.slice(-4), { id, label, count: 1 }];
          });
        }
      }
      if (profile) {
        sendKeystroke(label, phase, profile.id)
          .then((res) => setPet(res.pet))
          .catch(() => {});
      }
    },
    [activeSwitch, mouseProfile, volume, shortcutsOnly]
  );

  // Global keyboard & mouse listeners inside app
  useEffect(() => {
    const formatCombo = (e: KeyboardEvent): { label: string; isShortcut: boolean } => {
      const parts: string[] = [];
      if (e.ctrlKey && e.key !== "Control") parts.push("Ctrl");
      if (e.altKey && e.key !== "Alt") parts.push("Alt");
      if (e.shiftKey && e.key !== "Shift") parts.push("Shift");
      if (e.metaKey && e.key !== "Meta") parts.push("Meta");
      const k = e.key === " " ? "SPACE" : e.key.length === 1 ? e.key.toUpperCase() : e.key.slice(0, 6);
      parts.push(k);
      return { label: parts.join(" + "), isShortcut: parts.length > 1 };
    };

    const onDown = (e: KeyboardEvent) => {
      if (e.repeat) return;
      const { label, isShortcut } = formatCombo(e);
      triggerInputEvent(label, "down", isShortcut, false);
    };
    const onUp = (e: KeyboardEvent) => {
      const { label, isShortcut } = formatCombo(e);
      triggerInputEvent(label, "up", isShortcut, false);
    };
    const onMouseDown = (e: MouseEvent) => {
      if (!mouseSfxEnabled) return;
      if (e.target instanceof HTMLButtonElement || e.target instanceof HTMLInputElement) return;
      triggerInputEvent(e.button === 2 ? "R-CLICK" : "L-CLICK", "down", false, true);
    };
    const onMouseUp = (e: MouseEvent) => {
      if (!mouseSfxEnabled) return;
      if (e.target instanceof HTMLButtonElement || e.target instanceof HTMLInputElement) return;
      triggerInputEvent(e.button === 2 ? "R-CLICK" : "L-CLICK", "up", false, true);
    };

    window.addEventListener("keydown", onDown);
    window.addEventListener("keyup", onUp);
    window.addEventListener("mousedown", onMouseDown);
    window.addEventListener("mouseup", onMouseUp);
    return () => {
      window.removeEventListener("keydown", onDown);
      window.removeEventListener("keyup", onUp);
      window.removeEventListener("mousedown", onMouseDown);
      window.removeEventListener("mouseup", onMouseUp);
    };
  }, [triggerInputEvent, mouseSfxEnabled]);

  const reloadClips = async (q = clipSearch) => {
    const list = await fetchClipboard(q);
    setClips(list);
  };

  const handleCapture = async (monitorIdx: number) => {
    setShotBusy(true);
    setShotError(null);
    try {
      const shot = await captureScreenshot(monitorIdx);
      setPinnedShots((prev) => [shot, ...prev.slice(0, 5)]);
    } catch (e) {
      setShotError(String(e));
    } finally {
      setShotBusy(false);
    }
  };

  const handleChsrc = async () => {
    setChsrcLog("Running chsrc sidecar...");
    try {
      const res = await runChsrcMirror(chsrcAction, chsrcAction === "ls" ? "" : chsrcTarget);
      setChsrcLog(`[exit=${res.exit_code}]\n${res.stdout || "OK"}`);
    } catch (err) {
      setChsrcLog(String(err));
    }
  };

  const reloadOperators = useCallback(async () => {
    try {
      setOperators(await fetchArknightsOperators());
    } catch {
      /* backend starting */
    }
  }, []);

  useEffect(() => {
    void reloadOperators();
    fetchPetBehavior()
      .then((b) => setBehavior(b))
      .catch(() => {});
  }, [reloadOperators]);

  // Global OS Input Hook WebSocket (fires even when Amiya/browser is NOT focused!)
  useEffect(() => {
    let closed = false;
    let ws: WebSocket | null = null;
    let retryTimer = 0;

    const connect = () => {
      if (closed) return;
      const proto = window.location.protocol === "https:" ? "wss:" : "ws:";
      ws = new WebSocket(`${proto}//${window.location.host}/api/ws/events`);
      ws.onopen = () => setGlobalHookConnected(true);
      ws.onclose = () => {
        setGlobalHookConnected(false);
        if (!closed) retryTimer = window.setTimeout(connect, 2000);
      };
      ws.onmessage = (ev) => {
        try {
          const msg = JSON.parse(String(ev.data)) as {
            type?: string;
            kind?: string;
            label?: string;
            pet?: PetState | null;
            behavior?: PetBehaviorConfig;
          };
          if (msg.type === "behavior_updated" && msg.behavior) {
            setBehavior(msg.behavior);
            return;
          }
          if (msg.type === "global_input" && msg.kind) {
            if (msg.pet) setPet(msg.pet);
            const isMouse = msg.kind.startsWith("mouse_");
            const phase: KeyPhase = msg.kind.endsWith("_up") ? "up" : "down";
            const label = (msg.label ?? "KEY").replace(/^Key/, "");

            // Play global MechVibes++ sound (overlay plays when active; dashboard skips if overlay owns audio)
            const overlayAlive =
              Number(localStorage.getItem("lilyco_overlay_hb") ?? "0") > Date.now() - 4000;
            const shouldPlayAudio =
              behavior.global_sound &&
              (!isMouse || mouseSfxEnabled) &&
              (isOverlayMode || !overlayAlive);
            if (shouldPlayAudio) {
              const profile = isMouse ? mouseProfile : activeSwitch;
              if (profile) {
                mechVibesAudio.volume = volume / 100;
                mechVibesAudio.play(profile, phase, labelToMechVibesCode(label, isMouse));
              }
            }
            if (phase === "down") {
              setEventSignal({ kind: "keystroke", nonce: Date.now() + Math.random() });
              setKeycaps((prev) => {
                const last = prev[prev.length - 1];
                if (last && last.label === label) {
                  return [...prev.slice(0, -1), { ...last, count: last.count + 1 }];
                }
                const id = Date.now() + Math.random();
                setTimeout(() => {
                  setKeycaps((cur) => cur.filter((k) => k.id !== id));
                }, 1400);
                return [...prev.slice(-4), { id, label, count: 1 }];
              });
            }
          }
        } catch {
          /* ignore malformed event */
        }
      };
    };

    connect();
    return () => {
      closed = true;
      window.clearTimeout(retryTimer);
      ws?.close();
    };
  }, [activeSwitch, mouseProfile, volume, mouseSfxEnabled, behavior.global_sound]);

  const updateBehavior = async (next: PetBehaviorConfig) => {
    setBehavior(next);
    try {
      const saved = await savePetBehavior(next);
      setBehavior(saved);
    } catch {
      /* keep local optimistic state */
    }
  };

  const updateHook = (key: keyof PetBehaviorHooks, anim: string) => {
    void updateBehavior({
      ...behavior,
      hooks: { ...behavior.hooks, [key]: anim },
    });
  };

  useEffect(() => {
    if (!isOverlayMode) return;
    document.documentElement.style.background = "transparent";
    document.body.style.background = "transparent";
    document.body.style.overflow = "hidden";
    const beat = () => localStorage.setItem("lilyco_overlay_hb", String(Date.now()));
    beat();
    const hb = window.setInterval(beat, 2000);
    return () => {
      window.clearInterval(hb);
      document.documentElement.style.background = "";
      document.body.style.background = "";
      document.body.style.overflow = "";
    };
  }, [isOverlayMode]);

  const handleSelectOperator = async (charId: string) => {
    const clean = charId.trim();
    if (!clean) return;
    const found = operators.find((o) => o.id === clean);
    if (found?.downloaded) {
      setCustomSpineFiles(null);
      setActiveOperator(clean);
      return;
    }
    setOpBusy(clean);
    setOverlayNotice(null);
    try {
      await downloadArknightsOperator(clean);
      await reloadOperators();
      setCustomSpineFiles(null);
      setActiveOperator(clean);
    } catch (err) {
      setOverlayNotice(String(err));
    } finally {
      setOpBusy(null);
    }
  };

  const handleLaunchOverlay = async () => {
    setOverlayNotice(null);
    try {
      await launchNativeOverlay(activeOperator);
      setOverlayNotice(
        isEn
          ? "Native always-on-top desktop pet launched! You can minimize the browser now."
          : "已弹出独立置顶透明桌宠窗口！现在把浏览器最小化或切到后台，桌宠也会一直浮在桌面最前面。"
      );
    } catch (err) {
      setOverlayNotice(String(err));
    }
  };

  const xpPct = pet ? Math.min(100, Math.round((pet.progress.xp / pet.progress.xp_next) * 100)) : 0;
  const pomoMin = String(Math.floor(pomoSecs / 60)).padStart(2, "0");
  const pomoSec = String(pomoSecs % 60).padStart(2, "0");

  if (isOverlayMode) {
    // eslint-disable-next-line @typescript-eslint/no-explicit-any
    const ipc = (window as unknown as { ipc?: { postMessage: (msg: string) => void } }).ipc;
    const downloadedOps = operators.filter((o) => o.downloaded);
    return (
      <div
        className="group relative flex h-screen w-screen flex-col items-center justify-end overflow-hidden bg-transparent select-none"
        onMouseDown={(e) => {
          if ((e.target as HTMLElement).closest("button")) return;
          ipc?.postMessage("drag");
        }}
        onClick={(e) => {
          if ((e.target as HTMLElement).closest("button")) return;
          setEventSignal({ kind: "click", nonce: Date.now() + Math.random() });
        }}
      >
        {/* Hover mini control bar */}
        <div className="absolute top-2 right-2 left-2 z-20 flex items-center justify-between gap-1 rounded-full bg-slate-950/75 px-2.5 py-1 text-[11px] text-slate-100 opacity-0 backdrop-blur transition-opacity group-hover:opacity-100">
          <div className="flex items-center gap-1 overflow-x-auto">
            {(downloadedOps.length > 0
              ? downloadedOps
              : [
                  { id: "char_002_amiya", name_zh: "阿米娅" },
                  { id: "char_350_surtr", name_zh: "42姐" },
                ]
            )
              .slice(0, 4)
              .map((op) => (
                <button
                  key={op.id}
                  type="button"
                  onClick={() => setActiveOperator(op.id)}
                  className={`rounded-full px-2 py-0.5 font-bold ${
                    activeOperator === op.id
                      ? "bg-sky-400 text-slate-950"
                      : "bg-slate-800 text-slate-200 hover:bg-slate-700"
                  }`}
                >
                  {op.name_zh}
                </button>
              ))}
          </div>
          <div className="flex items-center gap-1">
            <button
              type="button"
              title="置顶切换"
              onClick={() => ipc?.postMessage("toggle-top")}
              className="rounded-full bg-slate-800 px-1.5 py-0.5 hover:bg-slate-700"
            >
              📌
            </button>
            <button
              type="button"
              title="关闭桌宠"
              onClick={() => {
                if (ipc) ipc.postMessage("close");
                else window.close();
              }}
              className="rounded-full bg-rose-500/80 px-1.5 py-0.5 font-bold text-white hover:bg-rose-400"
            >
              ✕
            </button>
          </div>
        </div>

        <SpinePetCanvas
          arknightsId={activeOperator}
          behavior={behavior}
          eventSignal={eventSignal}
          customFiles={null}
          transparent
          onWalkStep={(dx) => ipc?.postMessage(`move:${dx},0`)}
        />
      </div>
    );
  }

  return (
    <ThemeProvider mode="dark">
    <div className="min-h-screen bg-slate-950 pb-24 text-slate-100 md:pb-8">
      {/* Header */}
      <header className="border-b border-slate-800 bg-slate-950/90 backdrop-blur">
        <div className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-2 px-4 py-3">
          <div className="min-w-0">
            <div className="flex flex-wrap items-center gap-2">
              <span className="rounded-md bg-sky-500 px-2 py-0.5 text-xs font-black text-slate-950">
                Lilyco Desk
              </span>
              <span className="text-xs text-slate-400">
                {isEn
                  ? "Windows · Linux · Android · 1:1 Full API"
                  : "Windows · Linux · Android 三端同源 · 1:1 完整能力"}
              </span>
            </div>
            <p className="mt-1 truncate text-xs text-slate-400">
              {isEn
                ? "Spine 3.8/4.2 Pet · MechVibes++ Real OGG/M4A · Keyviz · arboard Clipboard · xcap SnowShot · chsrc · Direct-IP"
                : "Spine 3.8/4.2 骨骼桌宠 · MechVibes++ 真实 OGG/M4A 音效 · Keyviz · arboard 剪贴板 · xcap 截图贴图 · chsrc · 直连测速"}
            </p>
          </div>

          <div className="flex items-center gap-2">
            <button
              type="button"
              onClick={() => setLocale(isEn ? "zh-CN" : "en-US")}
              className="min-h-11 rounded-lg border border-slate-700 bg-slate-900 px-3 text-xs font-bold text-slate-200 hover:border-sky-400"
            >
              {isEn ? "中文" : "EN"}
            </button>
            <a
              href="/openapi.json"
              target="_blank"
              rel="noreferrer"
              className="flex min-h-11 items-center rounded-lg border border-slate-700 bg-slate-900 px-3 text-xs font-bold text-sky-300 hover:border-sky-400"
            >
              OpenAPI 3.1
            </a>
          </div>
        </div>

        {/* Desktop Tabs */}
        <nav className="mx-auto hidden max-w-6xl gap-2 px-4 pb-3 md:flex">
          {(
            [
              ["pet", isEn ? "Pet & MechVibes++ & Keyviz" : "🐾 桌宠 & 音效 & Keyviz"],
              ["clipboard", isEn ? "OS Clipboard" : "📋 系统剪贴板"],
              ["screenshot", isEn ? "SnowShot Pin" : "📸 截图贴图"],
              ["tools", isEn ? "chsrc & Direct-IP" : "⚡ chsrc & 直连加速"],
            ] as Array<[TabId, string]>
          ).map(([id, label]) => (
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
              {label}
            </button>
          ))}
        </nav>
      </header>

      <main className="mx-auto max-w-6xl px-4 py-5">
        {tab === "pet" && (
          <section className="animate-panel grid gap-4 lg:grid-cols-2">
            {/* Left: Real Spine 3.8/4.2 Pet + Keyviz + Pomodoro */}
            <div className="space-y-4 rounded-2xl border border-slate-800 bg-slate-900/80 p-4">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div className="flex items-center gap-2">
                  <span className="text-sm font-black text-sky-300">
                    {pet?.name ?? "Lumi"} · Lv.{pet?.progress.level ?? 1}
                  </span>
                  <span className="rounded-full bg-emerald-500/20 px-2 py-0.5 text-[11px] font-bold text-emerald-300">
                    {pet?.mood ?? "chill"}
                  </span>
                </div>
                <div className="flex flex-wrap items-center gap-1.5 text-xs">
                  <button
                    type="button"
                    onClick={handleLaunchOverlay}
                    className="rounded-lg bg-emerald-400 px-2.5 py-1 font-black text-slate-950 shadow hover:bg-emerald-300"
                  >
                    {isEn ? "🚀 Pop Out Always-On-Top Pet" : "🚀 弹出桌面置顶悬浮窗 (后台常驻)"}
                  </button>
                  <label className="cursor-pointer rounded-lg border border-amber-400/50 bg-amber-500/15 px-2.5 py-1 font-bold text-amber-200">
                    {isEn ? "Load .skel/.json" : "导本地 Spine"}
                    <input
                      type="file"
                      multiple
                      accept=".skel,.json,.atlas,.png"
                      onChange={(e) => setCustomSpineFiles(e.target.files)}
                      className="hidden"
                    />
                  </label>
                </div>
              </div>

              {overlayNotice && (
                <Callout
                  variant="info"
                  title={isEn ? "Desktop Pet Overlay" : "明日方舟桌面悬浮窗"}
                  description={overlayNotice}
                />
              )}

              <SpinePetCanvas
                arknightsId={activeOperator}
                behavior={behavior}
                eventSignal={eventSignal}
                customFiles={customSpineFiles}
                onAnimationsDiscovered={setDiscoveredAnims}
              />

              {/* Live2DViewerEX-Style Behavior & Animation Hook Studio */}
              <div className="space-y-2.5 rounded-xl border border-slate-800 bg-slate-950/90 p-3 text-xs">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <span className="font-black text-amber-300">
                    {isEn
                      ? "Live2DViewerEX Behavior & Animation Hooks"
                      : "🎭 Live2DViewerEX 行为与动作 Hook 定制"}
                  </span>
                  <span
                    className={`rounded-full px-2 py-0.5 font-mono text-[10px] font-bold ${
                      globalHookConnected
                        ? "bg-emerald-500/20 text-emerald-300"
                        : "bg-slate-800 text-slate-400"
                    }`}
                  >
                    {globalHookConnected ? "● 全局键鼠 Hook 已连接" : "○ 等待全局 Hook"}
                  </span>
                </div>

                {/* Clickable animation preview chips discovered from .skel */}
                {discoveredAnims.length > 0 && (
                  <div className="space-y-1">
                    <div className="text-[11px] text-slate-400">
                      {isEn ? "Click any skeleton animation to preview:" : "点击任意骨骼动作立即预览："}
                    </div>
                    <div className="flex flex-wrap gap-1">
                      {discoveredAnims.map((anim) => (
                        <button
                          key={anim}
                          type="button"
                          onClick={() =>
                            setEventSignal({
                              kind: "preview",
                              anim,
                              nonce: Date.now() + Math.random(),
                            })
                          }
                          className="rounded-md border border-slate-700 bg-slate-900 px-2 py-0.5 font-mono text-[11px] text-sky-200 hover:border-sky-400"
                        >
                          ▶ {anim}
                        </button>
                      ))}
                    </div>
                  </div>
                )}

                {/* Autonomous behavior toggles */}
                <div className="grid grid-cols-2 gap-2 pt-1">
                  <label className="flex items-center gap-2 rounded-lg bg-slate-900 px-2.5 py-2 text-slate-200">
                    <input
                      type="checkbox"
                      checked={behavior.auto_walk}
                      onChange={(e) =>
                        void updateBehavior({ ...behavior, auto_walk: e.target.checked })
                      }
                    />
                    <span>{isEn ? "Auto Patrol Walk" : "自主巡逻行走"}</span>
                  </label>
                  <label className="flex items-center gap-2 rounded-lg bg-slate-900 px-2.5 py-2 text-slate-200">
                    <input
                      type="checkbox"
                      checked={behavior.global_sound}
                      onChange={(e) =>
                        void updateBehavior({ ...behavior, global_sound: e.target.checked })
                      }
                    />
                    <span>{isEn ? "Global Key Sound" : "后台全局按键音"}</span>
                  </label>
                </div>

                <div className="grid grid-cols-2 gap-2">
                  <label className="flex items-center justify-between gap-2 rounded-lg bg-slate-900 px-2.5 py-1.5 text-[11px] text-slate-300">
                    <span>{isEn ? "Walk Speed" : "行走速度"}</span>
                    <input
                      type="range"
                      min={0.5}
                      max={3.0}
                      step={0.1}
                      value={behavior.walk_speed}
                      onChange={(e) =>
                        void updateBehavior({ ...behavior, walk_speed: Number(e.target.value) })
                      }
                      className="w-20"
                    />
                    <span className="font-mono text-sky-300">{behavior.walk_speed.toFixed(1)}×</span>
                  </label>
                  <label className="flex items-center justify-between gap-2 rounded-lg bg-slate-900 px-2.5 py-1.5 text-[11px] text-slate-300">
                    <span>{isEn ? "Sleep(s)" : "久置睡眠"}</span>
                    <input
                      type="number"
                      min={0}
                      max={600}
                      value={behavior.sleep_after_secs}
                      onChange={(e) =>
                        void updateBehavior({
                          ...behavior,
                          sleep_after_secs: Math.max(0, Number(e.target.value)),
                        })
                      }
                      className="w-14 rounded bg-slate-950 px-1.5 py-0.5 text-right font-mono text-amber-300"
                    />
                    <span>s</span>
                  </label>
                </div>

                {/* Event Hook bindings */}
                <div className="grid grid-cols-2 gap-1.5 sm:grid-cols-5">
                  {(
                    [
                      ["idle", isEn ? "Idle" : "待机"],
                      ["walk", isEn ? "Walk" : "行走"],
                      ["keystroke", isEn ? "Key" : "敲键"],
                      ["click", isEn ? "Click" : "摸头"],
                      ["sleep", isEn ? "Sleep" : "睡觉"],
                    ] as Array<[keyof PetBehaviorHooks, string]>
                  ).map(([hookKey, label]) => (
                    <label key={hookKey} className="flex flex-col gap-1 text-[10px] text-slate-400">
                      <span>{label} Hook</span>
                      <select
                        value={behavior.hooks[hookKey]}
                        onChange={(e) => updateHook(hookKey, e.target.value)}
                        className="rounded-md border border-slate-700 bg-slate-900 px-1.5 py-1 font-mono text-[11px] text-white"
                      >
                        {(discoveredAnims.length > 0
                          ? discoveredAnims
                          : ["Relax", "Move", "Sit", "Sleep", "Interact", "Special"]
                        ).map((anim) => (
                          <option key={anim} value={anim}>
                            {anim}
                          </option>
                        ))}
                      </select>
                    </label>
                  ))}
                </div>
              </div>

              {/* Arknights Operator Picker + Any-ID Downloader */}
              <div className="space-y-2 rounded-xl border border-slate-800 bg-slate-950/90 p-3">
                <div className="flex flex-wrap items-center justify-between gap-2 text-xs">
                  <span className="font-bold text-sky-300">
                    {isEn ? "Arknights Spine 3.8 Operators (Click to Switch / Download)" : "明日方舟干员桌宠（点击即切换或自动下载）"}
                  </span>
                  {opBusy && (
                    <span className="inline-flex items-center gap-1.5 text-amber-300">
                      <DotMatrixLoader variant="compact" size={16} />
                      <span>{isEn ? `Downloading ${opBusy}...` : `正在下载 ${opBusy}...`}</span>
                    </span>
                  )}
                </div>
                <div className="flex flex-wrap gap-1.5">
                  {operators.slice(0, 12).map((op) => (
                    <button
                      key={op.id}
                      type="button"
                      disabled={opBusy !== null}
                      onClick={() => void handleSelectOperator(op.id)}
                      className={`rounded-lg px-2.5 py-1 text-xs font-bold transition ${
                        activeOperator === op.id
                          ? "bg-sky-500 text-slate-950"
                          : op.downloaded
                            ? "border border-emerald-500/40 bg-emerald-950/50 text-emerald-200 hover:bg-emerald-900/60"
                            : "bg-slate-800 text-slate-300 hover:bg-slate-700"
                      }`}
                    >
                      {op.name_zh}
                      {op.downloaded ? " ✓" : " ↓"}
                    </button>
                  ))}
                </div>
                <form
                  onSubmit={(e) => {
                    e.preventDefault();
                    void handleSelectOperator(customOpId);
                  }}
                  className="flex gap-1.5"
                >
                  <input
                    value={customOpId}
                    onChange={(e) => setCustomOpId(e.target.value)}
                    placeholder={isEn ? "Any operator ID e.g. char_172_svrash" : "输入任意干员 ID 直下（如 char_172_svrash / char_103_angel）"}
                    className="min-h-9 flex-1 rounded-lg border border-slate-700 bg-slate-900 px-2.5 font-mono text-xs text-white"
                  />
                  <button
                    type="submit"
                    disabled={opBusy !== null}
                    className="min-h-9 rounded-lg bg-sky-500 px-3 text-xs font-black text-slate-950 hover:bg-sky-400 disabled:opacity-50"
                  >
                    {isEn ? "Download" : "直下切换"}
                  </button>
                </form>
              </div>

              {/* Keyviz 1:1 Visualizer Bar */}
              <div className="flex min-h-16 flex-wrap items-center justify-center gap-2 rounded-xl border border-slate-800 bg-slate-950 p-3">
                {keycaps.length === 0 ? (
                  <span className="text-xs text-slate-500">
                    {isEn
                      ? "Type any key or combo (Ctrl+Shift+K) for Keyviz"
                      : "敲击任意按键或组合键 (Ctrl+Shift+K) 触发 Keyviz 特效"}
                  </span>
                ) : (
                  keycaps.map((k) => (
                    <span
                      key={k.id}
                      className={`inline-flex items-center gap-1.5 rounded-lg px-3 py-1.5 font-mono text-xs font-black ${KEYVIZ_CLASSES[keyvizStyle]}`}
                    >
                      <span>{k.label}</span>
                      {k.count > 1 && (
                        <span className="rounded bg-amber-400 px-1 text-[10px] text-slate-950">
                          ×{k.count}
                        </span>
                      )}
                    </span>
                  ))
                )}
              </div>

              {/* Stats + Pomodoro */}
              <div className="grid grid-cols-3 gap-2 text-center text-xs">
                <div className="rounded-xl bg-slate-950 p-2">
                  <div className="text-slate-400">{isEn ? "Coins" : "摸鱼金币"}</div>
                  <div className="font-mono text-base font-black text-amber-300">
                    {pet?.progress.coins ?? 0}
                  </div>
                </div>
                <div className="rounded-xl bg-slate-950 p-2">
                  <div className="text-slate-400">{isEn ? "Keystrokes" : "今日敲键"}</div>
                  <div className="font-mono text-base font-black text-sky-300">
                    {pet?.keystrokes ?? 0}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => setPomoRunning((r) => !r)}
                  className="rounded-xl border border-slate-800 bg-slate-950 p-2 hover:border-emerald-400"
                >
                  <div className="text-slate-400">{isEn ? "Pomodoro" : "番茄钟"}</div>
                  <div className="font-mono text-base font-black text-emerald-300">
                    {pomoMin}:{pomoSec}
                  </div>
                </button>
              </div>
              <div className="h-2 overflow-hidden rounded-full bg-slate-950">
                <div
                  className="h-full bg-gradient-to-r from-sky-400 to-emerald-400 transition-all"
                  style={{ width: `${xpPct}%` }}
                />
              </div>
            </div>

            {/* Right: MechVibes++ Real Soundpacks & Keyviz Controls */}
            <div className="space-y-4 rounded-2xl border border-slate-800 bg-slate-900/80 p-4">
              <div className="flex items-center justify-between">
                <h2 className="text-sm font-black text-white">
                  {isEn ? "MechVibes++ Soundpacks (Real OGG/M4A)" : "MechVibes++ 真实机械轴/鼠标音效包"}
                </h2>
                <label className="flex items-center gap-1.5 text-xs text-slate-300">
                  <input
                    type="checkbox"
                    checked={mouseSfxEnabled}
                    onChange={(e) => setMouseSfxEnabled(e.target.checked)}
                  />
                  {isEn ? "Mouse G502 SFX" : "鼠标点击音"}
                </label>
              </div>

              <div className="space-y-2">
                {switches.map((sw) => (
                  <button
                    key={sw.id}
                    type="button"
                    onClick={() => {
                      setSwitchId(sw.id);
                      void mechVibesAudio.preloadPack(sw);
                    }}
                    className={`flex min-h-11 w-full items-center justify-between rounded-xl border px-3 py-2 text-left text-xs font-bold ${
                      switchId === sw.id
                        ? "border-sky-400 bg-sky-500/15 text-white"
                        : "border-slate-800 bg-slate-950 text-slate-300"
                    }`}
                  >
                    <span>{sw.name}</span>
                    <span className="rounded bg-slate-800 px-1.5 py-0.5 font-mono text-[10px] text-sky-300">
                      {sw.pack_url ? "REAL AUDIO" : "SYNTH"}
                    </span>
                  </button>
                ))}
              </div>

              <div className="flex items-center gap-3 text-xs">
                <span className="text-slate-400">{isEn ? "Volume" : "音量"}</span>
                <input
                  type="range"
                  min={0}
                  max={100}
                  value={volume}
                  onChange={(e) => setVolume(Number(e.target.value))}
                  className="flex-1"
                />
                <span className="w-9 text-right font-mono">{volume}%</span>
              </div>

              {/* Keyviz Style & Filter */}
              <div className="space-y-2 border-t border-slate-800 pt-3">
                <div className="flex items-center justify-between text-xs">
                  <span className="font-bold text-slate-200">
                    {isEn ? "Keyviz Style" : "Keyviz 键帽风格"}
                  </span>
                  <label className="flex items-center gap-1.5 text-slate-300">
                    <input
                      type="checkbox"
                      checked={shortcutsOnly}
                      onChange={(e) => setShortcutsOnly(e.target.checked)}
                    />
                    {isEn ? "Shortcuts Only" : "仅显示快捷键"}
                  </label>
                </div>
                <div className="grid grid-cols-4 gap-1.5">
                  {(["mechanical", "elevated", "flat", "neon"] as KeyvizStyle[]).map((st) => (
                    <button
                      key={st}
                      type="button"
                      onClick={() => setKeyvizStyle(st)}
                      className={`min-h-11 rounded-lg text-xs font-bold capitalize ${
                        keyvizStyle === st
                          ? "bg-amber-400 text-slate-950"
                          : "bg-slate-950 text-slate-300"
                      }`}
                    >
                      {st}
                    </button>
                  ))}
                </div>
              </div>

              <button
                type="button"
                onMouseDown={() => triggerInputEvent("Ctrl + K", "down", true, false)}
                onMouseUp={() => triggerInputEvent("Ctrl + K", "up", true, false)}
                className="min-h-12 w-full rounded-xl bg-sky-500 px-4 text-sm font-black text-slate-950 hover:bg-sky-400"
              >
                {isEn ? "Test Key-Down / Key-Up (Real OGG)" : "测试双段按键音 (真实 Cherry MX OGG)"}
              </button>
            </div>
          </section>
        )}

        {tab === "clipboard" && (
          <section className="animate-panel space-y-4 rounded-2xl border border-slate-800 bg-slate-900/80 p-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <button
                type="button"
                onClick={async () => {
                  try {
                    await syncOsClipboard();
                    await reloadClips();
                    setClipToast(isEn ? "Synced from OS clipboard!" : "已从系统剪贴板同步！");
                  } catch (e) {
                    setClipToast(String(e));
                  }
                }}
                className="min-h-11 rounded-xl bg-emerald-500 px-4 text-xs font-black text-slate-950 hover:bg-emerald-400"
              >
                {isEn ? "Pull Real OS Clipboard (arboard)" : "📥 读取真实系统剪贴板 (arboard)"}
              </button>
              <input
                value={clipSearch}
                onChange={(e) => {
                  setClipSearch(e.target.value);
                  void reloadClips(e.target.value);
                }}
                placeholder={isEn ? "Search history..." : "搜索剪贴板历史..."}
                className="min-h-11 flex-1 rounded-xl border border-slate-700 bg-slate-950 px-3 text-base text-white"
              />
            </div>

            {clipToast && (
              <Callout
                variant="info"
                title={isEn ? "Clipboard Status" : "剪贴板同步状态"}
                description={clipToast}
              />
            )}

            <form
              onSubmit={async (e) => {
                e.preventDefault();
                if (!clipInput.trim()) return;
                await pushClipboard(clipInput.trim(), cfg?.platform_os ?? "web");
                setClipInput("");
                await reloadClips();
              }}
              className="flex flex-col gap-2 sm:flex-row"
            >
              <input
                value={clipInput}
                onChange={(e) => setClipInput(e.target.value)}
                placeholder={isEn ? "Save snippet..." : "输入或粘贴常用代码片段..."}
                className="min-h-11 flex-1 rounded-xl border border-slate-700 bg-slate-950 px-3 text-base text-white"
              />
              <button
                type="submit"
                className="min-h-11 rounded-xl bg-sky-500 px-5 text-sm font-black text-slate-950"
              >
                {isEn ? "Save" : "保存"}
              </button>
            </form>

            <div className="space-y-2">
              {clips.map((c) => (
                <div
                  key={c.id}
                  className="flex flex-wrap items-center justify-between gap-2 rounded-xl border border-slate-800 bg-slate-950 p-3 text-xs"
                >
                  <span className="min-w-0 flex-1 break-all font-mono text-slate-200">
                    {c.pinned ? "📌 " : ""}
                    {c.content}
                  </span>
                  <div className="flex items-center gap-1.5">
                    <button
                      type="button"
                      onClick={async () => {
                        await copyClipboardToOs(c.id).catch(() => {});
                        setClipToast(isEn ? "Copied to OS!" : "已写入系统剪贴板！");
                      }}
                      className="rounded-lg bg-slate-800 px-2.5 py-1.5 font-bold text-sky-300"
                    >
                      {isEn ? "Copy" : "复制"}
                    </button>
                    <button
                      type="button"
                      onClick={async () => {
                        await toggleClipboardPin(c.id);
                        await reloadClips();
                      }}
                      className="rounded-lg bg-slate-800 px-2.5 py-1.5 font-bold text-amber-300"
                    >
                      {c.pinned ? "Unpin" : "Pin"}
                    </button>
                    <button
                      type="button"
                      onClick={async () => {
                        await deleteClipboardItem(c.id);
                        await reloadClips();
                      }}
                      className="rounded-lg bg-slate-800 px-2.5 py-1.5 font-bold text-rose-300"
                    >
                      ✕
                    </button>
                  </div>
                </div>
              ))}
            </div>
          </section>
        )}

        {tab === "screenshot" && (
          <section className="animate-panel space-y-4 rounded-2xl border border-slate-800 bg-slate-900/80 p-4">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div>
                <h2 className="text-sm font-black text-white">
                  {isEn ? "SnowShot-Style Screen Capture & Pin (xcap)" : "SnowShot 风格真实跨平台截图贴图 (xcap)"}
                </h2>
                <p className="text-xs text-slate-400">
                  {monitors.length > 0
                    ? `${monitors.length} monitor(s) detected`
                    : "Click Capture to grab primary display"}
                </p>
              </div>
              <div className="flex flex-wrap gap-2">
                {(monitors.length > 0 ? monitors : [{ id: 0, name: "Primary", width: 0, height: 0 }]).map(
                  (m) => (
                    <button
                      key={m.id}
                      type="button"
                      disabled={shotBusy}
                      onClick={() => handleCapture(m.id)}
                      className="min-h-11 rounded-xl bg-sky-500 px-4 text-xs font-black text-slate-950 hover:bg-sky-400 disabled:opacity-50"
                    >
                      {shotBusy
                        ? "..."
                        : `📸 ${isEn ? "Capture" : "截取"} ${m.name} ${m.width ? `(${m.width}×${m.height})` : ""}`}
                    </button>
                  )
                )}
              </div>
            </div>

            {shotBusy && (
              <div className="flex items-center gap-3 rounded-xl border border-slate-800 bg-slate-950/80 px-4 py-3 text-xs text-sky-300">
                <DotMatrixLoader variant="compact" />
                <span>{isEn ? "Capturing screen via xcap..." : "正在通过 xcap 抓取屏幕帧..."}</span>
              </div>
            )}

            {shotError && (
              <Callout
                variant="danger"
                title={isEn ? "Capture Failed" : "截屏失败"}
                description={shotError}
              />
            )}

            <div className="grid gap-4 md:grid-cols-2">
              {pinnedShots.map((s, idx) => (
                <div
                  key={idx}
                  className="overflow-hidden rounded-xl border border-amber-400/50 bg-slate-950 shadow-xl"
                >
                  <div className="flex items-center justify-between bg-slate-900 px-3 py-1.5 text-xs">
                    <span className="font-bold text-amber-300">
                      📌 {s.monitor_name} ({s.width}×{s.height})
                    </span>
                    <a
                      href={s.data_url}
                      download={`lilyco-shot-${idx + 1}.png`}
                      className="font-bold text-sky-300 hover:underline"
                    >
                      PNG ↓
                    </a>
                  </div>
                  <img src={s.data_url} alt={s.monitor_name} className="w-full object-contain" />
                </div>
              ))}
            </div>
          </section>
        )}

        {tab === "tools" && (
          <section className="animate-panel grid gap-4 md:grid-cols-2">
            {/* Watt Toolkit Direct-IP & Hosts Accelerator */}
            <div className="space-y-3 rounded-2xl border border-slate-800 bg-slate-900/80 p-4">
              <h2 className="text-sm font-black text-emerald-300">
                {isEn ? "Direct-IP Accelerator (GitHub / Steam)" : "⚡ GitHub / Steam 优选直连 IP 测速 & Hosts 生成"}
              </h2>
              <button
                type="button"
                disabled={probing}
                onClick={async () => {
                  setProbing(true);
                  try {
                    setAccelReport(await runAccelProbe());
                  } finally {
                    setProbing(false);
                  }
                }}
                className="min-h-11 w-full rounded-xl bg-emerald-500 px-4 text-sm font-black text-slate-950 hover:bg-emerald-400 disabled:opacity-50"
              >
                {probing ? "..." : isEn ? "Race All Resolved IPs" : "一键竞速测速全部节点"}
              </button>
              {probing && (
                <div className="flex items-center gap-3 rounded-xl border border-slate-800 bg-slate-950/80 px-4 py-3 text-xs text-emerald-300">
                  <DotMatrixLoader variant="compact" />
                  <span>{isEn ? "Racing DNS + TCP latency across all endpoints..." : "正在对全部 GitHub / Steam 节点进行多 IP 竞速测速..."}</span>
                </div>
              )}
              {accelReport && (
                <>
                  <div className="rounded-xl border border-slate-800 bg-slate-950 p-3">
                    <BarChartCondensed
                      data={accelReport.results.map((r) => ({
                        node: r.label.split(" ")[0] ?? r.id,
                        latencyMs: r.latency_ms ?? 0,
                      }))}
                      categoryKey="node"
                      height={180}
                    />
                  </div>
                  <div className="space-y-1.5">
                    {accelReport.results.map((p) => (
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
                  <pre className="overflow-x-auto rounded-xl border border-slate-800 bg-slate-950 p-3 font-mono text-[11px] text-sky-200">
                    {accelReport.hosts_block}
                  </pre>
                </>
              )}
            </div>

            {/* Real chsrc Sidecar (ls / measure / get / set / reset) */}
            <div className="space-y-3 rounded-2xl border border-slate-800 bg-slate-900/80 p-4">
              <h2 className="text-sm font-black text-amber-300">
                {isEn ? "chsrc Mirror Switcher (Real CLI Sidecar)" : "🔧 chsrc 全平台换源 (真实 CLI Sidecar)"}
              </h2>
              <div className="grid grid-cols-2 gap-2">
                <select
                  value={chsrcAction}
                  onChange={(e) => setChsrcAction(e.target.value)}
                  className="min-h-11 rounded-xl border border-slate-700 bg-slate-950 px-3 text-base text-white"
                >
                  <option value="ls">ls (列出源)</option>
                  <option value="measure">measure (测速)</option>
                  <option value="get">get (当前源)</option>
                  <option value="set">set (一键换源)</option>
                  <option value="reset">reset (恢复默认)</option>
                </select>
                <select
                  value={chsrcTarget}
                  onChange={(e) => setChsrcTarget(e.target.value)}
                  className="min-h-11 rounded-xl border border-slate-700 bg-slate-950 px-3 text-base text-white"
                >
                  {CHSRC_TARGETS.map((tgt) => (
                    <option key={tgt} value={tgt}>
                      {tgt}
                    </option>
                  ))}
                </select>
              </div>
              <button
                type="button"
                onClick={handleChsrc}
                className="min-h-11 w-full rounded-xl bg-amber-400 px-4 text-sm font-black text-slate-950 hover:bg-amber-300"
              >
                {isEn ? `Run chsrc ${chsrcAction}` : `执行 chsrc ${chsrcAction} ${chsrcAction === "ls" ? "" : chsrcTarget}`}
              </button>
              {chsrcLog && (
                <pre className="max-h-72 overflow-auto rounded-xl border border-slate-800 bg-slate-950 p-3 font-mono text-[11px] whitespace-pre-wrap text-slate-300">
                  {chsrcLog}
                </pre>
              )}
            </div>
          </section>
        )}
      </main>

      {/* Mobile Bottom TabBar (4 tabs, zero horizontal overflow) */}
      <nav
        className="fixed inset-x-0 bottom-0 z-20 grid grid-cols-4 border-t border-slate-800 bg-slate-950/95 md:hidden"
        style={{ paddingBottom: "env(safe-area-inset-bottom)" }}
      >
        {(
          [
            ["pet", isEn ? "Pet" : "桌宠"],
            ["clipboard", isEn ? "Clip" : "剪贴板"],
            ["screenshot", isEn ? "Shot" : "截图"],
            ["tools", isEn ? "Tools" : "工具"],
          ] as Array<[TabId, string]>
        ).map(([id, label]) => (
          <button
            key={id}
            type="button"
            onClick={() => setTab(id)}
            className={`min-h-12 text-xs font-bold ${
              tab === id ? "text-sky-400" : "text-slate-400"
            }`}
          >
            {label}
          </button>
        ))}
      </nav>
    </div>
    </ThemeProvider>
  );
}

export default App;
