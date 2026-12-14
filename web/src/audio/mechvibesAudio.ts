import { KeyPhase, SwitchProfile } from "../api/client";

/** MechVibes++ dual-phase (Key-Down + Key-Up) zero-latency Web Audio mechanical switch synth */
class MechVibesAudio {
  private ctx: AudioContext | null = null;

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

  play(profile: SwitchProfile, phase: KeyPhase): void {
    const ctx = this.ensureCtx();
    if (!ctx) return;
    const now = ctx.currentTime;
    const freq = phase === "down" ? profile.down_freq_hz : profile.up_freq_hz;
    const dur = phase === "down" ? 0.045 : 0.028;

    const osc = ctx.createOscillator();
    osc.type = phase === "down" ? "triangle" : "sine";
    osc.frequency.setValueAtTime(freq, now);
    osc.frequency.exponentialRampToValueAtTime(Math.max(80, freq * 0.35), now + dur);

    const gain = ctx.createGain();
    gain.gain.setValueAtTime(phase === "down" ? 0.22 : 0.12, now);
    gain.gain.exponentialRampToValueAtTime(0.001, now + dur);

    osc.connect(gain);
    gain.connect(ctx.destination);
    osc.start(now);
    osc.stop(now + dur);
  }
}

export const mechVibesAudio = new MechVibesAudio();
