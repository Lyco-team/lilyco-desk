import { KeyPhase, SwitchProfile } from "../api/client";

/**
 * 1:1 port of MechVibes v3.5.12 (`references/mechvibes/src/libs/audio/engine.rs`):
 * - FADE_IN_MS = 2.0, FADE_OUT_MS = 5.0 linear per-frame PCM fade-in/fade-out
 * - MAX_VOICES = 32 with EVICT_RAMP_MS = 10 smooth voice eviction
 * - Full MechVibes v2 (`config_version: "2"`, dual-stage `timing: [[downStart, downEnd], [upStart, upEnd]]`)
 * - Full MechVibes v1 (`single` `[start, dur]`) & MechVibes++ (`multi` `"0"+code`)
 */
const FADE_IN_MS = 2.0;
const FADE_OUT_MS = 5.0;
const EVICT_RAMP_MS = 10;
const MAX_VOICES = 32;

interface ActiveVoice {
  src: AudioBufferSourceNode;
  gain: GainNode;
  ended: boolean;
}

interface LoadedPack {
  version: "v1" | "v2";
  keyDefineType: "single" | "multi";
  /** Pre-sliced & PCM-faded buffers keyed by `"down:KeyW"` / `"up:KeyW"` or `"down:30"` */
  slicedCache: Map<string, AudioBuffer>;
  /** Raw v2 definitions: `KeyA -> [[downStart, downEnd], [upStart, upEnd]]` */
  v2Defs?: Record<string, { timing?: Array<[number, number]> }>;
  /** Raw v1 definitions */
  v1Defs?: Record<string, [number, number] | string | null>;
  singleBuffer?: AudioBuffer;
  multiBuffers: Map<string, AudioBuffer>;
}

const LABEL_TO_V1_SCANCODE: Record<string, string> = {
  ESC: "1",
  ESCAPE: "1",
  BACKSPACE: "14",
  TAB: "15",
  Q: "16",
  W: "17",
  E: "18",
  R: "19",
  T: "20",
  Y: "21",
  U: "22",
  I: "23",
  O: "24",
  P: "25",
  ENTER: "28",
  RETURN: "28",
  A: "30",
  S: "31",
  D: "32",
  F: "33",
  G: "34",
  H: "35",
  J: "36",
  K: "37",
  L: "38",
  Z: "44",
  X: "45",
  C: "46",
  V: "47",
  B: "48",
  N: "49",
  M: "50",
  SPACE: "57",
};

/** Normalize a key label (from browser KeyboardEvent or rdev) into MechVibes v2 key name (`KeyW`, `Space`, `Backspace`, `Enter`...). */
export function normalizeMechVibesKey(label: string, isMouse = false): string {
  if (isMouse) return "1";
  const raw = label.trim();
  const upper = raw.toUpperCase();
  if (/^KEY[A-Z]$/.test(upper)) return `Key${upper.slice(3)}`;
  if (/^[A-Z]$/.test(upper)) return `Key${upper}`;
  if (/^[0-9]$/.test(upper)) return `Digit${upper}`;
  if (upper === "SPACE" || raw === " ") return "Space";
  if (upper === "BACKSPACE") return "Backspace";
  if (upper === "ENTER" || upper === "RETURN") return "Enter";
  if (upper === "TAB") return "Tab";
  if (upper === "ESC" || upper === "ESCAPE") return "Escape";
  if (upper.startsWith("SHIFT")) return "ShiftLeft";
  if (upper.startsWith("CTRL") || upper.startsWith("CONTROL")) return "ControlLeft";
  if (upper.startsWith("ALT")) return "AltLeft";
  return raw;
}

export function labelToMechVibesCode(label: string, isMouse = false): string {
  if (isMouse) return "1";
  const upper = label.trim().toUpperCase().replace(/^KEY/, "");
  if (LABEL_TO_V1_SCANCODE[upper]) return LABEL_TO_V1_SCANCODE[upper];
  return String((upper.charCodeAt(0) % 26) + 16);
}

/**
 * Exact MechVibes `play_segment` + `apply_fade` (`engine.rs:513-598`):
 * Slices whole frames `[startMs, endMs]` into a clean AudioBuffer and applies
 * 2ms linear fade-in + 5ms linear fade-out in-place per frame so all channels stay in phase.
 */
function sliceAndFade(
  ctx: AudioContext,
  source: AudioBuffer,
  startMs: number,
  endMs: number
): AudioBuffer | null {
  if (startMs < 0 || endMs <= startMs) return null;
  const sr = source.sampleRate;
  const startFrame = Math.floor((startMs / 1000) * sr);
  const endFrame = Math.min(source.length, Math.floor((endMs / 1000) * sr));
  const frameCount = endFrame - startFrame;
  if (frameCount <= 0) return null;

  const channels = source.numberOfChannels;
  const out = ctx.createBuffer(channels, frameCount, sr);

  const half = Math.floor(frameCount / 2);
  const fadeInFrames = Math.min(half, Math.floor((FADE_IN_MS / 1000) * sr));
  const fadeOutFrames = Math.min(half, Math.floor((FADE_OUT_MS / 1000) * sr));

  for (let c = 0; c < channels; c++) {
    const srcData = source.getChannelData(c);
    const dstData = out.getChannelData(c);
    dstData.set(srcData.subarray(startFrame, endFrame));

    for (let i = 0; i < fadeInFrames; i++) {
      dstData[i] *= i / fadeInFrames;
    }
    for (let i = 0; i < fadeOutFrames; i++) {
      dstData[frameCount - 1 - i] *= i / fadeOutFrames;
    }
  }
  return out;
}

class MechVibesAudio {
  private ctx: AudioContext | null = null;
  private packs = new Map<string, LoadedPack>();
  private loading = new Map<string, Promise<void>>();
  private activeVoices: ActiveVoice[] = [];
  volume = 0.75;

  private ensureCtx(): AudioContext | null {
    if (typeof window === "undefined") return null;
    if (!this.ctx) {
      const Ctor =
        window.AudioContext ||
        (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
      if (!Ctor) return null;
      this.ctx = new Ctor();
    }
    if (this.ctx.state === "suspended") {
      this.ctx.resume().catch(() => {});
    }
    return this.ctx;
  }

  async preloadPack(profile: SwitchProfile): Promise<void> {
    if (!profile.pack_url || this.packs.has(profile.id)) return;
    const existing = this.loading.get(profile.id);
    if (existing) return existing;

    const task = (async () => {
      const ctx = this.ensureCtx();
      if (!ctx) return;
      const cfgRes = await fetch(`${profile.pack_url}/config.json`);
      if (!cfgRes.ok) return;
      // eslint-disable-next-line @typescript-eslint/no-explicit-any
      const cfg = (await cfgRes.json()) as any;

      if (cfg.config_version === "2" && cfg.definitions) {
        const loaded: LoadedPack = {
          version: "v2",
          keyDefineType: cfg.definition_method === "multi" ? "multi" : "single",
          slicedCache: new Map(),
          v2Defs: cfg.definitions,
          multiBuffers: new Map(),
        };
        if (cfg.audio_file) {
          const audioRes = await fetch(`${profile.pack_url}/${cfg.audio_file}`);
          if (audioRes.ok) {
            loaded.singleBuffer = await ctx.decodeAudioData(await audioRes.arrayBuffer());
          }
        }
        this.packs.set(profile.id, loaded);
        return;
      }

      const loaded: LoadedPack = {
        version: "v1",
        keyDefineType: cfg.key_define_type === "multi" ? "multi" : "single",
        slicedCache: new Map(),
        v1Defs: cfg.defines ?? {},
        multiBuffers: new Map(),
      };

      if (loaded.keyDefineType === "single" && cfg.sound) {
        const audioRes = await fetch(`${profile.pack_url}/${cfg.sound}`);
        if (audioRes.ok) {
          loaded.singleBuffer = await ctx.decodeAudioData(await audioRes.arrayBuffer());
        }
      } else if (loaded.keyDefineType === "multi" && loaded.v1Defs) {
        const files = new Set<string>();
        for (const v of Object.values(loaded.v1Defs)) {
          if (typeof v === "string") files.add(v);
        }
        await Promise.all(
          Array.from(files).map(async (fname) => {
            const res = await fetch(`${profile.pack_url}/${fname}`);
            if (!res.ok) return;
            const buf = await ctx.decodeAudioData(await res.arrayBuffer());
            loaded.multiBuffers.set(fname, buf);
          })
        );
      }

      this.packs.set(profile.id, loaded);
    })().finally(() => {
      this.loading.delete(profile.id);
    });

    this.loading.set(profile.id, task);
    return task;
  }

  private playBuffer(ctx: AudioContext, buf: AudioBuffer, vol: number): void {
    // Exact MechVibes `manage_active_sinks(sinks, MAX_VOICES)` with 10ms eviction ramp
    this.activeVoices = this.activeVoices.filter((v) => !v.ended);
    while (this.activeVoices.length >= MAX_VOICES) {
      const oldest = this.activeVoices.shift();
      if (oldest && !oldest.ended) {
        const now = ctx.currentTime;
        oldest.gain.gain.cancelScheduledValues(now);
        oldest.gain.gain.setValueAtTime(oldest.gain.gain.value, now);
        oldest.gain.gain.linearRampToValueAtTime(0.0001, now + EVICT_RAMP_MS / 1000);
        try {
          oldest.src.stop(now + EVICT_RAMP_MS / 1000 + 0.002);
        } catch {
          /* already stopped */
        }
      }
    }

    const src = ctx.createBufferSource();
    const gain = ctx.createGain();
    gain.gain.value = Math.max(0, Math.min(1, vol));
    src.buffer = buf;
    src.connect(gain);
    gain.connect(ctx.destination);

    const voice: ActiveVoice = { src, gain, ended: false };
    src.onended = () => {
      voice.ended = true;
    };
    this.activeVoices.push(voice);
    src.start(0);
  }

  play(profile: SwitchProfile, phase: KeyPhase, keyLabel = "KeyA"): void {
    const ctx = this.ensureCtx();
    if (!ctx) return;

    const pack = this.packs.get(profile.id);
    if (pack) {
      // 1. MechVibes v2 (`eg-oreo`): real dual-stage `[downStart, downEnd]` + `[upStart, upEnd]`
      if (pack.version === "v2" && pack.v2Defs && pack.singleBuffer) {
        const v2Key = normalizeMechVibesKey(keyLabel, profile.kind === "mouse");
        const cacheKey = `${phase}:${v2Key}`;
        let buf = pack.slicedCache.get(cacheKey);
        if (!buf) {
          const entry =
            pack.v2Defs[v2Key] ??
            pack.v2Defs["KeyA"] ??
            Object.values(pack.v2Defs)[0];
          const timing = entry?.timing;
          const idx = phase === "up" ? 1 : 0;
          const range = timing?.[idx];
          if (!range) return;
          const sliced = sliceAndFade(ctx, pack.singleBuffer, range[0], range[1]);
          if (!sliced) return;
          pack.slicedCache.set(cacheKey, sliced);
          buf = sliced;
        }
        this.playBuffer(ctx, buf, this.volume);
        return;
      }

      // 2. MechVibes v1 (`cherrymx-blue-pbt`) & MechVibes++ (`logi-g502`)
      if (pack.v1Defs) {
        const code = labelToMechVibesCode(keyLabel, profile.kind === "mouse");
        if (phase === "up") {
          const upDef = pack.v1Defs[`0${code}`];
          if (!upDef) return; // v1 single packs have no key-up sample
          if (typeof upDef === "string") {
            const buf = pack.multiBuffers.get(upDef);
            if (buf) this.playBuffer(ctx, buf, this.volume * 0.7);
          } else if (Array.isArray(upDef) && pack.singleBuffer) {
            const cacheKey = `up:${code}`;
            let buf = pack.slicedCache.get(cacheKey);
            if (!buf) {
              const sliced = sliceAndFade(ctx, pack.singleBuffer, upDef[0], upDef[0] + upDef[1]);
              if (!sliced) return;
              pack.slicedCache.set(cacheKey, sliced);
              buf = sliced;
            }
            this.playBuffer(ctx, buf, this.volume * 0.7);
          }
          return;
        }

        const def =
          pack.v1Defs[code] ?? Object.values(pack.v1Defs).find((v) => v !== null);
        if (Array.isArray(def) && pack.singleBuffer) {
          const cacheKey = `down:${code}`;
          let buf = pack.slicedCache.get(cacheKey);
          if (!buf) {
            const sliced = sliceAndFade(ctx, pack.singleBuffer, def[0], def[0] + def[1]);
            if (!sliced) return;
            pack.slicedCache.set(cacheKey, sliced);
            buf = sliced;
          }
          this.playBuffer(ctx, buf, this.volume);
          return;
        }
        if (typeof def === "string") {
          const buf = pack.multiBuffers.get(def);
          if (buf) {
            this.playBuffer(ctx, buf, this.volume);
            return;
          }
        }
      }
    }

    // Offline synth fallback (for synthetic profiles without pack_url)
    if (phase === "up") return;
    const now = ctx.currentTime;
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = "triangle";
    osc.frequency.setValueAtTime(profile.down_freq_hz, now);
    osc.frequency.exponentialRampToValueAtTime(Math.max(120, profile.down_freq_hz * 0.35), now + 0.04);
    gain.gain.setValueAtTime(0.0001, now);
    gain.gain.linearRampToValueAtTime(0.22 * this.volume, now + 0.002);
    gain.gain.exponentialRampToValueAtTime(0.0001, now + 0.045);
    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.start(now);
    osc.stop(now + 0.05);
  }
}

export const mechVibesAudio = new MechVibesAudio();
