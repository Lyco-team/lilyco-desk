//! Zero-Python in-process bridge to `sherpa-onnx` C API via runtime `dlopen`.
//!
//! Colibri philosophy in Lilyco Desk:
//! - 纯 Rust 宿主进程内直接调用 C++/ONNX 推理库，**零 Python 运行时**；
//! - 模型按需懒加载并常驻内存（Kokoro 82M ≈ 408MB / ZipVoice int8 ≈ 197MB / SenseVoice int8 ≈ 229MB），
//!   未调用时几乎零占用；
//! - 推理在 `spawn_blocking` + `nice 19` 低优先级线程执行，不阻塞 axum 异步调度。
//!
//! 结构体布局与 `sherpa-onnx` 2.0.1 `c-api.h` 一致（x86_64/aarch64 Linux 64-bit），
//! 单元测试通过 `size_of` 断言 ABI 大小。

use desk_core::config::VoiceConfig;
use std::ffi::{c_char, c_void, CStr, CString};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

// ────────────────────────────────────────────────────────────────────────────
// Raw C ABI structs (must match sherpa-onnx c-api.h field order & padding)
// ────────────────────────────────────────────────────────────────────────────

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineTtsVitsModelConfig {
    model: *const c_char,
    lexicon: *const c_char,
    tokens: *const c_char,
    data_dir: *const c_char,
    noise_scale: f32,
    noise_scale_w: f32,
    length_scale: f32,
    dict_dir: *const c_char,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineTtsMatchaModelConfig {
    acoustic_model: *const c_char,
    vocoder: *const c_char,
    lexicon: *const c_char,
    tokens: *const c_char,
    data_dir: *const c_char,
    noise_scale: f32,
    length_scale: f32,
    dict_dir: *const c_char,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineTtsKokoroModelConfig {
    model: *const c_char,
    voices: *const c_char,
    tokens: *const c_char,
    data_dir: *const c_char,
    length_scale: f32,
    dict_dir: *const c_char,
    lexicon: *const c_char,
    lang: *const c_char,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineTtsKittenModelConfig {
    model: *const c_char,
    voices: *const c_char,
    tokens: *const c_char,
    data_dir: *const c_char,
    length_scale: f32,
    lexicon: *const c_char,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineTtsZipvoiceModelConfig {
    tokens: *const c_char,
    encoder: *const c_char,
    decoder: *const c_char,
    vocoder: *const c_char,
    data_dir: *const c_char,
    lexicon: *const c_char,
    feat_scale: f32,
    t_shift: f32,
    target_rms: f32,
    guidance_scale: f32,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineTtsPocketModelConfig {
    lm_flow: *const c_char,
    lm_main: *const c_char,
    encoder: *const c_char,
    decoder: *const c_char,
    text_conditioner: *const c_char,
    vocab_json: *const c_char,
    token_scores_json: *const c_char,
    voice_embedding_cache_capacity: i32,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineTtsSupertonicModelConfig {
    duration_predictor: *const c_char,
    text_encoder: *const c_char,
    vector_estimator: *const c_char,
    vocoder: *const c_char,
    tts_json: *const c_char,
    unicode_indexer: *const c_char,
    voice_style: *const c_char,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineTtsModelConfig {
    vits: OfflineTtsVitsModelConfig,
    num_threads: i32,
    debug: i32,
    provider: *const c_char,
    matcha: OfflineTtsMatchaModelConfig,
    kokoro: OfflineTtsKokoroModelConfig,
    kitten: OfflineTtsKittenModelConfig,
    zipvoice: OfflineTtsZipvoiceModelConfig,
    pocket: OfflineTtsPocketModelConfig,
    supertonic: OfflineTtsSupertonicModelConfig,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineTtsConfig {
    model: OfflineTtsModelConfig,
    rule_fsts: *const c_char,
    max_num_sentences: i32,
    rule_fars: *const c_char,
    silence_scale: f32,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct GenerationConfig {
    silence_scale: f32,
    speed: f32,
    sid: i32,
    reference_audio: *const f32,
    reference_audio_len: i32,
    reference_sample_rate: i32,
    reference_text: *const c_char,
    num_steps: i32,
    extra: *const c_char,
    phoneme_codepoints: *const i32,
    phoneme_codepoints_lens: *const i32,
    phoneme_codepoints_num_sentences: i32,
    tokens: *const *const c_char,
    tokens_lens: *const i32,
    tokens_num_sentences: i32,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct GeneratedAudio {
    samples: *const f32,
    n: i32,
    sample_rate: i32,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct FeatureConfig {
    sample_rate: i32,
    feature_dim: i32,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineTransducerModelConfig {
    encoder: *const c_char,
    decoder: *const c_char,
    joiner: *const c_char,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineParaformerModelConfig {
    model: *const c_char,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineNemoEncDecCtcModelConfig {
    model: *const c_char,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineWhisperModelConfig {
    encoder: *const c_char,
    decoder: *const c_char,
    language: *const c_char,
    task: *const c_char,
    tail_paddings: i32,
    enable_token_timestamps: i32,
    enable_segment_timestamps: i32,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineTdnnModelConfig {
    model: *const c_char,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineSenseVoiceModelConfig {
    model: *const c_char,
    language: *const c_char,
    use_itn: i32,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineMoonshineModelConfig {
    preprocessor: *const c_char,
    encoder: *const c_char,
    uncached_decoder: *const c_char,
    cached_decoder: *const c_char,
    merged_decoder: *const c_char,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineFireRedAsrModelConfig {
    encoder: *const c_char,
    decoder: *const c_char,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineDolphinModelConfig {
    model: *const c_char,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineZipformerCtcModelConfig {
    model: *const c_char,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineCanaryModelConfig {
    encoder: *const c_char,
    decoder: *const c_char,
    src_lang: *const c_char,
    tgt_lang: *const c_char,
    use_pnc: i32,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineWenetCtcModelConfig {
    model: *const c_char,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineOmnilingualAsrCtcModelConfig {
    model: *const c_char,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineMedAsrCtcModelConfig {
    model: *const c_char,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineFunAsrNanoModelConfig {
    encoder_adaptor: *const c_char,
    llm: *const c_char,
    embedding: *const c_char,
    tokenizer: *const c_char,
    system_prompt: *const c_char,
    user_prompt: *const c_char,
    max_new_tokens: i32,
    temperature: f32,
    top_p: f32,
    seed: i32,
    language: *const c_char,
    itn: i32,
    hotwords: *const c_char,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineFireRedAsrCtcModelConfig {
    model: *const c_char,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineQwen3AsrModelConfig {
    conv_frontend: *const c_char,
    encoder: *const c_char,
    decoder: *const c_char,
    tokenizer: *const c_char,
    max_total_len: i32,
    max_new_tokens: i32,
    temperature: f32,
    top_p: f32,
    seed: i32,
    hotwords: *const c_char,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineCohereTranscribeModelConfig {
    encoder: *const c_char,
    decoder: *const c_char,
    language: *const c_char,
    use_punct: i32,
    use_itn: i32,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineModelConfig {
    transducer: OfflineTransducerModelConfig,
    paraformer: OfflineParaformerModelConfig,
    nemo_ctc: OfflineNemoEncDecCtcModelConfig,
    whisper: OfflineWhisperModelConfig,
    tdnn: OfflineTdnnModelConfig,
    tokens: *const c_char,
    num_threads: i32,
    debug: i32,
    provider: *const c_char,
    model_type: *const c_char,
    modeling_unit: *const c_char,
    bpe_vocab: *const c_char,
    telespeech_ctc: *const c_char,
    sense_voice: OfflineSenseVoiceModelConfig,
    moonshine: OfflineMoonshineModelConfig,
    fire_red_asr: OfflineFireRedAsrModelConfig,
    dolphin: OfflineDolphinModelConfig,
    zipformer_ctc: OfflineZipformerCtcModelConfig,
    canary: OfflineCanaryModelConfig,
    wenet_ctc: OfflineWenetCtcModelConfig,
    omnilingual: OfflineOmnilingualAsrCtcModelConfig,
    medasr: OfflineMedAsrCtcModelConfig,
    funasr_nano: OfflineFunAsrNanoModelConfig,
    fire_red_asr_ctc: OfflineFireRedAsrCtcModelConfig,
    qwen3_asr: OfflineQwen3AsrModelConfig,
    cohere_transcribe: OfflineCohereTranscribeModelConfig,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineLmConfig {
    model: *const c_char,
    scale: f32,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct HomophoneReplacerConfig {
    dict_dir: *const c_char,
    lexicon: *const c_char,
    rule_fsts: *const c_char,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineCtcFstDecoderConfig {
    graph: *const c_char,
    max_active: i32,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineRecognizerConfig {
    feat_config: FeatureConfig,
    model_config: OfflineModelConfig,
    lm_config: OfflineLmConfig,
    decoding_method: *const c_char,
    max_active_paths: i32,
    hotwords_file: *const c_char,
    hotwords_score: f32,
    rule_fsts: *const c_char,
    rule_fars: *const c_char,
    blank_penalty: f32,
    hr: HomophoneReplacerConfig,
    ctc_fst_decoder_config: OfflineCtcFstDecoderConfig,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineRecognizerResult {
    text: *const c_char,
    timestamps: *const f32,
    count: i32,
    tokens: *const c_char,
    tokens_arr: *const *const c_char,
    json: *const c_char,
    lang: *const c_char,
    emotion: *const c_char,
    event: *const c_char,
    durations: *const f32,
    ys_log_probs: *const f32,
    segment_timestamps: *const f32,
    segment_durations: *const f32,
    segment_texts: *const c_char,
    segment_texts_arr: *const *const c_char,
    segment_count: i32,
}

#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineTts {
    _private: [u8; 0],
}
#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineRecognizer {
    _private: [u8; 0],
}
#[repr(C)]
// rule-of-4 例外：sherpa-onnx C API ABI 镜像，字段数由 c-api.h 布局决定
struct OfflineStream {
    _private: [u8; 0],
}

type ProgressCallback = Option<unsafe extern "C" fn(*const f32, i32, f32, *mut c_void) -> i32>;

// ────────────────────────────────────────────────────────────────────────────
// Dynamic library loader
// ────────────────────────────────────────────────────────────────────────────

pub(crate) struct SherpaApi {
    _lib: libloading::Library,
    create_tts: unsafe extern "C" fn(*const OfflineTtsConfig) -> *const OfflineTts,
    destroy_tts: unsafe extern "C" fn(*const OfflineTts),
    tts_sample_rate: unsafe extern "C" fn(*const OfflineTts) -> i32,
    tts_num_speakers: unsafe extern "C" fn(*const OfflineTts) -> i32,
    tts_generate: unsafe extern "C" fn(
        *const OfflineTts,
        *const c_char,
        *const GenerationConfig,
        ProgressCallback,
        *mut c_void,
    ) -> *const GeneratedAudio,
    destroy_generated_audio: unsafe extern "C" fn(*const GeneratedAudio),
    create_recognizer:
        unsafe extern "C" fn(*const OfflineRecognizerConfig) -> *const OfflineRecognizer,
    destroy_recognizer: unsafe extern "C" fn(*const OfflineRecognizer),
    create_stream: unsafe extern "C" fn(*const OfflineRecognizer) -> *const OfflineStream,
    accept_waveform: unsafe extern "C" fn(*const OfflineStream, i32, *const f32, i32),
    decode_stream: unsafe extern "C" fn(*const OfflineRecognizer, *const OfflineStream),
    get_result: unsafe extern "C" fn(*const OfflineStream) -> *const OfflineRecognizerResult,
    destroy_result: unsafe extern "C" fn(*const OfflineRecognizerResult),
    destroy_stream: unsafe extern "C" fn(*const OfflineStream),
}

// SAFETY: function pointers into a process-lifetime shared library are immutable after load.
unsafe impl Send for SherpaApi {}
unsafe impl Sync for SherpaApi {}

fn user_home() -> PathBuf {
    std::env::var("HOME")
        .or_else(|_| std::env::var("USERPROFILE"))
        .ok()
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."))
}

fn expand_tilde(raw: &str) -> PathBuf {
    if let Some(rest) = raw.strip_prefix("~/") {
        return user_home().join(rest);
    }
    if raw == "~" {
        return user_home();
    }
    PathBuf::from(raw)
}

/// Expand a simple glob pattern (only `*` path segments) into existing file paths.
fn expand_glob(pattern: &str) -> Vec<PathBuf> {
    let expanded = expand_tilde(pattern);
    let mut current = vec![expanded];
    let mut depth = 0usize;
    while depth < 12 {
        let mut next = Vec::new();
        let mut had_glob = false;
        for path in current {
            let comps: Vec<_> = path.components().collect();
            let star_pos = comps.iter().position(|c| {
                c.as_os_str()
                    .to_string_lossy()
                    .contains('*')
            });
            if let Some(idx) = star_pos {
                had_glob = true;
                let prefix: PathBuf = comps[..idx].iter().collect();
                let pattern_part = comps[idx].as_os_str().to_string_lossy().to_string();
                let suffix: PathBuf = comps[idx + 1..].iter().collect();
                if let Ok(entries) = std::fs::read_dir(&prefix) {
                    for entry in entries.flatten() {
                        let name = entry.file_name().to_string_lossy().to_string();
                        if wildcard_match(&pattern_part, &name) {
                            let mut candidate = prefix.join(&name);
                            if !suffix.as_os_str().is_empty() {
                                candidate = candidate.join(&suffix);
                            }
                            next.push(candidate);
                        }
                    }
                }
            } else {
                next.push(path);
            }
        }
        current = next;
        if !had_glob || current.is_empty() {
            break;
        }
        depth += 1;
    }
    current
}

/// Minimal `*` wildcard matcher (anchored, supports any number of `*`).
fn wildcard_match(pattern: &str, text: &str) -> bool {
    let parts: Vec<&str> = pattern.split('*').collect();
    if parts.len() == 1 {
        return pattern == text;
    }
    let starts_anchored = !pattern.starts_with('*');
    let ends_anchored = !pattern.ends_with('*');
    let mut rest = text;
    if starts_anchored {
        if !rest.starts_with(parts[0]) {
            return false;
        }
        rest = &rest[parts[0].len()..];
    }
    for (idx, part) in parts.iter().enumerate().skip(1) {
        if part.is_empty() {
            continue;
        }
        if ends_anchored && idx == parts.len() - 1 {
            return rest.ends_with(part);
        }
        match rest.find(part) {
            Some(pos) => rest = &rest[pos + part.len()..],
            None => return false,
        }
    }
    true
}

fn candidate_lib_paths() -> Vec<PathBuf> {
    let cfg = &VoiceConfig::runtime().paths;
    let mut out = Vec::new();
    if let Ok(file) = std::env::var(&cfg.sherpa_lib_env) {
        out.push(PathBuf::from(file));
    }
    if let Ok(dir) = std::env::var(&cfg.sherpa_lib_dir_env) {
        out.push(PathBuf::from(&dir).join(&VoiceConfig::runtime().ffi.lib_filename));
    }
    for pattern in &cfg.lib_candidates {
        out.extend(expand_glob(pattern));
    }
    out
}

unsafe fn load_symbol<T: Copy>(lib: &libloading::Library, name: &[u8]) -> Result<T, String> {
    let sym = lib
        .get::<T>(name)
        .map_err(|e| format!("dlsym {} failed: {e}", String::from_utf8_lossy(name)))?;
    Ok(*sym)
}

fn load_api() -> Result<Arc<SherpaApi>, String> {
    let mut errors = Vec::new();
    for path in candidate_lib_paths() {
        if !path.is_file() {
            continue;
        }
        let lib = match unsafe { libloading::Library::new(&path) } {
            Ok(l) => l,
            Err(e) => {
                errors.push(format!("{}: {e}", path.display()));
                continue;
            }
        };
        let loaded = (|| -> Result<SherpaApi, String> {
            unsafe {
                Ok(SherpaApi {
                    create_tts: load_symbol(&lib, b"SherpaOnnxCreateOfflineTts\0")?,
                    destroy_tts: load_symbol(&lib, b"SherpaOnnxDestroyOfflineTts\0")?,
                    tts_sample_rate: load_symbol(&lib, b"SherpaOnnxOfflineTtsSampleRate\0")?,
                    tts_num_speakers: load_symbol(&lib, b"SherpaOnnxOfflineTtsNumSpeakers\0")?,
                    tts_generate: load_symbol(&lib, b"SherpaOnnxOfflineTtsGenerateWithConfig\0")?,
                    destroy_generated_audio: load_symbol(
                        &lib,
                        b"SherpaOnnxDestroyOfflineTtsGeneratedAudio\0",
                    )?,
                    create_recognizer: load_symbol(&lib, b"SherpaOnnxCreateOfflineRecognizer\0")?,
                    destroy_recognizer: load_symbol(&lib, b"SherpaOnnxDestroyOfflineRecognizer\0")?,
                    create_stream: load_symbol(&lib, b"SherpaOnnxCreateOfflineStream\0")?,
                    accept_waveform: load_symbol(&lib, b"SherpaOnnxAcceptWaveformOffline\0")?,
                    decode_stream: load_symbol(&lib, b"SherpaOnnxDecodeOfflineStream\0")?,
                    get_result: load_symbol(&lib, b"SherpaOnnxGetOfflineStreamResult\0")?,
                    destroy_result: load_symbol(&lib, b"SherpaOnnxDestroyOfflineRecognizerResult\0")?,
                    destroy_stream: load_symbol(&lib, b"SherpaOnnxDestroyOfflineStream\0")?,
                    _lib: lib,
                })
            }
        })();
        match loaded {
            Ok(api) => return Ok(Arc::new(api)),
            Err(e) => errors.push(format!("{}: {e}", path.display())),
        }
    }
    Err(if errors.is_empty() {
        "未找到 libsherpa-onnx-c-api.so（可设置 SHERPA_ONNX_LIB 指向该动态库）".to_string()
    } else {
        errors.join("; ")
    })
}

pub(crate) fn api() -> Result<Arc<SherpaApi>, String> {
    static API: OnceLock<Result<Arc<SherpaApi>, String>> = OnceLock::new();
    API.get_or_init(load_api).clone()
}

pub fn runtime_available() -> bool {
    api().is_ok()
}

// ────────────────────────────────────────────────────────────────────────────
// Text normalization (zh) + WAV helpers (pure Rust)
// ────────────────────────────────────────────────────────────────────────────

const ZH_DIGITS: [&str; 10] = ["零", "一", "二", "三", "四", "五", "六", "七", "八", "九"];

fn digits_to_zh(s: &str) -> String {
    s.chars()
        .filter_map(|c| c.to_digit(10).map(|d| ZH_DIGITS[d as usize]))
        .collect()
}

/// Convert a non-negative integer (< 10^12) into standard Mandarin reading.
pub fn int_to_zh(n: u64) -> String {
    if n == 0 {
        return "零".to_string();
    }
    let units = ["", "十", "百", "千"];
    let big_units = ["", "万", "亿"];
    let groups: Vec<String> = {
        let mut s = n.to_string();
        let mut g = Vec::new();
        while !s.is_empty() {
            let split = s.len().saturating_sub(4);
            g.insert(0, s.split_off(split));
            s = s[..split].to_string();
        }
        g
    };
    let mut out = String::new();
    let group_len = groups.len();
    for (gi, group) in groups.iter().enumerate() {
        let val: u64 = group.parse().unwrap_or(0);
        if val == 0 {
            if !out.is_empty() && !out.ends_with('零') {
                out.push('零');
            }
            continue;
        }
        let chars: Vec<char> = group.chars().collect();
        let mut part = String::new();
        let mut pending_zero = false;
        for (i, ch) in chars.iter().enumerate() {
            let d = ch.to_digit(10).unwrap_or(0) as usize;
            let pos = chars.len() - 1 - i;
            if d == 0 {
                if !part.is_empty() {
                    pending_zero = true;
                }
            } else {
                if pending_zero {
                    part.push('零');
                    pending_zero = false;
                }
                part.push_str(ZH_DIGITS[d]);
                part.push_str(units[pos]);
            }
        }
        // "一万零五" needs 零 between groups when lower group < 1000
        if !out.is_empty() && gi > 0 && val < 1000 && !out.ends_with('零') {
            out.push('零');
        }
        out.push_str(&part);
        out.push_str(big_units[group_len - 1 - gi]);
    }
    while out.ends_with('零') {
        out.pop();
    }
    if let Some(stripped) = out.strip_prefix("一十") {
        out = format!("十{stripped}");
    }
    out
}

fn number_to_zh(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some((int_part, frac_part)) = trimmed.split_once('.') {
        let ip: u64 = int_part.parse().unwrap_or(0);
        let frac: String = frac_part
            .chars()
            .filter_map(|c| c.to_digit(10).map(|d| ZH_DIGITS[d as usize]))
            .collect();
        format!("{}点{}", int_to_zh(ip), frac)
    } else if let Ok(n) = trimmed.parse::<u64>() {
        int_to_zh(n)
    } else {
        trimmed.to_string()
    }
}

fn is_ascii_digit(c: char) -> bool {
    c.is_ascii_digit()
}

fn read_number_at(chars: &[char], start: usize) -> Option<(String, usize)> {
    let mut i = start;
    let mut saw_digit = false;
    while i < chars.len() && (is_ascii_digit(chars[i]) || chars[i] == '.') {
        if is_ascii_digit(chars[i]) {
            saw_digit = true;
        }
        i += 1;
    }
    if !saw_digit {
        return None;
    }
    let mut raw: String = chars[start..i].iter().collect();
    while raw.ends_with('.') {
        raw.pop();
        i -= 1;
    }
    Some((raw, i))
}

/// Normalize Chinese TTS input: Arabic numerals → spoken Chinese (years read digit-wise,
/// dates / times / decimals / percentages / long phone numbers handled explicitly), plus
/// common symbol replacements. This fixes both Kokoro OOV digits and ZipVoice dropping digits.
pub fn normalize_zh_text(input: &str) -> String {
    let ncfg = &VoiceConfig::runtime().normalize;
    let chars: Vec<char> = input.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        let c = chars[i];
        if !(is_ascii_digit(c) || (c == '.' && i + 1 < chars.len() && is_ascii_digit(chars[i + 1])))
        {
            if ncfg.filter_chars.contains(c) {
                // dropped per config/voice.toml [normalize].filter_chars
            } else if let Some(repl) = ncfg.symbol_replacements.get(&c.to_string()) {
                out.push_str(repl);
            } else {
                out.push(c);
            }
            i += 1;
            continue;
        }
        let Some((raw, mut end)) = read_number_at(&chars, i) else {
            out.push(c);
            i += 1;
            continue;
        };
        // Peek tail chars
        let tail_has = |ch: char| end < chars.len() && chars[end] == ch;
        // Year: 2026年 (4 digits) → digit-by-digit
        if raw.len() == 4 && !raw.contains('.') && tail_has('年') {
            out.push_str(&digits_to_zh(&raw));
            out.push('年');
            i = end + 1;
            continue;
        }
        // 2025-06-18 style ISO date
        if raw.len() == ncfg.iso_date_len && !raw.contains('.') && tail_has('-') {
            let tail_len = ncfg.iso_date_tail_len;
            let rest: String = chars[end + 1..].iter().take(tail_len).collect();
            let parts: Vec<&str> = rest.split('-').collect();
            if parts.len() == 2
                && parts[0].len() == ncfg.iso_date_part_len
                && parts[1].len() == ncfg.iso_date_part_len
                && parts.iter().all(|p| p.chars().all(is_ascii_digit))
            {
                out.push_str(&digits_to_zh(&raw));
                out.push('年');
                out.push_str(&number_to_zh(parts[0]));
                out.push('月');
                out.push_str(&number_to_zh(parts[1]));
                out.push('日');
                i = end + 1 + tail_len;
                continue;
            }
        }
        // Percentage: 12.5% → 百分之十二点五
        if tail_has('%') {
            out.push_str("百分之");
            out.push_str(&number_to_zh(&raw));
            i = end + 1;
            continue;
        }
        // Time 2点30分 / 2:30
        if !raw.contains('.') && raw.len() <= ncfg.short_time_max_len && (tail_has('点') || tail_has(':')) {
            let hour: u64 = raw.parse().unwrap_or(0);
            out.push_str(&int_to_zh(hour));
            out.push('点');
            end += 1;
            if let Some((min_raw, min_end)) = read_number_at(&chars, end) {
                if !min_raw.contains('.') && min_raw.len() <= ncfg.short_time_max_len {
                    if let Ok(min) = min_raw.parse::<u64>() {
                        if min > 0 {
                            if min < 10 {
                                out.push('零');
                            }
                            out.push_str(&int_to_zh(min));
                            let has_fen = min_end < chars.len() && chars[min_end] == '分';
                            out.push('分');
                            end = min_end + usize::from(has_fen);
                        } else if min_end < chars.len() && chars[min_end] == '分' {
                            end = min_end + 1;
                        }
                    }
                }
            }
            i = end;
            continue;
        }
        // Decimal 3.5 → 三点五 (or plain integer)
        if raw.contains('.') {
            out.push_str(&number_to_zh(&raw));
            i = end;
            continue;
        }
        // Long phone / ID read digit-by-digit
        if raw.len() >= ncfg.long_number_digits {
            out.push_str(&digits_to_zh(&raw));
            i = end;
            continue;
        }
        out.push_str(&number_to_zh(&raw));
        // 2026年12月15日: month/day handled by number_to_zh on next loop iterations
        i = end;
    }
    // collapse repeated whitespace
    out.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Split text into chunks by sentence punctuation, each roughly `max_chars` long.
pub fn split_chunks(text: &str, max_chars: usize) -> Vec<String> {
    let endings: Vec<char> = VoiceConfig::runtime()
        .normalize
        .sentence_endings
        .chars()
        .collect();
    let mut sentences = Vec::new();
    let mut cur = String::new();
    for ch in text.chars() {
        cur.push(ch);
        if endings.contains(&ch) {
            let t = cur.trim();
            if !t.is_empty() {
                sentences.push(t.to_string());
            }
            cur.clear();
        }
    }
    let t = cur.trim();
    if !t.is_empty() {
        sentences.push(t.to_string());
    }
    let mut chunks = Vec::new();
    let mut buf = String::new();
    for s in sentences {
        if !buf.is_empty() && buf.chars().count() + s.chars().count() > max_chars {
            chunks.push(buf.trim().to_string());
            buf.clear();
        }
        buf.push_str(&s);
    }
    if !buf.trim().is_empty() {
        chunks.push(buf.trim().to_string());
    }
    if chunks.is_empty() && !text.trim().is_empty() {
        chunks.push(text.trim().to_string());
    }
    chunks
}

/// Encode mono f32 samples in [-1, 1] to 16-bit PCM WAV bytes.
pub fn encode_wav(samples: &[f32], sample_rate: u32) -> Vec<u8> {
    let data_len = samples.len() * 2;
    let mut out = Vec::with_capacity(44 + data_len);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&((36 + data_len) as u32).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&(sample_rate * 2).to_le_bytes());
    out.extend_from_slice(&2u16.to_le_bytes());
    out.extend_from_slice(&16u16.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&(data_len as u32).to_le_bytes());
    for &s in samples {
        let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
        out.extend_from_slice(&v.to_le_bytes());
    }
    out
}

/// Decode 16-bit PCM WAV bytes (mono or stereo) into mono f32 samples + sample rate.
pub fn decode_wav(bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
    if bytes.len() < 44 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("not a RIFF/WAVE file".to_string());
    }
    let mut pos = 12;
    let mut sample_rate = 0u32;
    let mut channels = 0u16;
    let mut bits = 0u16;
    let mut data: Option<&[u8]> = None;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        let body_start = pos + 8;
        let body_end = body_start.saturating_add(size).min(bytes.len());
        match id {
            b"fmt " if size >= 16 => {
                let fmt = u16::from_le_bytes([bytes[body_start], bytes[body_start + 1]]);
                if fmt != 1 {
                    return Err(format!("unsupported WAV format tag {fmt} (need PCM)"));
                }
                channels = u16::from_le_bytes([bytes[body_start + 2], bytes[body_start + 3]]);
                sample_rate = u32::from_le_bytes([
                    bytes[body_start + 4],
                    bytes[body_start + 5],
                    bytes[body_start + 6],
                    bytes[body_start + 7],
                ]);
                bits = u16::from_le_bytes([bytes[body_start + 14], bytes[body_start + 15]]);
            }
            b"data" => {
                data = Some(&bytes[body_start..body_end]);
                break;
            }
            _ => {}
        }
        pos = body_end + (size & 1);
    }
    let data = data.ok_or_else(|| "WAV missing data chunk".to_string())?;
    if bits != 16 || channels == 0 {
        return Err(format!("unsupported WAV: bits={bits}, channels={channels}"));
    }
    let step = (channels as usize) * 2;
    let mut samples = Vec::with_capacity(data.len() / step);
    for frame in data.chunks_exact(step) {
        let mut sum = 0.0f32;
        for ch in 0..channels as usize {
            let v = i16::from_le_bytes([frame[ch * 2], frame[ch * 2 + 1]]);
            sum += v as f32 / 32768.0;
        }
        samples.push(sum / channels as f32);
    }
    Ok((samples, sample_rate))
}

/// Linear-interpolation resample to target rate (used only for reference/ASR mono audio).
pub fn resample_linear(samples: &[f32], src_sr: u32, dst_sr: u32) -> Vec<f32> {
    if src_sr == dst_sr || samples.is_empty() {
        return samples.to_vec();
    }
    let ratio = dst_sr as f64 / src_sr as f64;
    let out_len = ((samples.len() as f64) * ratio).round() as usize;
    let step = src_sr as f64 / dst_sr as f64;
    let mut out = Vec::with_capacity(out_len);
    for i in 0..out_len {
        let pos = i as f64 * step;
        let idx = pos.floor() as usize;
        let frac = (pos - idx as f64) as f32;
        let a = samples.get(idx).copied().unwrap_or(0.0);
        let b = samples.get(idx + 1).copied().unwrap_or(a);
        out.push(a + (b - a) * frac);
    }
    out
}

// ────────────────────────────────────────────────────────────────────────────
// Engines (lazy, cached, low-priority)
// ────────────────────────────────────────────────────────────────────────────

#[cfg(target_os = "linux")]
fn lower_current_thread_priority() {
    // Colibri-style zero-interference: nice 19 for the inference thread only.
    let nice = VoiceConfig::runtime().ffi.nice_level;
    unsafe {
        libc::setpriority(libc::PRIO_PROCESS, 0, nice);
    }
}

#[cfg(not(target_os = "linux"))]
fn lower_current_thread_priority() {}

fn default_threads() -> i32 {
    let cfg = &VoiceConfig::runtime();
    let def = cfg.ffi.default_threads;
    let max = cfg.ffi.max_threads;
    std::env::var(&cfg.paths.threads_env)
        .ok()
        .and_then(|v| v.parse::<i32>().ok())
        .filter(|v| (1..=max).contains(v))
        .unwrap_or(def)
}

fn cstring(s: &str) -> Result<CString, String> {
    CString::new(s).map_err(|_| "string contains interior NUL".to_string())
}

fn cpath(p: &Path) -> Result<CString, String> {
    cstring(&p.to_string_lossy())
}

pub struct TtsEngine {
    api: Arc<SherpaApi>,
    ptr: *const OfflineTts,
    pub sample_rate: u32,
    pub num_speakers: i32,
}

// SAFETY: OfflineTts handle is only accessed behind a Mutex.
unsafe impl Send for TtsEngine {}
unsafe impl Sync for TtsEngine {}

impl Drop for TtsEngine {
    fn drop(&mut self) {
        unsafe { (self.api.destroy_tts)(self.ptr) };
    }
}

impl TtsEngine {
    pub fn create_kokoro(dir: &Path) -> Result<Self, String> {
        let api = api()?;
        let vc = VoiceConfig::runtime();
        let kcfg = &vc.kokoro;
        let model = cpath(&dir.join(&kcfg.model_file))?;
        let voices = cpath(&dir.join(&kcfg.voices_file))?;
        let tokens = cpath(&dir.join(&kcfg.tokens_file))?;
        let data_dir = cpath(&dir.join(&kcfg.data_dir))?;
        let dict_dir = cpath(&dir.join(&kcfg.dict_dir))?;
        let lexicons: Vec<String> = kcfg
            .lexicons
            .iter()
            .map(|f| dir.join(f).to_string_lossy().to_string())
            .collect();
        let lexicon = cstring(&lexicons.join(","))?;
        let lang = cstring(&kcfg.lang)?;
        let provider = cstring("cpu")?;
        let rule_fsts = {
            let fst = dir.join(&kcfg.rule_fst);
            if fst.is_file() {
                cpath(&fst)?
            } else {
                CString::default()
            }
        };
        let mut cfg: OfflineTtsConfig = unsafe { std::mem::zeroed() };
        cfg.max_num_sentences = vc.ffi.max_num_sentences;
        cfg.silence_scale = vc.ffi.silence_scale;
        cfg.rule_fsts = rule_fsts.as_ptr();
        cfg.model.num_threads = default_threads();
        cfg.model.provider = provider.as_ptr();
        cfg.model.kokoro.model = model.as_ptr();
        cfg.model.kokoro.voices = voices.as_ptr();
        cfg.model.kokoro.tokens = tokens.as_ptr();
        cfg.model.kokoro.data_dir = data_dir.as_ptr();
        cfg.model.kokoro.dict_dir = dict_dir.as_ptr();
        cfg.model.kokoro.lexicon = lexicon.as_ptr();
        cfg.model.kokoro.lang = lang.as_ptr();
        cfg.model.kokoro.length_scale = kcfg.length_scale;
        let ptr = unsafe { (api.create_tts)(&cfg) };
        if ptr.is_null() {
            return Err(format!("SherpaOnnxCreateOfflineTts(kokoro) 返回 NULL: {}", dir.display()));
        }
        let sample_rate = unsafe { (api.tts_sample_rate)(ptr) } as u32;
        let num_speakers = unsafe { (api.tts_num_speakers)(ptr) };
        Ok(Self {
            api,
            ptr,
            sample_rate,
            num_speakers,
        })
    }

    pub fn create_zipvoice(dir: &Path) -> Result<Self, String> {
        let api = api()?;
        let vc = VoiceConfig::runtime();
        let zcfg = &vc.zipvoice;
        let tokens = cpath(&dir.join(&zcfg.tokens_file))?;
        let encoder = cpath(&dir.join(&zcfg.encoder_file))?;
        let decoder = cpath(&dir.join(&zcfg.decoder_file))?;
        let vocoder = cpath(&dir.join(&zcfg.vocoder_file))?;
        let data_dir = cpath(&dir.join(&zcfg.data_dir))?;
        let lexicon = {
            let p = dir.join(&zcfg.lexicon_file);
            if p.is_file() {
                cpath(&p)?
            } else {
                CString::default()
            }
        };
        let provider = cstring("cpu")?;
        let mut cfg: OfflineTtsConfig = unsafe { std::mem::zeroed() };
        cfg.max_num_sentences = vc.ffi.max_num_sentences;
        cfg.silence_scale = vc.ffi.silence_scale;
        cfg.rule_fsts = std::ptr::null();
        cfg.model.num_threads = default_threads();
        cfg.model.provider = provider.as_ptr();
        cfg.model.zipvoice.tokens = tokens.as_ptr();
        cfg.model.zipvoice.encoder = encoder.as_ptr();
        cfg.model.zipvoice.decoder = decoder.as_ptr();
        cfg.model.zipvoice.vocoder = vocoder.as_ptr();
        cfg.model.zipvoice.data_dir = data_dir.as_ptr();
        cfg.model.zipvoice.lexicon = lexicon.as_ptr();
        cfg.model.zipvoice.feat_scale = zcfg.feat_scale;
        cfg.model.zipvoice.t_shift = zcfg.t_shift;
        cfg.model.zipvoice.target_rms = zcfg.target_rms;
        cfg.model.zipvoice.guidance_scale = zcfg.guidance_scale;
        let ptr = unsafe { (api.create_tts)(&cfg) };
        if ptr.is_null() {
            return Err(format!(
                "SherpaOnnxCreateOfflineTts(zipvoice) 返回 NULL: {}",
                dir.display()
            ));
        }
        let sample_rate = unsafe { (api.tts_sample_rate)(ptr) } as u32;
        let num_speakers = unsafe { (api.tts_num_speakers)(ptr) };
        Ok(Self {
            api,
            ptr,
            sample_rate,
            num_speakers,
        })
    }

    /// Generate with Kokoro (or generic) using `sid` + `speed`.
    pub fn generate_simple(&self, text: &str, sid: i32, speed: f32) -> Result<(Vec<f32>, u32), String> {
        let vc = VoiceConfig::runtime();
        let text_c = cstring(text)?;
        let mut gen: GenerationConfig = unsafe { std::mem::zeroed() };
        gen.silence_scale = vc.ffi.silence_scale;
        gen.speed = speed.clamp(vc.tts.min_speed, vc.tts.max_speed);
        gen.sid = sid;
        let audio = unsafe {
            (self.api.tts_generate)(
                self.ptr,
                text_c.as_ptr(),
                &gen,
                None,
                std::ptr::null_mut(),
            )
        };
        if audio.is_null() {
            return Err("TTS 生成失败（返回空音频）".to_string());
        }
        let (samples, sr) = unsafe {
            let ga = &*audio;
            let slice = if ga.samples.is_null() || ga.n <= 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(ga.samples, ga.n as usize).to_vec()
            };
            (slice, ga.sample_rate as u32)
        };
        unsafe { (self.api.destroy_generated_audio)(audio) };
        if samples.is_empty() {
            return Err("TTS 生成了空音频".to_string());
        }
        Ok((samples, sr))
    }

    /// Zero-shot clone with ZipVoice: `reference_text` + 16k mono `reference_audio`.
    pub fn generate_zip(&self, input: &ZipGenInput<'_>) -> Result<(Vec<f32>, u32), String> {
        let vc = VoiceConfig::runtime();
        let text_c = cstring(input.text)?;
        let ref_text_c = cstring(input.reference_text)?;
        let mut gen: GenerationConfig = unsafe { std::mem::zeroed() };
        gen.silence_scale = vc.ffi.silence_scale;
        gen.speed = input.speed.clamp(vc.tts.min_speed, vc.tts.max_speed);
        gen.sid = 0;
        gen.reference_audio = input.reference_audio.as_ptr();
        gen.reference_audio_len = input.reference_audio.len() as i32;
        gen.reference_sample_rate = input.reference_sr as i32;
        gen.reference_text = ref_text_c.as_ptr();
        gen.num_steps = input.num_steps.clamp(2, 16);
        let audio = unsafe {
            (self.api.tts_generate)(
                self.ptr,
                text_c.as_ptr(),
                &gen,
                None,
                std::ptr::null_mut(),
            )
        };
        if audio.is_null() {
            return Err("ZipVoice 生成失败（返回空音频）".to_string());
        }
        let (samples, sr) = unsafe {
            let ga = &*audio;
            let slice = if ga.samples.is_null() || ga.n <= 0 {
                Vec::new()
            } else {
                std::slice::from_raw_parts(ga.samples, ga.n as usize).to_vec()
            };
            (slice, ga.sample_rate as u32)
        };
        unsafe { (self.api.destroy_generated_audio)(audio) };
        if samples.is_empty() {
            return Err("ZipVoice 生成了空音频".to_string());
        }
        Ok((samples, sr))
    }

}

/// Input bundle for ZipVoice zero-shot generation (encapsulates 6 logical args).
pub struct ZipGenInput<'a> {
    pub text: &'a str,
    pub reference_text: &'a str,
    pub reference_audio: &'a [f32],
    pub reference_sr: u32,
    pub speed: f32,
    pub num_steps: i32,
}

/// Raw SenseVoice result (text, language, emotion, event) without tuple blur.
#[derive(Debug, Clone, Default)]
pub struct AsrRawResult {
    pub text: String,
    pub language: String,
    pub emotion: String,
    pub event: String,
}

pub struct AsrEngine {
    api: Arc<SherpaApi>,
    ptr: *const OfflineRecognizer,
}

unsafe impl Send for AsrEngine {}
unsafe impl Sync for AsrEngine {}

impl Drop for AsrEngine {
    fn drop(&mut self) {
        unsafe { (self.api.destroy_recognizer)(self.ptr) };
    }
}

impl AsrEngine {
    pub fn create_sensevoice(dir: &Path, language: &str) -> Result<Self, String> {
        let api = api()?;
        let vc = VoiceConfig::runtime();
        let scfg = &vc.sensevoice;
        let model = cpath(&dir.join(&scfg.model_file))?;
        let tokens = cpath(&dir.join(&scfg.tokens_file))?;
        let lang = cstring(language)?;
        let provider = cstring("cpu")?;
        let decoding = cstring(&scfg.decoding_method)?;
        let mut cfg: OfflineRecognizerConfig = unsafe { std::mem::zeroed() };
        cfg.feat_config.sample_rate = scfg.sample_rate;
        cfg.feat_config.feature_dim = scfg.feature_dim;
        cfg.model_config.tokens = tokens.as_ptr();
        cfg.model_config.num_threads = default_threads();
        cfg.model_config.provider = provider.as_ptr();
        cfg.model_config.sense_voice.model = model.as_ptr();
        cfg.model_config.sense_voice.language = lang.as_ptr();
        cfg.model_config.sense_voice.use_itn = scfg.use_itn;
        cfg.decoding_method = decoding.as_ptr();
        let ptr = unsafe { (api.create_recognizer)(&cfg) };
        if ptr.is_null() {
            return Err(format!(
                "SherpaOnnxCreateOfflineRecognizer(sensevoice) 返回 NULL: {}",
                dir.display()
            ));
        }
        Ok(Self { api, ptr })
    }

    /// Transcribe 16k mono f32 samples into structured text/lang/emotion/event.
    pub fn transcribe_16k(&self, samples: &[f32]) -> Result<AsrRawResult, String> {
        let stream = unsafe { (self.api.create_stream)(self.ptr) };
        if stream.is_null() {
            return Err("SherpaOnnxCreateOfflineStream 返回 NULL".to_string());
        }
        unsafe {
            (self.api.accept_waveform)(stream, 16000, samples.as_ptr(), samples.len() as i32);
            (self.api.decode_stream)(self.ptr, stream);
            let res = (self.api.get_result)(stream);
            if res.is_null() {
                (self.api.destroy_stream)(stream);
                return Err("ASR 解码无结果".to_string());
            }
            let read = |p: *const c_char| -> String {
                if p.is_null() {
                    String::new()
                } else {
                    CStr::from_ptr(p).to_string_lossy().trim().to_string()
                }
            };
            let out = AsrRawResult {
                text: read((*res).text),
                language: read((*res).lang),
                emotion: read((*res).emotion),
                event: read((*res).event),
            };
            (self.api.destroy_result)(res);
            (self.api.destroy_stream)(stream);
            Ok(out)
        }
    }
}

type EngineSlot<T> = OnceLock<Mutex<Option<Arc<T>>>>;

fn get_or_create<T>(
    slot: &EngineSlot<T>,
    mut create: impl FnMut() -> Result<T, String>,
) -> Result<Arc<T>, String> {
    let cell = slot.get_or_init(|| Mutex::new(None));
    let mut guard = cell
        .lock()
        .map_err(|_| "engine mutex poisoned".to_string())?;
    if let Some(engine) = guard.as_ref() {
        return Ok(Arc::clone(engine));
    }
    let engine = Arc::new(create()?);
    *guard = Some(Arc::clone(&engine));
    Ok(engine)
}

pub fn kokoro_engine(dir: &Path) -> Result<Arc<TtsEngine>, String> {
    static SLOT: EngineSlot<TtsEngine> = OnceLock::new();
    get_or_create(&SLOT, || {
        lower_current_thread_priority();
        TtsEngine::create_kokoro(dir)
    })
}

pub fn zipvoice_engine(dir: &Path) -> Result<Arc<TtsEngine>, String> {
    static SLOT: EngineSlot<TtsEngine> = OnceLock::new();
    get_or_create(&SLOT, || {
        lower_current_thread_priority();
        TtsEngine::create_zipvoice(dir)
    })
}

pub fn sensevoice_engine(dir: &Path, language: &str) -> Result<Arc<AsrEngine>, String> {
    // One cached recognizer per language hint (zh / auto / yue / en / ja / ko).
    // Keeping the default "zh" handle avoids rebuilding on the common path.
    static SLOTS: OnceLock<Mutex<std::collections::HashMap<String, Arc<AsrEngine>>>> =
        OnceLock::new();
    let lang = match language.trim().to_ascii_lowercase().as_str() {
        "auto" => "auto",
        "yue" | "cantonese" => "yue",
        "en" | "english" => "en",
        "ja" | "jp" | "japanese" => "ja",
        "ko" | "kr" | "korean" => "ko",
        _ => "zh",
    };
    let map_cell = SLOTS.get_or_init(|| Mutex::new(std::collections::HashMap::new()));
    if let Ok(map) = map_cell.lock() {
        if let Some(engine) = map.get(lang) {
            return Ok(Arc::clone(engine));
        }
    }
    lower_current_thread_priority();
    let engine = Arc::new(AsrEngine::create_sensevoice(dir, lang)?);
    let mut map = map_cell
        .lock()
        .map_err(|_| "asr engine cache poisoned".to_string())?;
    map.insert(lang.to_string(), Arc::clone(&engine));
    Ok(engine)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abi_layout_matches_sherpa_onnx_2_0_1_on_64bit() {
        #[cfg(target_pointer_width = "64")]
        {
            assert_eq!(std::mem::size_of::<OfflineTtsConfig>(), 456);
            assert_eq!(std::mem::size_of::<OfflineTtsModelConfig>(), 424);
            assert_eq!(std::mem::size_of::<OfflineTtsKokoroModelConfig>(), 64);
            assert_eq!(std::mem::size_of::<OfflineTtsZipvoiceModelConfig>(), 64);
            assert_eq!(std::mem::size_of::<GenerationConfig>(), 104);
            assert_eq!(std::mem::size_of::<GeneratedAudio>(), 16);
            assert_eq!(std::mem::size_of::<OfflineRecognizerConfig>(), 624);
            assert_eq!(std::mem::size_of::<OfflineModelConfig>(), 504);
            assert_eq!(std::mem::size_of::<OfflineRecognizerResult>(), 128);
            assert_eq!(
                std::mem::offset_of!(OfflineTtsConfig, max_num_sentences),
                432
            );
            assert_eq!(std::mem::offset_of!(OfflineTtsModelConfig, kokoro), 128);
            assert_eq!(std::mem::offset_of!(OfflineTtsModelConfig, zipvoice), 240);
            assert_eq!(std::mem::offset_of!(OfflineModelConfig, sense_voice), 152);
            assert_eq!(
                std::mem::offset_of!(OfflineRecognizerConfig, model_config),
                8
            );
        }
    }

    #[test]
    fn wav_roundtrip() {
        let samples = vec![0.0f32, 0.5, -0.5, 1.0, -1.0];
        let bytes = encode_wav(&samples, 24000);
        let (decoded, sr) = decode_wav(&bytes).expect("decode wav");
        assert_eq!(sr, 24000);
        assert_eq!(decoded.len(), samples.len());
        for (a, b) in samples.iter().zip(decoded.iter()) {
            assert!((a - b).abs() < 0.001);
        }
    }

    #[test]
    fn resample_preserves_duration() {
        let samples = vec![0.25f32; 24000];
        let out = resample_linear(&samples, 24000, 16000);
        assert_eq!(out.len(), 16000);
    }
}
