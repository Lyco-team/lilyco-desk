import { KeyPhase, SwitchProfile } from "../api/client";

interface LoadedPack {
  keyDefineType: "single" | "multi";
  defines: Record<string, [number, number] | string | null>;
  singleBuffer?: AudioBuffer;
  multiBuffers: Map<string, AudioBuffer>;
}

/**
 * 1:1 MechVibes & MechVibes++ real audio soundpack player:
 * - Supports `single` sprite-sheet `[start_ms, duration_ms]` (e.g. cherrymx-blue-pbt/sound.ogg)
 * - Supports `multi` per-key/mouse audio files with `"0" + code` Key-Up sounds (e.g. logi-g502)
 * - Zero-latency Web Audio synth fallback for custom/offline switches
 */
class MechVibesAudio {
  private ctx: AudioContext | null = null;
  private packs = new Map<string, LoadedPack>();
  private loading = new Map<string, Promise<void>>();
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

    const pack = this.packs.get(profile.id);
    if (pack) {
      const upKey = `0${keyCode}`;
      const def =
        phase === "up" && pack.defines[upKey]
          ? pack.defines[upKey]
          : pack.defines[keyCode] ?? Object.values(pack.defines).find((v) => v !== null);

      const gain = ctx.createGain();
      gain.gain.value = phase === "up" ? this.volume * 0.65 : this.volume;
      gain.connect(ctx.destination);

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
    } else if (profile.pack_url) {
      void this.preloadPack(profile);
    }

    // Crisp fallback synth
    const now = ctx.currentTime;
    const freq = phase === "down" ? profile.down_freq_hz : profile.up_freq_hz;
    const dur = phase === "down" ? 0.045 : 0.028;
    const osc = ctx.createOscillator();
    osc.type = phase === "down" ? "triangle" : "sine";
    osc.frequency.setValueAtTime(freq, now);
    osc.frequency.exponentialRampToValueAtTime(Math.max(80, freq * 0.35), now + dur);

    const gain = ctx.createGain();
    gain.gain.setValueAtTime((phase === "down" ? 0.22 : 0.12) * this.volume, now);
    gain.gain.exponentialRampToValueAtTime(0.001, now + dur);

    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.start(now);
    osc.stop(now + dur);
  }
}

export const mechVibesAudio = new MechVibesAudio();
