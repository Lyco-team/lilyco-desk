export type LocaleKey = "zh-CN" | "en-US";
export type KeyPhase = "down" | "up";
export type PetMood = "chill" | "typing" | "excited";

export interface SwitchProfile {
  id: string;
  name: string;
  down_freq_hz: number;
  up_freq_hz: number;
  pack_url: string | null;
  kind: "keyboard" | "mouse";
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

export interface MonitorSummary {
  id: number;
  name: string;
  width: number;
  height: number;
}

export interface ScreenshotResult {
  monitor_name: string;
  width: number;
  height: number;
  data_url: string;
}

export interface ProbeResult {
  id: string;
  label: string;
  host: string;
  resolved_ip: string | null;
  latency_ms: number | null;
}

export interface AccelReport {
  results: ProbeResult[];
  hosts_block: string;
}

export interface ChsrcOutput {
  action: string;
  target: string;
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

export async function fetchClipboard(query = ""): Promise<ClipEntry[]> {
  const qs = query.trim() ? `?q=${encodeURIComponent(query.trim())}` : "";
  const res = await fetch(`/api/clipboard${qs}`);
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

export async function syncOsClipboard(): Promise<ClipEntry> {
  const res = await fetch("/api/clipboard/sync-os", { method: "POST" });
  const data = (await res.json()) as ClipEntry & { message?: string };
  if (!res.ok) throw new Error(data.message ?? `HTTP ${res.status}`);
  return data;
}

export async function toggleClipboardPin(id: number): Promise<void> {
  await fetch(`/api/clipboard/${id}/pin`, { method: "POST" });
}

export async function copyClipboardToOs(id: number): Promise<void> {
  const res = await fetch(`/api/clipboard/${id}/copy`, { method: "POST" });
  if (!res.ok) {
    const data = (await res.json()) as { message?: string };
    throw new Error(data.message ?? `HTTP ${res.status}`);
  }
}

export async function deleteClipboardItem(id: number): Promise<void> {
  await fetch(`/api/clipboard/${id}`, { method: "DELETE" });
}

export async function fetchMonitors(): Promise<MonitorSummary[]> {
  const res = await fetch("/api/tools/screenshot/monitors");
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return (await res.json()) as MonitorSummary[];
}

export async function captureScreenshot(monitorIndex: number): Promise<ScreenshotResult> {
  const res = await fetch("/api/tools/screenshot/capture", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ monitor_index: monitorIndex }),
  });
  const data = (await res.json()) as ScreenshotResult & { message?: string };
  if (!res.ok) throw new Error(data.message ?? `HTTP ${res.status}`);
  return data;
}

export async function runAccelProbe(): Promise<AccelReport> {
  const res = await fetch("/api/tools/accel/probe");
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return (await res.json()) as AccelReport;
}

export async function runChsrcMirror(action: string, target: string): Promise<ChsrcOutput> {
  const res = await fetch("/api/tools/chsrc/run", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ action, target }),
  });
  const data = (await res.json()) as ChsrcOutput & { message?: string };
  if (!res.ok) throw new Error(data.message ?? `HTTP ${res.status}`);
  return data;
}

export interface ArknightsOperatorInfo {
  id: string;
  name_zh: string;
  name_en: string;
  rarity: number;
  role: string;
  downloaded: boolean;
}

export async function fetchArknightsOperators(): Promise<ArknightsOperatorInfo[]> {
  const res = await fetch("/api/arknights/operators");
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return (await res.json()) as ArknightsOperatorInfo[];
}

export async function searchArknightsOperators(q: string): Promise<ArknightsOperatorInfo[]> {
  const res = await fetch(`/api/arknights/search?q=${encodeURIComponent(q)}`);
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return (await res.json()) as ArknightsOperatorInfo[];
}

export interface DownloadOperatorResp {
  ok: boolean;
  resolved_id: string;
  name_zh: string;
}

export async function downloadArknightsOperator(charId: string): Promise<DownloadOperatorResp> {
  const res = await fetch("/api/arknights/download", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ char_id: charId }),
  });
  const data = (await res.json()) as DownloadOperatorResp & { message?: string };
  if (!res.ok) {
    throw new Error(data.message ?? `HTTP ${res.status}`);
  }
  return data;
}

export async function launchNativeOverlay(operatorId: string): Promise<void> {
  const res = await fetch("/api/pet/overlay/launch", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      operator_id: operatorId,
      ui_url: window.location.origin,
    }),
  });
  if (!res.ok) {
    const data = (await res.json()) as { message?: string };
    throw new Error(data.message ?? `HTTP ${res.status}`);
  }
}

export interface PetBehaviorHooks {
  idle: string;
  walk: string;
  keystroke: string;
  click: string;
  sleep: string;
}

export interface PetBehaviorConfig {
  auto_walk: boolean;
  walk_speed: number;
  sleep_after_secs: number;
  global_sound: boolean;
  hooks: PetBehaviorHooks;
}

export const DEFAULT_BEHAVIOR: PetBehaviorConfig = {
  auto_walk: true,
  walk_speed: 1.4,
  sleep_after_secs: 45,
  global_sound: true,
  hooks: {
    idle: "Relax",
    walk: "Move",
    keystroke: "Interact",
    click: "Special",
    sleep: "Sleep",
  },
};

export async function fetchPetBehavior(): Promise<PetBehaviorConfig> {
  const res = await fetch("/api/pet/behavior");
  if (!res.ok) return DEFAULT_BEHAVIOR;
  return (await res.json()) as PetBehaviorConfig;
}

export async function savePetBehavior(cfg: PetBehaviorConfig): Promise<PetBehaviorConfig> {
  const res = await fetch("/api/pet/behavior", {
    method: "PUT",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(cfg),
  });
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return (await res.json()) as PetBehaviorConfig;
}

export interface EcosystemTool {
  id: string;
  name: string;
  binary: string;
  available: boolean;
  description: string;
}

export interface BrainMemory {
  id: number;
  kind: string;
  title: string;
  content: string;
  tags: string;
  source_tool: string;
  recall_count: number;
  created_at: string;
}

export interface BrainSchedule {
  id: number;
  time_slot: string;
  title: string;
  done: boolean;
  created_at: string;
}

export interface BrainToolStep {
  tool: string;
  action: string;
  ok: boolean;
  output_preview: string;
}

export interface BrainStatus {
  minicpm_endpoint: string;
  minicpm_model: string;
  minicpm_online: boolean;
  colibri_online: boolean;
  active_engine: string;
  turso_synced: boolean;
  memory_count: number;
  tools: EcosystemTool[];
}

export interface BrainChatResponse {
  reply: string;
  used_minicpm: boolean;
  steps: BrainToolStep[];
  recalled_memories: BrainMemory[];
  saved_memory_id: number | null;
}

export async function fetchBrainStatus(): Promise<BrainStatus> {
  const res = await fetch("/api/brain/status");
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return (await res.json()) as BrainStatus;
}

export async function sendBrainChat(
  prompt: string,
  minicpmEndpoint?: string,
  minicpmModel?: string
): Promise<BrainChatResponse> {
  const res = await fetch("/api/brain/chat", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({
      prompt,
      minicpm_endpoint: minicpmEndpoint || undefined,
      minicpm_model: minicpmModel || undefined,
    }),
  });
  const data = (await res.json()) as BrainChatResponse & { message?: string };
  if (!res.ok) throw new Error(data.message ?? `HTTP ${res.status}`);
  return data;
}

export async function fetchBrainMemories(q = ""): Promise<BrainMemory[]> {
  const url = q.trim()
    ? `/api/brain/memories?q=${encodeURIComponent(q.trim())}`
    : "/api/brain/memories";
  const res = await fetch(url);
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return (await res.json()) as BrainMemory[];
}

export async function fetchBrainSchedules(): Promise<BrainSchedule[]> {
  const res = await fetch("/api/brain/schedules");
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return (await res.json()) as BrainSchedule[];
}

export async function toggleBrainSchedule(id: number): Promise<void> {
  await fetch(`/api/brain/schedules/${id}/toggle`, { method: "POST" });
}

export interface SecretsStatus {
  kuake_cookie_set: boolean;
  turso_configured: boolean;
  gguf_downloaded: boolean;
  gguf_path: string;
}

export async function fetchSecretsStatus(): Promise<SecretsStatus> {
  const res = await fetch("/api/brain/secrets/status");
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return (await res.json()) as SecretsStatus;
}

export async function saveBrainSecrets(payload: {
  kuake_cookie?: string;
  turso_url?: string;
  turso_token?: string;
}): Promise<void> {
  const res = await fetch("/api/brain/secrets", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
}

export async function downloadMiniCpmGguf(): Promise<void> {
  const res = await fetch("/api/brain/llm/download", { method: "POST" });
  if (!res.ok) {
    const data = (await res.json()) as { message?: string };
    throw new Error(data.message ?? `HTTP ${res.status}`);
  }
}

export async function launchEmbeddedLlama(): Promise<void> {
  const res = await fetch("/api/brain/llm/launch", { method: "POST" });
  if (!res.ok) {
    const data = (await res.json()) as { message?: string };
    throw new Error(data.message ?? `HTTP ${res.status}`);
  }
}

export interface AmbientContext {
  local_time: string;
  hour: number;
  is_late_night: boolean;
  active_app: string;
  inferred_activity: string;
  keystrokes: number;
}

export interface AmbientCheckResponse {
  context: AmbientContext;
  voice_key: string;
  voice_line: string;
  bubble_text: string;
  used_minicpm: boolean;
}

export async function triggerAmbientCompanion(payload: {
  operator_id?: string;
  operator_name?: string;
  trigger?: string;
}): Promise<AmbientCheckResponse> {
  const res = await fetch("/api/brain/ambient", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return (await res.json()) as AmbientCheckResponse;
}

export async function openKuakeLogin(): Promise<void> {
  const res = await fetch("/api/tools/kuake/login", { method: "POST" });
  if (!res.ok) {
    const data = (await res.json()) as { message?: string };
    throw new Error(data.message ?? `HTTP ${res.status}`);
  }
}

export interface MarketToolSpec {
  name: string;
  provider: string;
  kind: "builtin" | "http" | "cli" | string;
  description: string;
  endpoint_or_cmd: string;
  installed: boolean;
}

export async function fetchToolMarket(): Promise<MarketToolSpec[]> {
  const res = await fetch("/api/brain/market");
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return (await res.json()) as MarketToolSpec[];
}

export async function installMarketTool(name: string): Promise<MarketToolSpec> {
  const res = await fetch("/api/brain/market/install", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ name }),
  });
  const data = (await res.json()) as MarketToolSpec & { message?: string };
  if (!res.ok) throw new Error(data.message ?? `HTTP ${res.status}`);
  return data;
}

export async function registerCustomTool(payload: {
  name: string;
  provider?: string;
  kind: "http" | "cli";
  description: string;
  endpoint_or_cmd: string;
}): Promise<MarketToolSpec> {
  const res = await fetch("/api/brain/market/register", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(payload),
  });
  const data = (await res.json()) as MarketToolSpec & { message?: string };
  if (!res.ok) throw new Error(data.message ?? `HTTP ${res.status}`);
  return data;
}

export async function launchColibriEngine(): Promise<void> {
  const res = await fetch("/api/brain/colibri/launch", { method: "POST" });
  if (!res.ok) {
    const data = (await res.json()) as { message?: string };
    throw new Error(data.message ?? `HTTP ${res.status}`);
  }
}

export async function stopColibriEngine(): Promise<void> {
  const res = await fetch("/api/brain/colibri/stop", { method: "POST" });
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
}

export interface ProfileEntry {
  key: string;
  value: string;
}

export interface ProviderManifestSummary {
  id: string;
  name: string;
  category: string;
  description: string;
  default_enabled: boolean;
  tools: Array<{ name: string; kind: string; description: string }>;
}

export async function fetchBrainProfile(): Promise<ProfileEntry[]> {
  const res = await fetch("/api/brain/profile");
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return (await res.json()) as ProfileEntry[];
}

export async function fetchAiProviders(): Promise<ProviderManifestSummary[]> {
  const res = await fetch("/api/ai/providers");
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return (await res.json()) as ProviderManifestSummary[];
}

export interface TtsStatus {
  zonos_online: boolean;
  zonos_installed: boolean;
  tts_endpoint: string;
  active_backend: string;
  architecture_note: string;
  local_runtime_available: boolean;
  local_tts_installed: boolean;
  local_tts_model: string;
  local_tts_voices: number;
  zipvoice_installed: boolean;
  zipvoice_model: string;
  asr_installed: boolean;
  asr_model: string;
  reference_char_id: string | null;
  reference_clips: number;
  reference_source: string | null;
  norm_rules: string[];
}

export interface ReferenceSampleInfo {
  char_id: string;
  clip: string;
  url: string;
  local_path: string;
  size_bytes: number;
  duration_secs: number;
  transcript: string;
  language: string;
  learned_at_unix: number;
}

export interface ReferenceStatus {
  char_id: string | null;
  clips: ReferenceSampleInfo[];
  active_reference: string | null;
  reference_text: string;
  source: string;
  source_url_template: string;
  supported_languages: string[];
}

export interface LearnVoiceResp {
  ok: boolean;
  char_id: string;
  lang: string;
  downloaded: number;
  transcribed: number;
  skipped: number;
  active_reference: string | null;
  reference_text: string;
  clips: ReferenceSampleInfo[];
}

export interface AsrTranscript {
  text: string;
  language: string;
  emotion: string;
  event: string;
  duration_secs: number;
  wall_secs: number;
  rtf: number;
  model: string;
}

export async function fetchTtsStatus(): Promise<TtsStatus> {
  const res = await fetch("/api/tts/status");
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return (await res.json()) as TtsStatus;
}

export async function fetchTtsReference(charId = "char_002_amiya"): Promise<ReferenceStatus> {
  const res = await fetch(`/api/tts/reference?char_id=${encodeURIComponent(charId)}`);
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
  return (await res.json()) as ReferenceStatus;
}

export async function learnVoiceReference(req: {
  char_id: string;
  lang?: string;
  clips?: number[];
  limit?: number;
  transcript?: string;
}): Promise<LearnVoiceResp> {
  const res = await fetch("/api/tts/reference/learn", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify(req),
  });
  if (!res.ok) {
    const data = (await res.json()) as { message?: string };
    throw new Error(data.message ?? `HTTP ${res.status}`);
  }
  return (await res.json()) as LearnVoiceResp;
}

export async function transcribeAudioBase64(
  wavBase64: string,
  language = "zh",
  filename = "audio.wav"
): Promise<AsrTranscript> {
  const res = await fetch("/api/asr/transcribe", {
    method: "POST",
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ wav_base64: wavBase64, language, filename }),
  });
  if (!res.ok) {
    const data = (await res.json()) as { message?: string };
    throw new Error(data.message ?? `HTTP ${res.status}`);
  }
  return (await res.json()) as AsrTranscript;
}

export async function launchZonosTts(): Promise<void> {
  const res = await fetch("/api/tts/zonos/launch", { method: "POST" });
  if (!res.ok) {
    const data = (await res.json()) as { message?: string };
    throw new Error(data.message ?? `HTTP ${res.status}`);
  }
}

export async function stopZonosTts(): Promise<void> {
  const res = await fetch("/api/tts/zonos/stop", { method: "POST" });
  if (!res.ok) throw new Error(`HTTP ${res.status}`);
}

let activeTtsAudio: HTMLAudioElement | null = null;

export function stopAllTtsPlayback(): void {
  if (activeTtsAudio) {
    activeTtsAudio.pause();
    activeTtsAudio = null;
  }
  if (typeof window !== "undefined" && "speechSynthesis" in window) {
    window.speechSynthesis.cancel();
  }
}

export interface SpeakTtsOptions {
  backend?: "auto" | "kokoro" | "zipvoice" | "zonos" | "browser";
  sid?: number;
  charId?: string;
  voice?: string;
  speed?: number;
}

/**
 * Speak text via local Colibri-style in-process sherpa-onnx TTS (`/api/tts/speak`:
 * Kokoro-82M v1.1-zh / ZipVoice zero-shot clone / ZONOS3-Mini HTTP), seamlessly falling
 * back to browser Web Speech API when local neural TTS is offline.
 */
export async function speakWithTtsFallback(
  text: string,
  opts: SpeakTtsOptions = {}
): Promise<"kokoro" | "zipvoice" | "zonos3" | "web-speech" | "none"> {
  const clean = text.trim().slice(0, 320);
  if (!clean) return "none";
  stopAllTtsPlayback();
  if (opts.backend !== "browser") {
    try {
      const res = await fetch("/api/tts/speak", {
        method: "POST",
        headers: { "Content-Type": "application/json" },
        body: JSON.stringify({
          text: clean,
          voice: opts.voice ?? (opts.sid !== undefined ? String(opts.sid) : "amiya"),
          language: "zh",
          backend: opts.backend ?? "auto",
          sid: opts.sid,
          char_id: opts.charId,
          speed: opts.speed,
        }),
      });
      if (res.ok) {
        const blob = await res.blob();
        const url = URL.createObjectURL(blob);
        const audio = new Audio(url);
        activeTtsAudio = audio;
        audio.onended = () => URL.revokeObjectURL(url);
        await audio.play();
        return opts.backend === "zipvoice" || (opts.backend === "auto" && !!opts.charId)
          ? "zipvoice"
          : "kokoro";
      }
    } catch {
      /* fall through to browser speech synthesis */
    }
  }
  if (typeof window !== "undefined" && "speechSynthesis" in window) {
    const utt = new SpeechSynthesisUtterance(clean);
    utt.lang = "zh-CN";
    utt.rate = 1.05;
    utt.pitch = 1.12;
    window.speechSynthesis.speak(utt);
    return "web-speech";
  }
  return "none";
}
