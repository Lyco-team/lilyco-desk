export type LocaleKey = "zh-CN" | "en-US";
export type KeyPhase = "down" | "up";
export type PetMood = "chill" | "typing" | "excited";

export interface SwitchProfile {
  id: string;
  name: string;
  down_freq_hz: number;
  up_freq_hz: number;
}

export interface PetProgress {
  level: number;
  xp: number;
  xp_next: number;
  coins: number;
}

export interface PetState {
  name: string;
  mood: PetMood;
  keystrokes: number;
  progress: PetProgress;
}

export interface ConfigResponse {
  config: {
    app: { default_locale: string; server_port: number; max_clipboard_items: number };
    i18n: Record<string, Record<string, string>>;
  };
  switches: SwitchProfile[];
  platform_os: string;
}

export interface KeystrokeResponse {
  pet: PetState;
  leveled_up: boolean;
  key_label: string;
  phase: KeyPhase;
}

export interface ClipEntry {
  id: number;
  content: string;
  pinned: boolean;
  source_os: string;
}

export interface ProbeResult {
  id: string;
  label: string;
  resolved_ip: string | null;
  latency_ms: number | null;
}

export interface ChsrcOutput {
  target: string;
  dry_run: boolean;
  exit_code: number;
  stdout: string;
}

export async function fetchConfig(): Promise<ConfigResponse> {
  const res = await fetch("/api/config");
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return (await res.json()) as ConfigResponse;
}

export async function fetchPet(): Promise<PetState> {
  const res = await fetch("/api/pet");
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return (await res.json()) as PetState;
}

export async function sendKeystroke(
  keyLabel: string,
  phase: KeyPhase,
  switchId: string
): Promise<KeystrokeResponse> {
  const res = await fetch("/api/pet/keystroke", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ key_label: keyLabel, phase, switch_id: switchId }),
  });
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return (await res.json()) as KeystrokeResponse;
}

export async function fetchClipboard(): Promise<ClipEntry[]> {
  const res = await fetch("/api/clipboard");
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return (await res.json()) as ClipEntry[];
}

export async function pushClipboard(content: string, sourceOs: string): Promise<ClipEntry> {
  const res = await fetch("/api/clipboard", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ content, source_os: sourceOs }),
  });
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return (await res.json()) as ClipEntry;
}

export async function runAccelProbe(): Promise<ProbeResult[]> {
  const res = await fetch("/api/tools/accel/probe");
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return (await res.json()) as ProbeResult[];
}

export async function runChsrcMirror(target: string, dryRun: boolean): Promise<ChsrcOutput> {
  const res = await fetch("/api/tools/chsrc/run", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ target, dry_run: dryRun }),
  });
  const data = (await res.json()) as ChsrcOutput & { message?: string };
  if (!res.ok) throw new Error(data.message ?? `HTTP ${res.status}`);
  return data;
}
