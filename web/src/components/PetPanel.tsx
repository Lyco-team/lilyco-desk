import React from "react";
import { Keyboard, Search, Upload, Volume2 } from "lucide-react";
import { Callout, DotMatrixLoader } from "@lyco-team/lilyco-ui/openui";
import { useI18n } from "../i18n";
import {
  ArknightsOperatorInfo,
  PetBehaviorConfig,
  PetBehaviorHooks,
  PetState,
  SwitchProfile,
} from "../api/client";
import { mechVibesAudio } from "../audio/mechvibesAudio";
import { PetEventSignal, SpinePetCanvas } from "./SpinePetCanvas";

export type KeyvizStyle = "mechanical" | "elevated" | "flat" | "neon";

export interface FloatingKeycap {
  id: number;
  label: string;
  count: number;
}

// rule-of-4 例外：前端视图模型聚合（组件入参上下文，非持久化 DTO / 非网络协议）
export interface PetPanelCtx {
  pet: PetState | null;
  xpPct: number;
  activeOperator: string;
  activeOpInfo: ArknightsOperatorInfo | undefined;
  searchQuery: string;
  setSearchQuery: (v: string) => void;
  handleSelectOperator: (queryOrId: string) => void;
  opBusy: string | null;
  displayedOperators: ArknightsOperatorInfo[];
  overlayNotice: string | null;
  customSpineFiles: FileList | null;
  setCustomSpineFiles: (files: FileList | null) => void;
  eventSignal: PetEventSignal;
  setEventSignal: (signal: PetEventSignal) => void;
  discoveredAnims: string[];
  setDiscoveredAnims: (anims: string[]) => void;
  behavior: PetBehaviorConfig;
  updateBehavior: (next: PetBehaviorConfig) => void;
  updateHook: (key: keyof PetBehaviorHooks, anim: string) => void;
  keyboardSwitches: SwitchProfile[];
  switchId: string;
  setSwitchId: (id: string) => void;
  volume: number;
  setVolume: (v: number) => void;
  mouseSfxEnabled: boolean;
  setMouseSfxEnabled: (v: boolean) => void;
  keycaps: FloatingKeycap[];
  keyvizStyle: KeyvizStyle;
  setKeyvizStyle: (style: KeyvizStyle) => void;
  shortcutsOnly: boolean;
  setShortcutsOnly: (v: boolean) => void;
  pomoRunning: boolean;
  setPomoRunning: (updater: (running: boolean) => boolean) => void;
  pomoMin: string;
  pomoSec: string;
}

export const PetPanel: React.FC<{ ctx: PetPanelCtx }> = ({ ctx }) => {
  const { t, tr, isEn } = useI18n();
  const {
    pet,
    activeOperator,
    activeOpInfo,
    searchQuery,
    setSearchQuery,
    handleSelectOperator,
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
    updateBehavior,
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
    xpPct,
  } = ctx;

  const keycapClass: Record<KeyvizStyle, string> = {
    mechanical: "border-b-2 border-[var(--moji-text)] bg-[var(--moji-control)] text-[var(--moji-text)] shadow-sm",
    elevated: "bg-[var(--moji-text)] text-[var(--moji-rail)] shadow-md",
    flat: "border border-[var(--moji-line)] bg-[var(--moji-inset)] text-[var(--moji-text)]",
    neon: "border border-emerald-400/70 bg-emerald-500/10 text-emerald-300",
  };

  return (
    <div className="animate-panel space-y-8">
          {/* Editorial Header */}
          <header className="flex flex-wrap items-end justify-between gap-4">
            <div>
              <p className="text-xs font-medium tracking-wider text-[var(--moji-muted)] uppercase">
                ARKNIGHTS SPINE 3.8 · MECHVIBES V3.5 · LIVE2DVIEWEREX HOOKS
              </p>
              <h1 className="mt-1 text-[28px] font-semibold tracking-[-0.03em]">
                {activeOpInfo ? (isEn ? activeOpInfo.name_en : `${activeOpInfo.name_zh} · ${activeOpInfo.name_en}`) : activeOperator}
              </h1>
            </div>
            <div className="flex items-center gap-2">
              <label className="moji-pill-btn inline-flex min-h-11 cursor-pointer items-center gap-1.5 px-4 text-xs font-medium">
                <Upload className="h-3.5 w-3.5" />
                <span>{t("btn_load_spine")}</span>
                <input
                  type="file"
                  multiple
                  accept=".skel,.json,.atlas,.png"
                  onChange={(e) => setCustomSpineFiles(e.target.files)}
                  className="hidden text-base sm:text-sm"
                />
              </label>
            </div>
          </header>

          {overlayNotice && (
            <Callout
              variant="info"
              title={t("notice_status_title")}
              description={overlayNotice}
            />
          )}

          {/* Hero Two-Column Stage: Left Pet & Keyviz, Right Chinese Fuzzy Search */}
          <section className="grid gap-6 lg:grid-cols-[380px_minmax(0,1fr)]">
            <div className="moji-card flex min-w-0 flex-col justify-between p-5">
              <SpinePetCanvas
                key={`${activeOperator}:${activeOpInfo?.downloaded ? "live" : "demo"}`}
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
                    {t("keyviz_hint")}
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
                    {t("stat_coins")}
                  </div>
                  <div className="mt-0.5 font-mono text-base font-semibold">
                    {pet?.progress.coins ?? 0}
                  </div>
                </div>
                <div>
                  <div className="text-[11px] text-[var(--moji-muted)]">
                    {t("stat_keystrokes")}
                  </div>
                  <div className="mt-0.5 font-mono text-base font-semibold">
                    {pet?.keystrokes ?? 0}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={() => setPomoRunning((r) => !r)}
                  className="min-h-11 rounded-xl py-0.5 transition hover:bg-[var(--moji-hover)]"
                >
                  <div className="text-[11px] text-[var(--moji-muted)]">
                    {pomoRunning ? t("stat_pomo_focus") : t("stat_pomo")}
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
            <div className="moji-card flex min-w-0 flex-col justify-between p-5">
              <div className="space-y-4">
                <div className="flex items-center justify-between">
                  <div>
                    <h2 className="text-base font-semibold">
                      {t("op_search_title")}
                    </h2>
                    <p className="mt-0.5 text-xs text-[var(--moji-muted)]">
                      {t("op_search_desc")}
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
                    placeholder={t("op_search_ph")}
                    className="min-h-11 min-w-0 flex-1 bg-transparent text-[var(--moji-text)] outline-none placeholder:text-[var(--moji-muted)] text-base sm:text-sm"
                  />
                  <button
                    type="submit"
                    disabled={opBusy !== null || !searchQuery.trim()}
                    className="min-h-11 rounded-full bg-[var(--moji-text)] px-4 text-xs font-semibold text-[var(--moji-rail)] transition hover:opacity-90 disabled:opacity-40"
                  >
                    {t("op_fetch")}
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
                      className="moji-pill-btn min-h-11 px-3.5 text-xs font-medium"
                    >
                      {isEn ? op.name_en : op.name_zh}
                      <span className="ml-1 opacity-60">{op.downloaded ? "✓" : "↓"}</span>
                    </button>
                  ))}
                  {displayedOperators.length === 0 && (
                    <p className="py-4 text-xs text-[var(--moji-muted)]">
                      {t("op_not_found")}
                    </p>
                  )}
                </div>
              </div>

              {/* Quick Audio Switch Row */}
              <div className="mt-5 space-y-3 border-t border-[var(--moji-line)] pt-4">
                <div className="flex items-center justify-between text-xs">
                  <span className="inline-flex items-center gap-1.5 font-medium">
                    <Volume2 className="h-3.5 w-3.5 text-[var(--moji-muted)]" />
                    {t("audio_title")}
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
                      className="moji-pill-btn min-h-11 px-3 text-xs font-medium"
                    >
                      {tr(`switch_${sw.id.replace(/-/g, "_")}`, sw.name.split(" (")[0])}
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
                    className="flex-1 accent-[var(--moji-text)] text-base sm:text-sm"
                  />
                  <label className="inline-flex min-h-11 cursor-pointer items-center gap-1.5 text-xs text-[var(--moji-muted)]">
                    <input className="text-base sm:text-sm"
                      type="checkbox"
                      checked={mouseSfxEnabled}
                      onChange={(e) => setMouseSfxEnabled(e.target.checked)}
                    />
                    {t("mouse_g502")}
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
                  {t("behavior_title")}
                </h2>
                <p className="mt-0.5 text-xs text-[var(--moji-muted)]">
                  {t("behavior_desc")}
                </p>
              </div>
              <div className="flex items-center gap-3 text-xs">
                <label className="inline-flex min-h-11 cursor-pointer items-center gap-1.5">
                  <input className="text-base sm:text-sm"
                    type="checkbox"
                    checked={behavior.auto_walk}
                    onChange={(e) =>
                      void updateBehavior({ ...behavior, auto_walk: e.target.checked })
                    }
                  />
                  <span>{t("behavior_auto_walk")}</span>
                </label>
                <label className="inline-flex min-h-11 cursor-pointer items-center gap-1.5">
                  <input className="text-base sm:text-sm"
                    type="checkbox"
                    checked={behavior.global_sound}
                    onChange={(e) =>
                      void updateBehavior({ ...behavior, global_sound: e.target.checked })
                    }
                  />
                  <span>{t("behavior_global_sound")}</span>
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
                    className="moji-pill-btn min-h-11 px-3 font-mono text-xs"
                  >
                    ▶ {anim}
                  </button>
                ))}
              </div>
            )}

            <div className="grid grid-cols-2 gap-3 sm:grid-cols-5">
              {(
                [
                  ["idle", t("hook_idle")],
                  ["walk", t("hook_walk")],
                  ["keystroke", t("hook_keystroke")],
                  ["click", t("hook_click")],
                  ["sleep", t("hook_sleep")],
                ] as Array<[keyof PetBehaviorHooks, string]>
              ).map(([hookKey, label]) => (
                <label key={hookKey} className="space-y-1 text-xs">
                  <span className="block text-[var(--moji-muted)]">{label}</span>
                  <select
                    value={behavior.hooks[hookKey]}
                    onChange={(e) => updateHook(hookKey, e.target.value)}
                    className="moji-control min-h-11 w-full rounded-xl px-2.5 font-mono text-base sm:text-sm"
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
              <label className="inline-flex min-h-11 cursor-pointer items-center gap-2">
                <span>{t("walk_speed")}</span>
                <input
                  type="range"
                  min={0.5}
                  max={3.0}
                  step={0.1}
                  value={behavior.walk_speed}
                  onChange={(e) =>
                    void updateBehavior({ ...behavior, walk_speed: Number(e.target.value) })
                  }
                  className="w-28 accent-[var(--moji-text)] text-base sm:text-sm"
                />
                <span className="font-mono text-[var(--moji-text)]">
                  {behavior.walk_speed.toFixed(1)}×
                </span>
              </label>
              <label className="inline-flex min-h-11 cursor-pointer items-center gap-2">
                <span>{t("sleep_after")}</span>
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
                  className="moji-control w-16 rounded-lg px-2 py-1 text-right font-mono text-base sm:text-sm"
                />
                <span>s</span>
              </label>
              <div className="flex flex-wrap items-center gap-1.5">
                <Keyboard className="h-3.5 w-3.5" />
                {(["mechanical", "elevated", "flat", "neon"] as KeyvizStyle[]).map((st) => (
                  <button
                    key={st}
                    type="button"
                    aria-pressed={keyvizStyle === st}
                    onClick={() => setKeyvizStyle(st)}
                    className="min-h-11 min-w-11 moji-pill-btn px-2.5 py-1 text-[11px] capitalize"
                  >
                    {st}
                  </button>
                ))}
                <label className="inline-flex min-h-11 cursor-pointer items-center gap-1 sm:ml-2">
                  <input className="text-base sm:text-sm"
                    type="checkbox"
                    checked={shortcutsOnly}
                    onChange={(e) => setShortcutsOnly(e.target.checked)}
                  />
                  <span>{t("shortcuts_only")}</span>
                </label>
              </div>
            </div>
          </section>
    </div>
  );
};
