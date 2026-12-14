import { KeyPhase, SwitchProfile } from "../api/client";

interface LoadedPack {
  keyDefineType: "single" | "multi";
  defines: Record<string, [number, number] | string | null>;
  singleBuffer?: AudioBuffer;
  multiBuffers: Map<string, AudioBuffer>;
}

/** Authentic MechVibes scan-code map for QWERTY + modifiers + Backspace/Space/Enter */
const LABEL_TO_SCANCODE: Record<string, string> = {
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

export function labelToMechVibesCode(label: string, isMouse = false): string {
  if (isMouse) return "1";
  const upper = label.trim().toUpperCase().replace(/^KEY/, "");
  if (LABEL_TO_SCANCODE[upper]) return LABEL_TO_SCANCODE[upper];
  return String((upper.charCodeAt(0) % 26) + 16);
}

/**
 * 1:1 MechVibes & MechVibes++ real audio soundpack player:
 * - Supports `single` sprite-sheet `[start_ms, duration_ms]` (e.g. cherrymx-blue-pbt/sound.ogg)
 * - Supports `multi` per-key/mouse audio files with `"0" + code` Key-Up sounds (e.g. logi-g502)
 * - Soft-limiting DynamicsCompressor + per-key cooldown to prevent repeat/clipping noise
 */
class MechVibesAudio {
  private ctx: AudioContext | null = null;
  private limiter: DynamicsCompressorNode | null = null;
  private packs = new Map<string, LoadedPack>();
  private loading = new Map<string, Promise<void>>();
  private lastPlayedAt = new Map<string, number>();
  volume = 0.75;

  private ensureCtx(): AudioContext | null {
    if (typeof window === "undefined") return null;
    if (!this.ctx) {
      const Ctor =
        window.AudioContext ||
        (window as unknown as { webkitAudioContext?: typeof AudioContext }).webkitAudioContext;
      if (!Ctor) return null;
      this.ctx = new Ctor();
      this.limiter = this.ctx.createDynamicsCompressor();
      this.limiter.threshold.value = -10;
      this.limiter.knee.value = 12;
      this.limiter.ratio.value = 8;
      this.limiter.attack.value = 0.002;
      this.limiter.release.value = 0.08;
      this.limiter.connect(this.ctx.destination);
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
      const cfg = (await cfgRes.json()) as {
        key_define_type: "single" | "multi";
        sound?: string;
        defines: Record<string, [number, number] | string | null>;
      };

      const loaded: LoadedPack = {
        keyDefineType: cfg.key_define_type,
        defines: cfg.defines,
        multiBuffers: new Map(),
      };

      if (cfg.key_define_type === "single" && cfg.sound) {
        const audioRes = await fetch(`${profile.pack_url}/${cfg.sound}`);
        if (audioRes.ok) {
          const arr = await audioRes.arrayBuffer();
          loaded.singleBuffer = await ctx.decodeAudioData(arr);
        }
      } else if (cfg.key_define_type === "multi") {
        const files = new Set<string>();
        for (const v of Object.values(cfg.defines)) {
          if (typeof v === "string") files.add(v);
        }
        await Promise.all(
          Array.from(files).map(async (fname) => {
            const res = await fetch(`${profile.pack_url}/${fname}`);
            if (!res.ok) return;
            const arr = await res.arrayBuffer();
            const buf = await ctx.decodeAudioData(arr);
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

  play(profile: SwitchProfile, phase: KeyPhase, keyCode = "30"): void {
    const ctx = this.ensureCtx();
    if (!ctx) return;

    // 32ms cooldown per key+phase prevents distorted buzzing on rapid repeats
    const throttleKey = `${profile.id}:${phase}:${keyCode}`;
    const nowMs = performance.now();
    const prev = this.lastPlayedAt.get(throttleKey) ?? 0;
    if (nowMs - prev < 32) return;
    this.lastPlayedAt.set(throttleKey, nowMs);

    const outNode = this.limiter ?? ctx.destination;
    const pack = this.packs.get(profile.id);
    if (pack) {
      const upKey = `0${keyCode}`;
      if (phase === "up") {
        // Only play Key-Up if the soundpack actually defines a Key-Up sample (`"0" + code`)
        const upDef = pack.defines[upKey];
        if (!upDef) return;
        const gain = ctx.createGain();
        gain.gain.value = this.volume * 0.65;
        gain.connect(outNode);
        if (typeof upDef === "string") {
          const buf = pack.multiBuffers.get(upDef);
          if (buf) {
            const src = ctx.createBufferSource();
            src.buffer = buf;
            src.connect(gain);
            src.start(0);
          }
        } else if (Array.isArray(upDef) && pack.singleBuffer) {
          const src = ctx.createBufferSource();
          src.buffer = pack.singleBuffer;
          src.connect(gain);
          src.start(0, upDef[0] / 1000, Math.max(0.03, upDef[1] / 1000));
        }
        return;
      }

      const def =
        pack.defines[keyCode] ?? Object.values(pack.defines).find((v) => v !== null);

      const gain = ctx.createGain();
      gain.gain.value = this.volume;
      gain.connect(outNode);

      if (Array.isArray(def) && pack.singleBuffer) {
        const src = ctx.createBufferSource();
        src.buffer = pack.singleBuffer;
        src.connect(gain);
        src.start(0, def[0] / 1000, Math.max(0.03, def[1] / 1000));
        return;
      }
      if (typeof def === "string") {
        const buf = pack.multiBuffers.get(def);
        if (buf) {
          const src = ctx.createBufferSource();
          src.buffer = buf;
          src.connect(gain);
          src.start(0);
          return;
        }
      }
    }

    // Crisp WebAudio synth fallback (only on key down or explicit up)
    if (phase === "up") return;
    const now = ctx.currentTime;
    const osc = ctx.createOscillator();
    const gain = ctx.createGain();
    osc.type = "triangle";
    osc.frequency.setValueAtTime(profile.down_freq_hz, now);
    osc.frequency.exponentialRampToValueAtTime(Math.max(120, profile.down_freq_hz * 0.35), now + 0.04);
    gain.gain.setValueAtTime(0.0001, now);
    gain.gain.linearRampToValueAtTime(0.24 * this.volume, now + 0.004);
    gain.gain.exponentialRampToValueAtTime(0.0001, now + 0.048);
    osc.connect(gain);
    gain.connect(outNode);
    osc.start(now);
    osc.stop(now + 0.055);
  }
}

export const mechVibesAudio = new MechVibesAudio();
