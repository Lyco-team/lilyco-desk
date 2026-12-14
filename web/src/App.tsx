import React, { useCallback, useEffect, useMemo, useState } from "react";
import {
  Brain,
  Camera,
  ClipboardList,
  ExternalLink,
  Keyboard,
  Moon,
  Search,
  Sparkles,
  Sun,
  Terminal,
  Upload,
  Volume2,
  Zap,
} from "lucide-react";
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
  searchArknightsOperators,
  sendBrainChat,
  sendKeystroke,
  syncOsClipboard,
  toggleClipboardPin,
  triggerAmbientCompanion,
} from "./api/client";
import "@lyco-team/lilyco-ui/openui.css";
import {
  BarChartCondensed,
  Callout,
  DotMatrixLoader,
  ThemeProvider,
} from "@lyco-team/lilyco-ui/openui";
import { mechVibesAudio } from "./audio/mechvibesAudio";
import { BrainStudioPanel } from "./components/BrainStudioPanel";
import { PetEventSignal, SpinePetCanvas } from "./components/SpinePetCanvas";

type TabId = "pet" | "brain" | "clipboard" | "screenshot" | "tools";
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
  const [locale, setLocale] = useState<LocaleKey>("zh-CN");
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
        const opName = operators.find((o) => o.id === activeOperator)?.name_zh ?? "阿米娅";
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

  // Clipboard
  const [clips, setClips] = useState<ClipEntry[]>([]);
  const [clipInput, setClipInput] = useState("");
  const [clipSearch, setClipSearch] = useState("");
  const [clipToast, setClipToast] = useState<string | null>(null);

  // Screenshot
  const [monitors, setMonitors] = useState<MonitorSummary[]>([]);
  const [pinnedShots, setPinnedShots] = useState<ScreenshotResult[]>([]);
  const [shotBusy, setShotBusy] = useState(false);
  const [shotError, setShotError] = useState<string | null>(null);

  // Geek Tools
  const [accelReport, setAccelReport] = useState<AccelReport | null>(null);
  const [probing, setProbing] = useState(false);
  const [chsrcAction, setChsrcAction] = useState("ls");
  const [chsrcTarget, setChsrcTarget] = useState("cargo");
  const [chsrcLog, setChsrcLog] = useState("");

  const isEn = locale === "en-US";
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
    fetchClipboard().then(setClips).catch(() => {});
    fetchMonitors().then(setMonitors).catch(() => {});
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
      setOverlayNotice(
        isEn
          ? `Switched to ${res.name_zh} (${res.resolved_id})`
          : `已下载并切换至：${res.name_zh} (${res.resolved_id})`
      );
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
          ? "Native always-on-top desktop pet launched!"
          : "已弹出独立置顶透明桌宠！现在最小化浏览器，干员也会常驻在桌面最顶层。"
      );
    } catch (err) {
      setOverlayNotice(String(err));
    }
  };

  const reloadClips = async (q = clipSearch) => setClips(await fetchClipboard(q));

  const handleCapture = async (monitorIdx: number) => {
    setShotBusy(true);
    setShotError(null);
    try {
      const res = await captureScreenshot(monitorIdx);
      setPinnedShots((prev) => [res, ...prev].slice(0, 6));
    } catch (err) {
      setShotError(String(err));
    } finally {
      setShotBusy(false);
    }
  };

  const handleChsrc = async () => {
    setChsrcLog(`Running chsrc ${chsrcAction} ${chsrcTarget}...`);
    try {
      const res = await runChsrcMirror(chsrcAction, chsrcTarget);
      setChsrcLog(`[exit=${res.exit_code}]\n${res.stdout || "OK"}`);
    } catch (err) {
      setChsrcLog(String(err));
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
                  { id: "char_002_amiya", name_zh: "阿米娅" },
                  { id: "char_350_surtr", name_zh: "史尔特尔" },
                ]
            )
              .slice(0, 3)
              .map((op) => (
                <button
                  key={op.id}
                  type="button"
                  onClick={() => setActiveOperator(op.id)}
                  className={`rounded-full px-2 py-0.5 font-medium ${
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
              title="和阿米娅聊天 (MiniCPM)"
              onClick={() => setOverlayChatOpen((o) => !o)}
              className={`rounded-full px-1.5 py-0.5 ${
                overlayChatOpen ? "bg-[#ececec] text-[#171717]" : "bg-[#2a2a2a] hover:bg-[#3a3a3a]"
              }`}
            >
              💬
            </button>
            <button
              type="button"
              title="切换语音播报"
              onClick={() => setOverlayVoiceEnabled((v) => !v)}
              className="rounded-full bg-[#2a2a2a] px-1.5 py-0.5 hover:bg-[#3a3a3a]"
            >
              {overlayVoiceEnabled ? "🔊" : "🔇"}
            </button>
            <button
              type="button"
              title="置顶切换"
              onClick={() => ipc?.postMessage("toggle-top")}
              className="rounded-full bg-[#2a2a2a] px-1.5 py-0.5 hover:bg-[#3a3a3a]"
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
              className="rounded-full bg-[#3a3a3a] px-1.5 py-0.5 text-white hover:bg-rose-500"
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
              showBubble("思考中...", false);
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
              placeholder="对阿米娅说点什么..."
              className="min-w-0 flex-1 bg-transparent text-xs text-white outline-none placeholder:text-[#9a9a9a]"
            />
            <button
              type="submit"
              className="rounded-full bg-[#ececec] px-2.5 py-1 text-[11px] font-semibold text-[#171717]"
            >
              发
            </button>
          </form>
        )}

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

  const navItems: Array<{ id: TabId; label: string; icon: React.ReactNode }> = [
    { id: "pet", label: isEn ? "Companion & Audio" : "桌宠与键音", icon: <Sparkles className="h-4 w-4" /> },
    { id: "brain", label: isEn ? "MiniCPM Brain" : "大脑与生态", icon: <Brain className="h-4 w-4" /> },
    { id: "clipboard", label: isEn ? "Clipboard" : "系统剪贴板", icon: <ClipboardList className="h-4 w-4" /> },
    { id: "screenshot", label: isEn ? "Screen Pin" : "截图与贴图", icon: <Camera className="h-4 w-4" /> },
    { id: "tools", label: isEn ? "Mirror & Direct-IP" : "换源与直连", icon: <Zap className="h-4 w-4" /> },
  ];

  const keycapClass: Record<KeyvizStyle, string> = {
    mechanical: "border-b-2 border-[var(--moji-text)] bg-[var(--moji-control)] text-[var(--moji-text)] shadow-sm",
    elevated: "bg-[var(--moji-text)] text-[var(--moji-rail)] shadow-md",
    flat: "border border-[var(--moji-line)] bg-[var(--moji-inset)] text-[var(--moji-text)]",
    neon: "border border-emerald-400/70 bg-emerald-500/10 text-emerald-300",
  };

  return (
    <ThemeProvider mode={mojiMode}>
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
                {isEn ? "Moji Editorial Companion" : "墨页风格 · 跨平台效率桌宠"}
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
                <span>{isEn ? "Pop Out Topmost Pet" : "弹出置顶透明桌宠"}</span>
              </button>
              <div className="mt-3 flex items-center gap-2 px-2 text-[11px] text-[var(--moji-muted)]">
                <span
                  className={`h-2 w-2 rounded-full ${
                    globalHookConnected ? "bg-emerald-500" : "bg-[var(--moji-line)]"
                  }`}
                />
                <span>
                  {globalHookConnected
                    ? isEn
                      ? "Global OS Hook Active"
                      : "全局键鼠 Hook 已连接"
                    : isEn
                      ? "Connecting Hook..."
                      : "等待全局 Hook"}
                </span>
              </div>
            </div>
          </div>

          <div className="space-y-2 border-t border-[var(--moji-line)] pt-3">
            <div className="flex items-center gap-1.5">
              <button
                type="button"
                onClick={() => setMojiMode((m) => (m === "dark" ? "light" : "dark"))}
                className="moji-pill-btn flex min-h-9 flex-1 items-center justify-center gap-1.5 px-3 text-xs font-medium"
              >
                {mojiMode === "dark" ? <Sun className="h-3.5 w-3.5" /> : <Moon className="h-3.5 w-3.5" />}
                <span>{mojiMode === "dark" ? "宣纸浅色" : "深墨暗色"}</span>
              </button>
              <button
                type="button"
                onClick={() => setLocale(isEn ? "zh-CN" : "en-US")}
                className="moji-pill-btn min-h-9 px-3 text-xs font-medium"
              >
                {isEn ? "中文" : "EN"}
              </button>
            </div>
            <a
              href="/openapi.json"
              target="_blank"
              rel="noreferrer"
              className="flex min-h-9 items-center justify-between rounded-xl px-2.5 text-xs text-[var(--moji-muted)] hover:bg-[var(--moji-hover)] hover:text-[var(--moji-text)]"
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
                className="rounded-full bg-[var(--moji-text)] px-3 py-1.5 text-xs font-semibold text-[var(--moji-rail)]"
              >
                置顶桌宠
              </button>
              <button
                type="button"
                onClick={() => setMojiMode((m) => (m === "dark" ? "light" : "dark"))}
                className="moji-pill-btn px-2.5 py-1.5 text-xs"
              >
                {mojiMode === "dark" ? "浅色" : "暗色"}
              </button>
            </div>
          </div>

          {tab === "pet" && (
            <div className="animate-panel space-y-8">
              {/* Editorial Header */}
              <header className="flex flex-wrap items-end justify-between gap-4">
                <div>
                  <p className="text-xs font-medium tracking-wider text-[var(--moji-muted)] uppercase">
                    ARKNIGHTS SPINE 3.8 · MECHVIBES V3.5 · LIVE2DVIEWEREX HOOKS
                  </p>
                  <h1 className="mt-1 text-[28px] font-semibold tracking-[-0.03em]">
                    {activeOpInfo ? `${activeOpInfo.name_zh} · ${activeOpInfo.name_en}` : activeOperator}
                  </h1>
                </div>
                <div className="flex items-center gap-2">
                  <label className="moji-pill-btn inline-flex min-h-10 cursor-pointer items-center gap-1.5 px-4 text-xs font-medium">
                    <Upload className="h-3.5 w-3.5" />
                    <span>{isEn ? "Load Local Spine" : "导入本地 Spine"}</span>
                    <input
                      type="file"
                      multiple
                      accept=".skel,.json,.atlas,.png"
                      onChange={(e) => setCustomSpineFiles(e.target.files)}
                      className="hidden"
                    />
                  </label>
                </div>
              </header>

              {overlayNotice && (
                <Callout
                  variant="info"
                  title={isEn ? "Status" : "干员与悬浮窗状态"}
                  description={overlayNotice}
                />
              )}

              {/* Hero Two-Column Stage: Left Pet & Keyviz, Right Chinese Fuzzy Search */}
              <section className="grid gap-6 lg:grid-cols-[380px_minmax(0,1fr)]">
                <div className="moji-card flex flex-col justify-between p-5">
                  <SpinePetCanvas
                    arknightsId={activeOperator}
                    behavior={behavior}
                    eventSignal={eventSignal}
                    customFiles={customSpineFiles}
                    onAnimationsDiscovered={setDiscoveredAnims}
                  />

                  {/* Tactile Keyviz Bar */}
                  <div className="mt-4 flex min-h-12 flex-wrap items-center justify-center gap-1.5 rounded-xl border border-[var(--moji-line)] bg-[var(--moji-canvas)] px-3 py-2">
                    {keycaps.length === 0 ? (
                      <span className="text-xs text-[var(--moji-muted)]">
                        {isEn ? "Press any key for Keyviz & EG Oreo sound" : "敲击任意按键，体验 EG Oreo 麻将音与 Keyviz"}
                      </span>
                    ) : (
                      keycaps.map((k) => (
                        <span
                          key={k.id}
                          className={`inline-flex items-center gap-1 rounded-lg px-2.5 py-1 font-mono text-xs font-semibold ${keycapClass[keyvizStyle]}`}
                        >
                          <span>{k.label}</span>
                          {k.count > 1 && (
                            <span className="text-[10px] opacity-75">×{k.count}</span>
                          )}
                        </span>
                      ))
                    )}
                  </div>

                  {/* Clean Monochrome Metrics + Pomodoro */}
                  <div className="mt-4 grid grid-cols-3 gap-2 border-t border-[var(--moji-line)] pt-4 text-center">
                    <div>
                      <div className="text-[11px] text-[var(--moji-muted)]">
                        {isEn ? "Coins" : "摸鱼金币"}
                      </div>
                      <div className="mt-0.5 font-mono text-base font-semibold">
                        {pet?.progress.coins ?? 0}
                      </div>
                    </div>
                    <div>
                      <div className="text-[11px] text-[var(--moji-muted)]">
                        {isEn ? "Keystrokes" : "今日敲键"}
                      </div>
                      <div className="mt-0.5 font-mono text-base font-semibold">
                        {pet?.keystrokes ?? 0}
                      </div>
                    </div>
                    <button
                      type="button"
                      onClick={() => setPomoRunning((r) => !r)}
                      className="rounded-xl py-0.5 transition hover:bg-[var(--moji-hover)]"
                    >
                      <div className="text-[11px] text-[var(--moji-muted)]">
                        {pomoRunning ? (isEn ? "Focus ●" : "专注中 ●") : isEn ? "Pomodoro" : "番茄钟"}
                      </div>
                      <div className="mt-0.5 font-mono text-base font-semibold">
                        {pomoMin}:{pomoSec}
                      </div>
                    </button>
                  </div>
                  <div className="mt-3 h-1 overflow-hidden rounded-full bg-[var(--moji-control)]">
                    <div
                      className="h-full bg-[var(--moji-text)] transition-all duration-300"
                      style={{ width: `${xpPct}%` }}
                    />
                  </div>
                </div>

                {/* Right: Moji Pill Chinese Fuzzy Search + 350+ Operators */}
                <div className="moji-card flex flex-col justify-between p-5">
                  <div className="space-y-4">
                    <div className="flex items-center justify-between">
                      <div>
                        <h2 className="text-base font-semibold">
                          {isEn ? "Arknights Operator Search" : "明日方舟全图鉴中文搜索"}
                        </h2>
                        <p className="mt-0.5 text-xs text-[var(--moji-muted)]">
                          {isEn
                            ? "Supports Chinese name, nicknames, fuzzy typos & char_xxx IDs (350+ Dorm chibis)"
                            : "支持中文名、外号、容错模糊搜索（如 维仕戴尔 → 维什戴尔、42姐、银老板、令、逻各斯）"}
                        </p>
                      </div>
                      {opBusy && <DotMatrixLoader variant="compact" size={20} />}
                    </div>

                    {/* Authentic Moji Pill Search Bar */}
                    <form
                      onSubmit={(e) => {
                        e.preventDefault();
                        void handleSelectOperator(searchQuery);
                      }}
                      className="moji-search-pill flex items-center gap-2 py-1 pr-1.5 pl-4"
                    >
                      <Search className="h-4 w-4 shrink-0 text-[var(--moji-muted)]" />
                      <input
                        value={searchQuery}
                        onChange={(e) => setSearchQuery(e.target.value)}
                        placeholder={
                          isEn
                            ? "Search 维什戴尔 / 银灰 / Amiya / char_..."
                            : "输入中文名搜索，如：维什戴尔、银灰、令、逻各斯..."
                        }
                        className="min-h-10 min-w-0 flex-1 bg-transparent text-sm text-[var(--moji-text)] outline-none placeholder:text-[var(--moji-muted)]"
                      />
                      <button
                        type="submit"
                        disabled={opBusy !== null || !searchQuery.trim()}
                        className="min-h-9 rounded-full bg-[var(--moji-text)] px-4 text-xs font-semibold text-[var(--moji-rail)] transition hover:opacity-90 disabled:opacity-40"
                      >
                        {isEn ? "Fetch" : "直下切换"}
                      </button>
                    </form>

                    {/* Operator Pills */}
                    <div className="flex flex-wrap gap-1.5 pt-1">
                      {displayedOperators.map((op) => (
                        <button
                          key={op.id}
                          type="button"
                          disabled={opBusy !== null}
                          aria-pressed={activeOperator === op.id}
                          onClick={() => void handleSelectOperator(op.id)}
                          className="moji-pill-btn min-h-9 px-3.5 text-xs font-medium"
                        >
                          {op.name_zh}
                          <span className="ml-1 opacity-60">{op.downloaded ? "✓" : "↓"}</span>
                        </button>
                      ))}
                      {displayedOperators.length === 0 && (
                        <p className="py-4 text-xs text-[var(--moji-muted)]">
                          未找到匹配结果，按回车可直接尝试按原词解析下载。
                        </p>
                      )}
                    </div>
                  </div>

                  {/* Quick Audio Switch Row */}
                  <div className="mt-5 space-y-3 border-t border-[var(--moji-line)] pt-4">
                    <div className="flex items-center justify-between text-xs">
                      <span className="inline-flex items-center gap-1.5 font-medium">
                        <Volume2 className="h-3.5 w-3.5 text-[var(--moji-muted)]" />
                        {isEn ? "MechVibes v3.5 Audio" : "MechVibes v3.5 真实轴体音效"}
                      </span>
                      <span className="font-mono text-[var(--moji-muted)]">{volume}%</span>
                    </div>
                    <div className="flex flex-wrap gap-1.5">
                      {keyboardSwitches.map((sw) => (
                        <button
                          key={sw.id}
                          type="button"
                          aria-pressed={switchId === sw.id}
                          onClick={() => {
                            setSwitchId(sw.id);
                            void mechVibesAudio.preloadPack(sw);
                            mechVibesAudio.volume = volume / 100;
                            mechVibesAudio.play(sw, "down", "KeyA");
                          }}
                          className="moji-pill-btn min-h-8 px-3 text-xs font-medium"
                        >
                          {sw.name.split(" (")[0]}
                        </button>
                      ))}
                    </div>
                    <div className="flex items-center gap-3">
                      <input
                        type="range"
                        min={0}
                        max={100}
                        value={volume}
                        onChange={(e) => setVolume(Number(e.target.value))}
                        className="flex-1 accent-[var(--moji-text)]"
                      />
                      <label className="flex items-center gap-1.5 text-xs text-[var(--moji-muted)]">
                        <input
                          type="checkbox"
                          checked={mouseSfxEnabled}
                          onChange={(e) => setMouseSfxEnabled(e.target.checked)}
                        />
                        {isEn ? "Mouse G502" : "G502 鼠标音"}
                      </label>
                    </div>
                  </div>
                </div>
              </section>

              {/* Section 2: Live2DViewerEX Behavior & Animation Hooks */}
              <section className="space-y-4 border-t border-[var(--moji-line)] pt-7">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <div>
                    <h2 className="text-base font-semibold">
                      {isEn
                        ? "Live2DViewerEX Behavior & Animation Hooks"
                        : "Live2DViewerEX 自主行为与骨骼动作 Hook"}
                    </h2>
                    <p className="mt-0.5 text-xs text-[var(--moji-muted)]">
                      {isEn
                        ? "Preview any Spine 3.8 animation and bind custom hooks synced live to the floating pet."
                        : "自动读取当前干员 .skel 全部动作；点击试播或绑定事件 Hook，实时同步到桌面悬浮窗。"}
                    </p>
                  </div>
                  <div className="flex items-center gap-3 text-xs">
                    <label className="flex items-center gap-1.5">
                      <input
                        type="checkbox"
                        checked={behavior.auto_walk}
                        onChange={(e) =>
                          void updateBehavior({ ...behavior, auto_walk: e.target.checked })
                        }
                      />
                      <span>{isEn ? "Auto Patrol Walk" : "自主巡逻行走"}</span>
                    </label>
                    <label className="flex items-center gap-1.5">
                      <input
                        type="checkbox"
                        checked={behavior.global_sound}
                        onChange={(e) =>
                          void updateBehavior({ ...behavior, global_sound: e.target.checked })
                        }
                      />
                      <span>{isEn ? "Global Key Sound" : "后台全局键音"}</span>
                    </label>
                  </div>
                </div>

                {discoveredAnims.length > 0 && (
                  <div className="flex flex-wrap gap-1.5">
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
                        className="moji-pill-btn min-h-8 px-3 font-mono text-xs"
                      >
                        ▶ {anim}
                      </button>
                    ))}
                  </div>
                )}

                <div className="grid grid-cols-2 gap-3 sm:grid-cols-5">
                  {(
                    [
                      ["idle", isEn ? "Idle" : "待机"],
                      ["walk", isEn ? "Walk" : "行走"],
                      ["keystroke", isEn ? "Keystroke" : "全局敲键"],
                      ["click", isEn ? "Click" : "摸头互动"],
                      ["sleep", isEn ? "Sleep" : "久置睡眠"],
                    ] as Array<[keyof PetBehaviorHooks, string]>
                  ).map(([hookKey, label]) => (
                    <label key={hookKey} className="space-y-1 text-xs">
                      <span className="block text-[var(--moji-muted)]">{label}</span>
                      <select
                        value={behavior.hooks[hookKey]}
                        onChange={(e) => updateHook(hookKey, e.target.value)}
                        className="moji-control min-h-10 w-full rounded-xl px-2.5 font-mono text-xs"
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

                <div className="flex flex-wrap items-center gap-6 pt-1 text-xs text-[var(--moji-muted)]">
                  <label className="flex items-center gap-2">
                    <span>{isEn ? "Walk Speed" : "巡逻速度"}</span>
                    <input
                      type="range"
                      min={0.5}
                      max={3.0}
                      step={0.1}
                      value={behavior.walk_speed}
                      onChange={(e) =>
                        void updateBehavior({ ...behavior, walk_speed: Number(e.target.value) })
                      }
                      className="w-28 accent-[var(--moji-text)]"
                    />
                    <span className="font-mono text-[var(--moji-text)]">
                      {behavior.walk_speed.toFixed(1)}×
                    </span>
                  </label>
                  <label className="flex items-center gap-2">
                    <span>{isEn ? "Sleep After" : "久置打瞌睡"}</span>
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
                      className="moji-control w-16 rounded-lg px-2 py-1 text-right font-mono text-xs"
                    />
                    <span>s</span>
                  </label>
                  <div className="flex items-center gap-1.5">
                    <Keyboard className="h-3.5 w-3.5" />
                    {(["mechanical", "elevated", "flat", "neon"] as KeyvizStyle[]).map((st) => (
                      <button
                        key={st}
                        type="button"
                        aria-pressed={keyvizStyle === st}
                        onClick={() => setKeyvizStyle(st)}
                        className="moji-pill-btn px-2.5 py-1 text-[11px] capitalize"
                      >
                        {st}
                      </button>
                    ))}
                    <label className="ml-2 flex items-center gap-1">
                      <input
                        type="checkbox"
                        checked={shortcutsOnly}
                        onChange={(e) => setShortcutsOnly(e.target.checked)}
                      />
                      <span>{isEn ? "Shortcuts Only" : "仅快捷键"}</span>
                    </label>
                  </div>
                </div>
              </section>
            </div>
          )}

          {tab === "brain" && <BrainStudioPanel isEn={isEn} />}

          {tab === "clipboard" && (
            <section className="animate-panel space-y-6">
              <header>
                <p className="text-xs text-[var(--moji-muted)] uppercase">ARBOARD · SQLITE WAL</p>
                <h1 className="mt-1 text-[28px] font-semibold tracking-[-0.03em]">
                  {isEn ? "Cross-Platform Clipboard" : "系统剪贴板与灵感片段"}
                </h1>
              </header>

              <div className="flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onClick={async () => {
                    try {
                      await syncOsClipboard();
                      await reloadClips();
                      setClipToast(isEn ? "Synced from OS clipboard!" : "已从系统剪贴板读取最新内容");
                    } catch (e) {
                      setClipToast(String(e));
                    }
                  }}
                  className="min-h-11 rounded-full bg-[var(--moji-text)] px-5 text-xs font-semibold text-[var(--moji-rail)]"
                >
                  {isEn ? "Pull OS Clipboard" : "读取系统剪贴板"}
                </button>
                <div className="moji-search-pill flex flex-1 items-center gap-2 px-4">
                  <Search className="h-4 w-4 text-[var(--moji-muted)]" />
                  <input
                    value={clipSearch}
                    onChange={(e) => {
                      setClipSearch(e.target.value);
                      void reloadClips(e.target.value);
                    }}
                    placeholder={isEn ? "Filter clipboard history..." : "检索剪贴板历史..."}
                    className="min-h-10 flex-1 bg-transparent text-sm outline-none"
                  />
                </div>
              </div>

              {clipToast && (
                <Callout
                  variant="info"
                  title={isEn ? "Clipboard" : "剪贴板同步"}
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
                className="moji-search-pill flex items-center gap-2 py-1 pr-1.5 pl-4"
              >
                <input
                  value={clipInput}
                  onChange={(e) => setClipInput(e.target.value)}
                  placeholder={isEn ? "Save a new snippet..." : "写入常用代码或文本片段..."}
                  className="min-h-10 flex-1 bg-transparent text-sm outline-none"
                />
                <button
                  type="submit"
                  className="min-h-9 rounded-full bg-[var(--moji-text)] px-4 text-xs font-semibold text-[var(--moji-rail)]"
                >
                  {isEn ? "Save" : "保存"}
                </button>
              </form>

              <div className="divide-y divide-[var(--moji-line)] border-t border-b border-[var(--moji-line)]">
                {clips.map((c) => (
                  <div
                    key={c.id}
                    className="flex flex-wrap items-center justify-between gap-3 py-3 text-sm"
                  >
                    <span className="min-w-0 flex-1 break-all font-mono text-xs">
                      {c.pinned ? "📌 " : ""}
                      {c.content}
                    </span>
                    <div className="flex items-center gap-1.5">
                      <button
                        type="button"
                        onClick={async () => {
                          await copyClipboardToOs(c.id).catch(() => {});
                          setClipToast(isEn ? "Copied to OS!" : "已写回系统剪贴板");
                        }}
                        className="moji-pill-btn px-3 py-1 text-xs"
                      >
                        {isEn ? "Copy" : "复制"}
                      </button>
                      <button
                        type="button"
                        onClick={async () => {
                          await toggleClipboardPin(c.id);
                          await reloadClips();
                        }}
                        className="moji-pill-btn px-3 py-1 text-xs"
                      >
                        {c.pinned ? "取消置顶" : "置顶"}
                      </button>
                      <button
                        type="button"
                        onClick={async () => {
                          await deleteClipboardItem(c.id);
                          await reloadClips();
                        }}
                        className="moji-pill-btn px-2.5 py-1 text-xs"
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
            <section className="animate-panel space-y-6">
              <header className="flex flex-wrap items-end justify-between gap-4">
                <div>
                  <p className="text-xs text-[var(--moji-muted)] uppercase">XCAP · SNOWSHOT PIN</p>
                  <h1 className="mt-1 text-[28px] font-semibold tracking-[-0.03em]">
                    {isEn ? "Screen Capture & Pin" : "跨平台真实截屏与贴图"}
                  </h1>
                </div>
                <div className="flex flex-wrap gap-2">
                  {(monitors.length > 0
                    ? monitors
                    : [{ id: 0, name: "Primary", width: 0, height: 0 }]
                  ).map((m) => (
                    <button
                      key={m.id}
                      type="button"
                      disabled={shotBusy}
                      onClick={() => handleCapture(m.id)}
                      className="min-h-10 rounded-full bg-[var(--moji-text)] px-4 text-xs font-semibold text-[var(--moji-rail)] disabled:opacity-40"
                    >
                      {shotBusy
                        ? "抓取中..."
                        : `截取 ${m.name} ${m.width ? `(${m.width}×${m.height})` : ""}`}
                    </button>
                  ))}
                </div>
              </header>

              {shotBusy && (
                <div className="moji-card flex items-center gap-3 px-4 py-3 text-xs text-[var(--moji-muted)]">
                  <DotMatrixLoader variant="compact" />
                  <span>正在通过 xcap 捕获屏幕帧...</span>
                </div>
              )}

              {shotError && (
                <Callout variant="danger" title="截屏失败" description={shotError} />
              )}

              <div className="grid gap-4 md:grid-cols-2">
                {pinnedShots.map((s, idx) => (
                  <div key={idx} className="moji-card overflow-hidden">
                    <div className="flex items-center justify-between border-b border-[var(--moji-line)] px-4 py-2 text-xs">
                      <span className="font-medium">
                        {s.monitor_name} ({s.width}×{s.height})
                      </span>
                      <a
                        href={s.data_url}
                        download={`lilyco-shot-${idx + 1}.png`}
                        className="text-[var(--moji-muted)] hover:text-[var(--moji-text)]"
                      >
                        下载 PNG ↓
                      </a>
                    </div>
                    <img src={s.data_url} alt={s.monitor_name} className="w-full object-contain" />
                  </div>
                ))}
              </div>
            </section>
          )}

          {tab === "tools" && (
            <section className="animate-panel space-y-8">
              <header>
                <p className="text-xs text-[var(--moji-muted)] uppercase">
                  DIRECT-IP RACE · CHSRC SIDECAR
                </p>
                <h1 className="mt-1 text-[28px] font-semibold tracking-[-0.03em]">
                  {isEn ? "Network Accelerator & Mirrors" : "直连测速与全平台换源"}
                </h1>
              </header>

              <div className="grid gap-6 md:grid-cols-2">
                <div className="moji-card space-y-4 p-5">
                  <div className="flex items-center justify-between">
                    <h2 className="text-sm font-semibold">GitHub / Steam 优选直连 IP 竞速</h2>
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
                      className="min-h-9 rounded-full bg-[var(--moji-text)] px-4 text-xs font-semibold text-[var(--moji-rail)] disabled:opacity-40"
                    >
                      {probing ? "测速中..." : "一键竞速"}
                    </button>
                  </div>

                  {probing && (
                    <div className="flex items-center gap-3 py-2 text-xs text-[var(--moji-muted)]">
                      <DotMatrixLoader variant="compact" />
                      <span>正在并行探测 DNS + TCP 延迟...</span>
                    </div>
                  )}

                  {accelReport && (
                    <div className="space-y-3">
                      <div className="rounded-xl border border-[var(--moji-line)] bg-[var(--moji-canvas)] p-3">
                        <BarChartCondensed
                          data={accelReport.results.map((r) => ({
                            node: r.label.split(" ")[0] ?? r.id,
                            latencyMs: r.latency_ms ?? 0,
                          }))}
                          categoryKey="node"
                          height={170}
                        />
                      </div>
                      <pre className="overflow-x-auto rounded-xl border border-[var(--moji-line)] bg-[var(--moji-canvas)] p-3 font-mono text-[11px] text-[var(--moji-muted)]">
                        {accelReport.hosts_block}
                      </pre>
                    </div>
                  )}
                </div>

                <div className="moji-card space-y-4 p-5">
                  <div className="flex items-center gap-2">
                    <Terminal className="h-4 w-4 text-[var(--moji-muted)]" />
                    <h2 className="text-sm font-semibold">chsrc 全平台换源 (CLI Sidecar)</h2>
                  </div>
                  <div className="grid grid-cols-2 gap-2">
                    <select
                      value={chsrcAction}
                      onChange={(e) => setChsrcAction(e.target.value)}
                      className="moji-control min-h-10 rounded-xl px-3 text-xs"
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
                      className="moji-control min-h-10 rounded-xl px-3 text-xs"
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
                    className="min-h-10 w-full rounded-full bg-[var(--moji-text)] px-4 text-xs font-semibold text-[var(--moji-rail)]"
                  >
                    执行 chsrc {chsrcAction} {chsrcAction === "ls" ? "" : chsrcTarget}
                  </button>
                  {chsrcLog && (
                    <pre className="max-h-64 overflow-auto rounded-xl border border-[var(--moji-line)] bg-[var(--moji-canvas)] p-3 font-mono text-[11px] whitespace-pre-wrap text-[var(--moji-muted)]">
                      {chsrcLog}
                    </pre>
                  )}
                </div>
              </div>
            </section>
          )}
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
    </ThemeProvider>
  );
}

export default App;
