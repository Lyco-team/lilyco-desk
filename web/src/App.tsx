import React, { useCallback, useEffect, useMemo, useState } from "react";
import {
  Brain,
  Camera,
  ClipboardList,
  ExternalLink,
  Moon,
  Sparkles,
  Sun,
  Zap,
} from "lucide-react";
import {
  ArknightsOperatorInfo,
  ConfigResponse,
  DEFAULT_BEHAVIOR,
  KeyPhase,
  LocaleKey,
  PetBehaviorConfig,
  PetBehaviorHooks,
  PetState,
  SwitchProfile,
  downloadArknightsOperator,
  fetchArknightsOperators,
  fetchConfig,
  fetchPet,
  fetchPetBehavior,
  launchNativeOverlay,
  savePetBehavior,
  searchArknightsOperators,
  sendBrainChat,
  sendKeystroke,
  triggerAmbientCompanion,
} from "./api/client";
import "@lyco-team/lilyco-ui/openui.css";
import { ThemeProvider } from "@lyco-team/lilyco-ui/openui";
import { mechVibesAudio } from "./audio/mechvibesAudio";
import { BrainStudioPanel } from "./components/BrainStudioPanel";
import { I18nProvider, detectHostLocale, makeTranslator } from "./i18n";
import { PetEventSignal, SpinePetCanvas } from "./components/SpinePetCanvas";
import { FloatingKeycap, KeyvizStyle, PetPanel } from "./components/PetPanel";
import { ClipboardPanel } from "./components/panels/ClipboardPanel";
import { ScreenshotPanel } from "./components/panels/ScreenshotPanel";
import { ToolsPanel } from "./components/panels/ToolsPanel";

type TabId = "pet" | "brain" | "clipboard" | "screenshot" | "tools";

function prettyKeyLabel(raw: string): string {
  const s = raw.trim().replace(/^Key/, "");
  const map: Record<string, string> = {
    ControlLeft: "Ctrl",
    ControlRight: "Ctrl",
    Control: "Ctrl",
    ShiftLeft: "Shift",
    ShiftRight: "Shift",
    AltLeft: "Alt",
    AltRight: "Alt",
    MetaLeft: "Super",
    MetaRight: "Super",
    Backspace: "⌫",
    Return: "↵",
    Enter: "↵",
    Space: "␣",
    Escape: "Esc",
    Tab: "Tab",
    Left: "L-Click",
    Right: "R-Click",
    Middle: "M-Click",
  };
  return map[s] ?? (s.length === 1 ? s.toUpperCase() : s);
}

export function App() {
  const urlParams = new URLSearchParams(window.location.search);
  const isOverlayMode = urlParams.get("mode") === "overlay";
  const initialOp = urlParams.get("op") || "char_002_amiya";

  const [mojiMode, setMojiMode] = useState<"dark" | "light">("dark");
  const [tab, setTab] = useState<TabId>("pet");
  const [locale, setLocale] = useState<LocaleKey>(() => detectHostLocale());
  const [cfg, setCfg] = useState<ConfigResponse | null>(null);
  const [pet, setPet] = useState<PetState | null>(null);

  // Arknights Operators + Chinese Fuzzy Search
  const [operators, setOperators] = useState<ArknightsOperatorInfo[]>([]);
  const [searchQuery, setSearchQuery] = useState("");
  const [searchResults, setSearchResults] = useState<ArknightsOperatorInfo[] | null>(null);
  const [activeOperator, setActiveOperator] = useState<string>(initialOp);
  const [opBusy, setOpBusy] = useState<string | null>(null);
  const [overlayNotice, setOverlayNotice] = useState<string | null>(null);
  const [customSpineFiles, setCustomSpineFiles] = useState<FileList | null>(null);
  const [overlayBarVisible, setOverlayBarVisible] = useState(false);
  const [overlayChatOpen, setOverlayChatOpen] = useState(false);
  const [overlayChatInput, setOverlayChatInput] = useState("");
  const [overlayBubble, setOverlayBubble] = useState<string | null>(null);
  const [overlayVoiceEnabled, setOverlayVoiceEnabled] = useState(true);
  const overlayBarTimerRef = React.useRef<number | null>(null);
  const overlayBubbleTimerRef = React.useRef<number | null>(null);

  const speakLine = useCallback(
    (text: string) => {
      if (!overlayVoiceEnabled || typeof window === "undefined" || !("speechSynthesis" in window)) {
        return;
      }
      window.speechSynthesis.cancel();
      const utt = new SpeechSynthesisUtterance(text);
      utt.lang = "zh-CN";
      utt.rate = 1.05;
      utt.pitch = 1.15;
      window.speechSynthesis.speak(utt);
    },
    [overlayVoiceEnabled]
  );

  const showBubble = useCallback(
    (text: string, speak = true) => {
      setOverlayBubble(text);
      if (speak) speakLine(text);
      if (overlayBubbleTimerRef.current) window.clearTimeout(overlayBubbleTimerRef.current);
      overlayBubbleTimerRef.current = window.setTimeout(() => {
        setOverlayBubble(null);
      }, 7000);
    },
    [speakLine]
  );

  const flashOverlayBar = useCallback(() => {
    setOverlayBarVisible(true);
    if (overlayBarTimerRef.current) window.clearTimeout(overlayBarTimerRef.current);
    overlayBarTimerRef.current = window.setTimeout(() => {
      setOverlayBarVisible(false);
    }, 3500);
  }, []);

  // Event-driven autonomous MiniCPM companion care (every 4 minutes in overlay mode)
  useEffect(() => {
    if (!isOverlayMode) return;
    const runCare = async (trigger: string) => {
      try {
        const opName =
          operators.find((o) => o.id === activeOperator)?.name_zh ?? t("brain_ambient_name");
        const res = await triggerAmbientCompanion({
          operator_id: activeOperator,
          operator_name: opName,
          trigger,
        });
        showBubble(res.bubble_text, true);
      } catch {
        /* ignore offline */
      }
    };
    const initTimer = window.setTimeout(() => void runCare("timer"), 12000);
    const loop = window.setInterval(() => void runCare("timer"), 240_000);
    return () => {
      window.clearTimeout(initTimer);
      window.clearInterval(loop);
    };
  }, [isOverlayMode, activeOperator, operators, showBubble]);

  // Live2DViewerEX Behavior & Global Hook
  const [behavior, setBehavior] = useState<PetBehaviorConfig>(DEFAULT_BEHAVIOR);
  const [discoveredAnims, setDiscoveredAnims] = useState<string[]>([]);
  const [eventSignal, setEventSignal] = useState<PetEventSignal>({
    kind: "keystroke",
    nonce: 0,
  });
  const [globalHookConnected, setGlobalHookConnected] = useState(false);

  // MechVibes v3.5 & Keyviz
  const [switchId, setSwitchId] = useState("eg-oreo");
  const [mouseSfxEnabled, setMouseSfxEnabled] = useState(true);
  const [volume, setVolume] = useState(75);
  const [keyvizStyle, setKeyvizStyle] = useState<KeyvizStyle>("mechanical");
  const [shortcutsOnly, setShortcutsOnly] = useState(false);
  const [keycaps, setKeycaps] = useState<FloatingKeycap[]>([]);

  // Pomodoro
  const [pomoSecs, setPomoSecs] = useState(25 * 60);
  const [pomoRunning, setPomoRunning] = useState(false);

  const isEn = locale === "en-US";
  const t = useMemo(() => makeTranslator(cfg?.config.i18n, locale), [cfg, locale]);
  const keyboardSwitches = useMemo(
    () => (cfg?.switches ?? []).filter((s) => s.kind === "keyboard"),
    [cfg]
  );
  const mouseProfile = useMemo(
    () => cfg?.switches.find((s) => s.kind === "mouse"),
    [cfg]
  );
  const activeSwitch: SwitchProfile | undefined = useMemo(
    () => keyboardSwitches.find((s) => s.id === switchId) ?? keyboardSwitches[0],
    [keyboardSwitches, switchId]
  );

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
    fetchPetBehavior().then(setBehavior).catch(() => {});
  }, []);

  const reloadOperators = useCallback(async () => {
    try {
      setOperators(await fetchArknightsOperators());
    } catch {
      /* backend starting */
    }
  }, []);

  useEffect(() => {
    void reloadOperators();
  }, [reloadOperators]);

  // Debounced Chinese / English / Fuzzy Arknights search
  useEffect(() => {
    const q = searchQuery.trim();
    if (!q) {
      setSearchResults(null);
      return;
    }
    const timer = window.setTimeout(() => {
      searchArknightsOperators(q)
        .then(setSearchResults)
        .catch(() => {});
    }, 180);
    return () => window.clearTimeout(timer);
  }, [searchQuery]);

  useEffect(() => {
    if (!pomoRunning) return;
    const timer = window.setInterval(() => {
      setPomoSecs((s) => (s > 0 ? s - 1 : 0));
    }, 1000);
    return () => window.clearInterval(timer);
  }, [pomoRunning]);

  const pushKeycap = useCallback(
    (rawLabel: string, isShortcut: boolean) => {
      if (shortcutsOnly && !isShortcut) return;
      const label = prettyKeyLabel(rawLabel);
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
    },
    [shortcutsOnly]
  );

  const triggerInputEvent = useCallback(
    (label: string, phase: KeyPhase, isShortcut: boolean, isMouse = false) => {
      const profile = isMouse ? mouseProfile : activeSwitch;
      if (profile) {
        mechVibesAudio.volume = volume / 100;
        mechVibesAudio.play(profile, phase, label);
      }
      if (phase === "down") {
        setEventSignal({ kind: "keystroke", nonce: Date.now() + Math.random() });
        pushKeycap(label, isShortcut);
      }
      if (profile) {
        sendKeystroke(label, phase, profile.id)
          .then((res) => setPet(res.pet))
          .catch(() => {});
      }
    },
    [activeSwitch, mouseProfile, volume, pushKeycap]
  );

  // In-window keyboard & mouse listeners
  useEffect(() => {
    const formatCombo = (e: KeyboardEvent): { label: string; isShortcut: boolean } => {
      const parts: string[] = [];
      if (e.ctrlKey && e.key !== "Control") parts.push("Ctrl");
      if (e.altKey && e.key !== "Alt") parts.push("Alt");
      if (e.shiftKey && e.key !== "Shift") parts.push("Shift");
      if (e.metaKey && e.key !== "Meta") parts.push("Super");
      const k = prettyKeyLabel(e.key === " " ? "Space" : e.key);
      if (!parts.includes(k)) parts.push(k);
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
      triggerInputEvent(e.button === 2 ? "Right" : "Left", "down", false, true);
    };
    const onMouseUp = (e: MouseEvent) => {
      if (!mouseSfxEnabled) return;
      if (e.target instanceof HTMLButtonElement || e.target instanceof HTMLInputElement) return;
      triggerInputEvent(e.button === 2 ? "Right" : "Left", "up", false, true);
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

  // Global OS Input Hook WebSocket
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
            const rawLabel = msg.label ?? "KeyA";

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
                mechVibesAudio.play(profile, phase, rawLabel);
              }
            }
            if (phase === "down") {
              setEventSignal({ kind: "keystroke", nonce: Date.now() + Math.random() });
              pushKeycap(rawLabel, false);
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
  }, [
    activeSwitch,
    mouseProfile,
    volume,
    mouseSfxEnabled,
    behavior.global_sound,
    isOverlayMode,
    pushKeycap,
  ]);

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

  const updateBehavior = async (next: PetBehaviorConfig) => {
    setBehavior(next);
    try {
      setBehavior(await savePetBehavior(next));
    } catch {
      /* keep optimistic state */
    }
  };

  const updateHook = (key: keyof PetBehaviorHooks, anim: string) => {
    void updateBehavior({ ...behavior, hooks: { ...behavior.hooks, [key]: anim } });
  };

  const handleSelectOperator = async (queryOrId: string) => {
    const clean = queryOrId.trim();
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
      const res = await downloadArknightsOperator(clean);
      await reloadOperators();
      setCustomSpineFiles(null);
      setActiveOperator(res.resolved_id);
      setOverlayNotice(t("op_switched", { name: res.name_zh, id: res.resolved_id }));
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
      setOverlayNotice(t("overlay_launched"));
    } catch (err) {
      setOverlayNotice(String(err));
    }
  };

  const xpPct = pet ? Math.min(100, Math.round((pet.progress.xp / pet.progress.xp_next) * 100)) : 0;
  const pomoMin = String(Math.floor(pomoSecs / 60)).padStart(2, "0");
  const pomoSec = String(pomoSecs % 60).padStart(2, "0");
  const displayedOperators = searchResults ?? operators.slice(0, 14);
  const activeOpInfo = operators.find((o) => o.id === activeOperator);

  // Native Always-On-Top Transparent Overlay Mode (`?mode=overlay`)
  if (isOverlayMode) {
    const ipc = (window as unknown as { ipc?: { postMessage: (msg: string) => void } }).ipc;
    const downloadedOps = operators.filter((o) => o.downloaded);
    return (
      <div
        className="relative flex h-screen w-screen flex-col items-center justify-end overflow-hidden bg-transparent select-none"
        onMouseDown={(e) => {
          if ((e.target as HTMLElement).closest("button, form, input")) return;
          ipc?.postMessage("drag");
        }}
        onClick={(e) => {
          if ((e.target as HTMLElement).closest("button, form, input")) {
            flashOverlayBar();
            return;
          }
          flashOverlayBar();
          setEventSignal({ kind: "click", nonce: Date.now() + Math.random() });
        }}
      >
        <div
          className={`absolute top-2 right-2 left-2 z-20 flex items-center justify-between gap-1 rounded-full bg-[#171717]/85 px-2.5 py-1 text-[11px] text-[#ececec] backdrop-blur transition-opacity duration-300 ${
            overlayBarVisible || overlayChatOpen
              ? "pointer-events-auto opacity-100"
              : "pointer-events-none opacity-0"
          }`}
        >
          <div className="flex items-center gap-1 overflow-x-auto">
            {(downloadedOps.length > 0
              ? downloadedOps
              : [
                  { id: "char_002_amiya", name_zh: isEn ? "Amiya" : t("brain_ambient_name") },
                  { id: "char_350_surtr", name_zh: isEn ? "Surtr" : "史尔特尔" },
                ]
            )
              .slice(0, 3)
              .map((op) => (
                <button
                  key={op.id}
                  type="button"
                  onClick={() => setActiveOperator(op.id)}
                  className={`min-h-11 rounded-full px-2 py-0.5 font-medium ${
                    activeOperator === op.id
                      ? "bg-[#ececec] text-[#171717]"
                      : "bg-[#2a2a2a] text-[#ececec] hover:bg-[#3a3a3a]"
                  }`}
                >
                  {op.name_zh}
                </button>
              ))}
          </div>
          <div className="flex items-center gap-1">
            <button
              type="button"
              title={t("overlay_chat_title")}
              onClick={() => setOverlayChatOpen((o) => !o)}
              className={`min-h-11 min-w-11 rounded-full px-1.5 py-0.5 ${
                overlayChatOpen ? "bg-[#ececec] text-[#171717]" : "bg-[#2a2a2a] hover:bg-[#3a3a3a]"
              }`}
            >
              💬
            </button>
            <button
              type="button"
              title={t("overlay_voice_title")}
              onClick={() => setOverlayVoiceEnabled((v) => !v)}
              className="min-h-11 min-w-11 rounded-full bg-[#2a2a2a] px-1.5 py-0.5 hover:bg-[#3a3a3a]"
            >
              {overlayVoiceEnabled ? "🔊" : "🔇"}
            </button>
            <button
              type="button"
              title={t("overlay_pin_title")}
              onClick={() => ipc?.postMessage("toggle-top")}
              className="min-h-11 min-w-11 rounded-full bg-[#2a2a2a] px-1.5 py-0.5 hover:bg-[#3a3a3a]"
            >
              📌
            </button>
            <button
              type="button"
              title={t("overlay_close_title")}
              onClick={() => {
                if (ipc) ipc.postMessage("close");
                else window.close();
              }}
              className="min-h-11 min-w-11 rounded-full bg-[#3a3a3a] px-1.5 py-0.5 text-white hover:bg-rose-500"
            >
              ✕
            </button>
          </div>
        </div>

        {/* Speech bubble above pet */}
        {overlayBubble && (
          <div className="pointer-events-none absolute top-11 right-3 left-3 z-20 rounded-2xl border border-white/15 bg-[#171717]/88 px-3 py-2 text-center text-xs leading-relaxed text-[#ececec] shadow-lg backdrop-blur">
            {overlayBubble}
          </div>
        )}

        {/* Inline MiniCPM chat drawer right on the floating pet */}
        {overlayChatOpen && (
          <form
            onSubmit={async (e) => {
              e.preventDefault();
              const q = overlayChatInput.trim();
              if (!q) return;
              setOverlayChatInput("");
              showBubble(t("overlay_thinking"), false);
              try {
                const res = await sendBrainChat(q);
                showBubble(res.reply, true);
              } catch (err) {
                showBubble(String(err), false);
              }
            }}
            className="absolute right-3 bottom-2 left-3 z-30 flex items-center gap-1.5 rounded-full border border-white/20 bg-[#171717]/90 py-1 pr-1.5 pl-3 text-xs text-[#ececec] shadow-xl backdrop-blur"
          >
            <input
              value={overlayChatInput}
              onChange={(e) => setOverlayChatInput(e.target.value)}
              placeholder={t("overlay_chat_placeholder")}
              className="min-w-0 flex-1 bg-transparent text-base text-white outline-none placeholder:text-[#9a9a9a] sm:text-xs"
            />
            <button
              type="submit"
              className="min-h-11 rounded-full bg-[#ececec] px-2.5 py-1 text-[11px] font-semibold text-[#171717]"
            >
              {t("overlay_send")}
            </button>
          </form>
        )}

        <SpinePetCanvas
          key={`${activeOperator}:${activeOpInfo?.downloaded ? "live" : "demo"}`}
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

  const navItems: Array<{ id: TabId; label: string; icon: React.ReactNode }> = [
    { id: "pet", label: t("nav_pet"), icon: <Sparkles className="h-4 w-4" /> },
    { id: "brain", label: t("nav_brain"), icon: <Brain className="h-4 w-4" /> },
    { id: "clipboard", label: t("nav_clipboard"), icon: <ClipboardList className="h-4 w-4" /> },
    { id: "screenshot", label: t("nav_screenshot"), icon: <Camera className="h-4 w-4" /> },
    { id: "tools", label: t("nav_tools"), icon: <Zap className="h-4 w-4" /> },
  ];

  return (
    <ThemeProvider mode={mojiMode}>
      <I18nProvider i18n={cfg?.config.i18n} locale={locale}>
      <div
        data-lilyco-theme="moji"
        data-mode={mojiMode}
        className="moji-shell grid grid-cols-1 md:grid-cols-[248px_minmax(0,1fr)]"
      >
        {/* Left Moji Editorial Rail (Desktop) */}
        <aside className="moji-rail sticky top-0 hidden h-dvh flex-col justify-between p-4 md:flex">
          <div className="space-y-6">
            <div className="px-2 pt-1">
              <div className="flex items-center gap-2">
                <span className="inline-flex h-6 w-6 items-center justify-center rounded-md bg-[var(--moji-text)] text-xs font-bold text-[var(--moji-rail)]">
                  墨
                </span>
                <span className="text-[15px] font-semibold tracking-tight">Lilyco Desk</span>
              </div>
              <p className="mt-1.5 text-xs text-[var(--moji-muted)]">
                {t("brand_subtitle")}
              </p>
            </div>

            <nav className="flex flex-col gap-1">
              {navItems.map((item) => (
                <button
                  key={item.id}
                  type="button"
                  onClick={() => setTab(item.id)}
                  className={`flex min-h-11 items-center gap-3 rounded-xl px-3 text-left text-sm font-medium transition ${
                    tab === item.id
                      ? "bg-[var(--moji-active)] text-[var(--moji-text)]"
                      : "text-[var(--moji-muted)] hover:bg-[var(--moji-hover)] hover:text-[var(--moji-text)]"
                  }`}
                >
                  {item.icon}
                  <span>{item.label}</span>
                </button>
              ))}
            </nav>

            <div className="border-t border-[var(--moji-line)] pt-4">
              <button
                type="button"
                onClick={handleLaunchOverlay}
                className="flex min-h-11 w-full items-center justify-center gap-2 rounded-full bg-[var(--moji-text)] px-4 text-xs font-semibold text-[var(--moji-rail)] transition hover:opacity-90"
              >
                <Sparkles className="h-3.5 w-3.5" />
                <span>{t("btn_overlay_pet")}</span>
              </button>
              <div className="mt-3 flex items-center gap-2 px-2 text-[11px] text-[var(--moji-muted)]">
                <span
                  className={`h-2 w-2 rounded-full ${
                    globalHookConnected ? "bg-emerald-500" : "bg-[var(--moji-line)]"
                  }`}
                />
                <span>
                  {globalHookConnected ? t("hook_connected") : t("hook_waiting")}
                </span>
              </div>
            </div>
          </div>

          <div className="space-y-2 border-t border-[var(--moji-line)] pt-3">
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={() => setMojiMode((m) => (m === "dark" ? "light" : "dark"))}
                className="moji-pill-btn flex min-h-11 flex-1 items-center justify-center gap-1.5 px-3 text-xs font-medium"
              >
                {mojiMode === "dark" ? <Sun className="h-3.5 w-3.5" /> : <Moon className="h-3.5 w-3.5" />}
                <span>{mojiMode === "dark" ? t("theme_light_btn") : t("theme_dark_btn")}</span>
              </button>
              <button
                type="button"
                onClick={() => setLocale(isEn ? "zh-CN" : "en-US")}
                className="moji-pill-btn min-h-11 min-w-11 px-3 text-xs font-medium"
              >
                {t("lang_switch_label")}
              </button>
            </div>
            <a
              href="/openapi.json"
              target="_blank"
              rel="noreferrer"
              className="flex min-h-11 items-center justify-between rounded-xl px-2.5 text-xs text-[var(--moji-muted)] hover:bg-[var(--moji-hover)] hover:text-[var(--moji-text)]"
            >
              <span>OpenAPI 3.1 Spec</span>
              <ExternalLink className="h-3.5 w-3.5" />
            </a>
          </div>
        </aside>

        {/* Main Editorial Studio Column */}
        <main className="mx-auto w-full max-w-[940px] px-4 pt-6 pb-28 md:px-10 md:py-10">
          {/* Mobile Top Bar */}
          <div className="mb-5 flex items-center justify-between md:hidden">
            <div className="flex items-center gap-2">
              <span className="inline-flex h-6 w-6 items-center justify-center rounded-md bg-[var(--moji-text)] text-xs font-bold text-[var(--moji-rail)]">
                墨
              </span>
              <span className="text-sm font-semibold">Lilyco Desk</span>
            </div>
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={handleLaunchOverlay}
                className="min-h-11 rounded-full bg-[var(--moji-text)] px-3 py-1.5 text-xs font-semibold text-[var(--moji-rail)]"
              >
                {t("mobile_overlay_btn")}
              </button>
              <button
                type="button"
                onClick={() => setMojiMode((m) => (m === "dark" ? "light" : "dark"))}
                className="moji-pill-btn min-h-11 px-3 text-xs"
              >
                {mojiMode === "dark" ? t("theme_light_short") : t("theme_dark_short")}
              </button>
              <button
                type="button"
                onClick={() => setLocale(isEn ? "zh-CN" : "en-US")}
                aria-label={t("lang_switch_label")}
                className="moji-pill-btn min-h-11 min-w-11 px-3 text-xs font-semibold"
              >
                {t("lang_switch_label")}
              </button>
            </div>
          </div>

          {tab === "pet" && (
            <PetPanel
              ctx={{
                pet,
                xpPct,
                activeOperator,
                activeOpInfo,
                searchQuery,
                setSearchQuery,
                handleSelectOperator: (q) => void handleSelectOperator(q),
                opBusy,
                displayedOperators,
                overlayNotice,
                customSpineFiles,
                setCustomSpineFiles,
                eventSignal,
                setEventSignal,
                discoveredAnims,
                setDiscoveredAnims,
                behavior,
                updateBehavior: (next) => void updateBehavior(next),
                updateHook,
                keyboardSwitches,
                switchId,
                setSwitchId,
                volume,
                setVolume,
                mouseSfxEnabled,
                setMouseSfxEnabled,
                keycaps,
                keyvizStyle,
                setKeyvizStyle,
                shortcutsOnly,
                setShortcutsOnly,
                pomoRunning,
                setPomoRunning,
                pomoMin,
                pomoSec,
              }}
            />
          )}

          {tab === "brain" && <BrainStudioPanel />}

          {tab === "clipboard" && <ClipboardPanel platformOs={cfg?.platform_os ?? "web"} />}

          {tab === "screenshot" && <ScreenshotPanel />}

          {tab === "tools" && <ToolsPanel />}
        </main>

        {/* Mobile Bottom TabBar */}
        <nav
          className="fixed inset-x-0 bottom-0 z-20 grid grid-cols-5 border-t border-[var(--moji-line)] bg-[var(--moji-rail)] md:hidden"
          style={{ paddingBottom: "env(safe-area-inset-bottom)" }}
        >
          {navItems.map((item) => (
            <button
              key={item.id}
              type="button"
              onClick={() => setTab(item.id)}
              className={`flex min-h-13 flex-col items-center justify-center gap-0.5 text-[11px] font-medium ${
                tab === item.id ? "text-[var(--moji-text)]" : "text-[var(--moji-muted)]"
              }`}
            >
              {item.icon}
              <span>{item.label}</span>
            </button>
          ))}
        </nav>
      </div>
      </I18nProvider>
    </ThemeProvider>
  );
}

export default App;
