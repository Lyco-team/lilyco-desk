use crate::error::DeskError;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::OnceLock;
use utoipa::ToSchema;

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AppSection {
    pub default_locale: String,
    pub server_port: u16,
    pub max_clipboard_items: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct PetSection {
    pub default_name: String,
    pub xp_per_keystroke: u32,
    pub coins_per_keystroke: u32,
    pub xp_base_level: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AccelTarget {
    pub id: String,
    pub label: String,
    pub host: String,
    pub port: u16,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AccelSection {
    pub timeout_ms: u64,
    pub targets: Vec<AccelTarget>,
}

/// Root externalized TOML config (exception to Rule-of-4 field limit: root config mirror).
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct DeskConfig {
    pub app: AppSection,
    pub pet: PetSection,
    pub accel: AccelSection,
    pub i18n: BTreeMap<String, BTreeMap<String, String>>,
}

impl DeskConfig {
    pub fn load_from_path(path: &Path) -> Result<Self, DeskError> {
        let raw = std::fs::read_to_string(path).map_err(|e| DeskError::ConfigLoad {
            reason: format!("cannot read {}: {e}", path.display()),
        })?;
        toml::from_str(&raw).map_err(|e| DeskError::ConfigLoad {
            reason: format!("invalid TOML in {}: {e}", path.display()),
        })
    }

    pub fn load_default_embedded() -> Result<Self, DeskError> {
        let embedded = include_str!("../../../config/desk.toml");
        toml::from_str(embedded).map_err(|e| DeskError::ConfigLoad {
            reason: format!("invalid embedded desk.toml: {e}"),
        })
    }

    /// Load runtime config: `DESK_CONFIG` → cwd `config/desk.toml` → embedded fallback.
    pub fn load_runtime() -> Result<Self, DeskError> {
        if let Ok(custom) = std::env::var("DESK_CONFIG") {
            let trimmed = custom.trim();
            if !trimmed.is_empty() {
                return Self::load_from_path(Path::new(trimmed));
            }
        }
        let cwd_cfg = Path::new("config/desk.toml");
        if cwd_cfg.is_file() {
            return Self::load_from_path(cwd_cfg);
        }
        Self::load_default_embedded()
    }
}

// ────────────────────────────────────────────────────────────────────────────
// Voice stack externalized TOML (`config/voice.toml`)
// ────────────────────────────────────────────────────────────────────────────

// rule-of-4 例外：TOML 配置镜像（字段由 config/voice.toml 运维契约决定）
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct VoicePathsConfig {
    pub model_env: String,
    pub sensevoice_env: String,
    pub zonos3_env: String,
    pub tts_url_env: String,
    pub sherpa_lib_env: String,
    pub sherpa_lib_dir_env: String,
    pub threads_env: String,
    pub default_char_env: String,
    pub model_roots: Vec<String>,
    pub kokoro_subdir: String,
    pub zipvoice_subdirs: Vec<String>,
    pub sensevoice_roots: Vec<String>,
    pub zonos3_rel: String,
    pub zonos3_fallback_rel: String,
    pub default_tts_endpoint: String,
    pub lib_candidates: Vec<String>,
}

// rule-of-4 例外：TOML 配置镜像（FFI 调参阈值外置）
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct VoiceFfiConfig {
    pub lib_filename: String,
    pub default_threads: i32,
    pub max_threads: i32,
    pub nice_level: i32,
    pub max_num_sentences: i32,
    pub silence_scale: f32,
}

// rule-of-4 例外：TOML 配置镜像（TTS 业务阈值与展示文案）
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct VoiceTtsConfig {
    pub default_backend: String,
    pub default_voice: String,
    pub default_language: String,
    pub default_speed: f32,
    pub min_speed: f32,
    pub max_speed: f32,
    pub max_input_chars: usize,
    pub kokoro_chunk_chars: usize,
    pub kokoro_max_chars: usize,
    pub zipvoice_chunk_chars: usize,
    pub zipvoice_steps: i32,
    pub zipvoice_gap_ms: u32,
    pub architecture_note: String,
    pub norm_rules: Vec<String>,
}

// rule-of-4 例外：TOML 配置镜像（中文 TTS 文本规范化参数）
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct NormalizeConfig {
    pub filter_chars: String,
    pub symbol_replacements: BTreeMap<String, String>,
    pub long_number_digits: usize,
    pub sentence_endings: String,
    pub iso_date_len: usize,
    pub iso_date_tail_len: usize,
    pub iso_date_part_len: usize,
    pub short_time_max_len: usize,
    pub min_clip_seconds: f32,
}

// rule-of-4 例外：TOML 配置镜像（Kokoro 模型文件清单）
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct KokoroConfig {
    pub model_file: String,
    pub voices_file: String,
    pub tokens_file: String,
    pub data_dir: String,
    pub dict_dir: String,
    pub lexicons: Vec<String>,
    pub lang: String,
    pub length_scale: f32,
    pub rule_fst: String,
}

// rule-of-4 例外：TOML 配置镜像（ZipVoice 模型文件清单与推理超参）
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ZipvoiceConfig {
    pub tokens_file: String,
    pub encoder_file: String,
    pub decoder_file: String,
    pub vocoder_file: String,
    pub data_dir: String,
    pub lexicon_file: String,
    pub feat_scale: f32,
    pub t_shift: f32,
    pub target_rms: f32,
    pub guidance_scale: f32,
}

// rule-of-4 例外：TOML 配置镜像（SenseVoice ASR 参数）
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SensevoiceConfig {
    pub model_file: String,
    pub tokens_file: String,
    pub decoding_method: String,
    pub default_language: String,
    pub supported_languages: Vec<String>,
    pub sample_rate: i32,
    pub feature_dim: i32,
    pub use_itn: i32,
    pub model_label: String,
    pub engine_label: String,
    pub temp_dir: String,
}

// rule-of-4 例外：TOML 配置镜像（音色名 → sid 映射）
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct KokoroSidConfig {
    pub default_voice: String,
    pub default_sid: i32,
    pub max_sid: i32,
    pub map: BTreeMap<String, i32>,
}

// rule-of-4 例外：TOML 配置镜像（方舟语音学习参数与阈值）
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ArkVoiceConfig {
    pub url_template: String,
    pub langs: Vec<String>,
    pub default_lang: String,
    pub default_char_id: String,
    pub max_char_id_len: usize,
    pub discover_count: u32,
    pub limit_default: u32,
    pub limit_max: u32,
    pub min_clip_secs: f32,
    pub preferred_min_secs: f32,
    pub preferred_max_secs: f32,
    pub http_timeout_secs: u64,
    pub user_agent: String,
    pub source_note: String,
    pub lang_aliases: BTreeMap<String, Vec<String>>,
}

// rule-of-4 例外：TOML 配置镜像（ZONOS3 sidecar 兜底配置）
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct Zonos3Config {
    pub host: String,
    pub port: u16,
    pub server_bin_rel: String,
    pub model_rel: String,
    pub model_name: String,
    pub probe_timeout_ms: u64,
    pub http_timeout_secs: u64,
    pub probe_paths: Vec<String>,
}

// rule-of-4 例外：TOML 根配置镜像（聚合 voice.toml 各 section）
#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct VoiceConfig {
    pub paths: VoicePathsConfig,
    pub ffi: VoiceFfiConfig,
    pub tts: VoiceTtsConfig,
    pub normalize: NormalizeConfig,
    pub kokoro: KokoroConfig,
    pub zipvoice: ZipvoiceConfig,
    pub sensevoice: SensevoiceConfig,
    pub kokoro_sid: KokoroSidConfig,
    pub arknights_voice: ArkVoiceConfig,
    pub zonos3: Zonos3Config,
}

impl VoiceConfig {
    pub fn load_from_path(path: &Path) -> Result<Self, DeskError> {
        let raw = std::fs::read_to_string(path).map_err(|e| DeskError::ConfigLoad {
            reason: format!("cannot read {}: {e}", path.display()),
        })?;
        toml::from_str(&raw).map_err(|e| DeskError::ConfigLoad {
            reason: format!("invalid TOML in {}: {e}", path.display()),
        })
    }

    pub fn load_default_embedded() -> Result<Self, DeskError> {
        let embedded = include_str!("../../../config/voice.toml");
        toml::from_str(embedded).map_err(|e| DeskError::ConfigLoad {
            reason: format!("invalid embedded voice.toml: {e}"),
        })
    }

    /// Load runtime config (repo `config/voice.toml`, else embedded). Cached process-wide.
    pub fn runtime() -> &'static Self {
        static VOICE: OnceLock<VoiceConfig> = OnceLock::new();
        VOICE.get_or_init(|| {
            VoiceConfig::load_from_path(Path::new("config/voice.toml"))
                .or_else(|_| VoiceConfig::load_default_embedded())
                .unwrap_or_else(|_| {
                    // Embedded TOML is compile-time checked by tests; build minimal fallback
                    // only if that invariant is ever broken so production never panics.
                    let empty = include_str!("../../../config/voice.toml");
                    toml::from_str(empty).unwrap_or_else(|_| Self::missing_embedded_fallback())
                })
        })
    }

    fn missing_embedded_fallback() -> Self {
        let empty_map = BTreeMap::new();
        let s = |v: &str| v.to_string();
        Self {
            paths: VoicePathsConfig {
                model_env: s("LYLI_TTS_MODEL_DIR"),
                sensevoice_env: s("SENSEVOICE_MODEL_DIR"),
                zonos3_env: s("ZONOS3_GGML_DIR"),
                tts_url_env: s("TTS_API_URL"),
                sherpa_lib_env: s("SHERPA_ONNX_LIB"),
                sherpa_lib_dir_env: s("SHERPA_ONNX_LIB_DIR"),
                threads_env: s("SHERPA_NUM_THREADS"),
                default_char_env: s("LYLI_TTS_CHAR_ID"),
                model_roots: vec![s("local_models/tts")],
                kokoro_subdir: s("kokoro-multi-lang-v1_1"),
                zipvoice_subdirs: vec![s("sherpa-onnx-zipvoice-distill-int8-zh-en-emilia")],
                sensevoice_roots: vec![s("local_models/sensevoice-onnx")],
                zonos3_rel: s("~/work/ZONOS3-Mini/servers/ggml"),
                zonos3_fallback_rel: s("../ZONOS3-Mini/servers/ggml"),
                default_tts_endpoint: s("http://127.0.0.1:8001/v1/audio/speech"),
                lib_candidates: vec![s("local_models/sherpa-onnx/lib/libsherpa-onnx-c-api.so")],
            },
            ffi: VoiceFfiConfig {
                lib_filename: s("libsherpa-onnx-c-api.so"),
                default_threads: 4,
                max_threads: 16,
                nice_level: 19,
                max_num_sentences: 1,
                silence_scale: 0.2,
            },
            tts: VoiceTtsConfig {
                default_backend: s("auto"),
                default_voice: s("zf_002"),
                default_language: s("zh"),
                default_speed: 1.0,
                min_speed: 0.5,
                max_speed: 2.0,
                max_input_chars: 400,
                kokoro_chunk_chars: 80,
                kokoro_max_chars: 320,
                zipvoice_chunk_chars: 48,
                zipvoice_steps: 4,
                zipvoice_gap_ms: 180,
                architecture_note: s("Colibri local voice stack ({voices} Kokoro voices)"),
                norm_rules: Vec::new(),
            },
            normalize: NormalizeConfig {
                filter_chars: s("*`#>~"),
                symbol_replacements: BTreeMap::new(),
                long_number_digits: 8,
                sentence_endings: s("。！？!?；;\n"),
                iso_date_len: 4,
                iso_date_tail_len: 5,
                iso_date_part_len: 2,
                short_time_max_len: 2,
                min_clip_seconds: 0.4,
            },
            kokoro: KokoroConfig {
                model_file: s("model.onnx"),
                voices_file: s("voices.bin"),
                tokens_file: s("tokens.txt"),
                data_dir: s("espeak-ng-data"),
                dict_dir: s("dict"),
                lexicons: vec![s("lexicon-us-en.txt"), s("lexicon-zh.txt")],
                lang: s("zh"),
                length_scale: 1.0,
                rule_fst: s("number-zh.fst"),
            },
            zipvoice: ZipvoiceConfig {
                tokens_file: s("tokens.txt"),
                encoder_file: s("encoder.int8.onnx"),
                decoder_file: s("decoder.int8.onnx"),
                vocoder_file: s("vocos_24khz.onnx"),
                data_dir: s("espeak-ng-data"),
                lexicon_file: s("lexicon.txt"),
                feat_scale: 0.1,
                t_shift: 0.5,
                target_rms: 0.1,
                guidance_scale: 1.0,
            },
            sensevoice: SensevoiceConfig {
                model_file: s("model.int8.onnx"),
                tokens_file: s("tokens.txt"),
                decoding_method: s("greedy_search"),
                default_language: s("zh"),
                supported_languages: vec![s("zh")],
                sample_rate: 16000,
                feature_dim: 80,
                use_itn: 1,
                model_label: s("SenseVoiceSmall-int8 (sherpa-onnx)"),
                engine_label: s("SenseVoiceSmall-int8 (sherpa-onnx in-process)"),
                temp_dir: s("lilyco-desk-asr"),
            },
            kokoro_sid: KokoroSidConfig {
                default_voice: s("zf_002"),
                default_sid: 50,
                max_sid: 102,
                map: empty_map,
            },
            arknights_voice: ArkVoiceConfig {
                url_template: s(""),
                langs: vec![s("cn")],
                default_lang: s("cn"),
                default_char_id: s("char_002_amiya"),
                max_char_id_len: 64,
                discover_count: 30,
                limit_default: 8,
                limit_max: 24,
                min_clip_secs: 0.4,
                preferred_min_secs: 2.0,
                preferred_max_secs: 10.0,
                http_timeout_secs: 20,
                user_agent: s("LilycoDesk-VoiceLearn/1.0"),
                source_note: String::new(),
                lang_aliases: BTreeMap::new(),
            },
            zonos3: Zonos3Config {
                host: s("127.0.0.1"),
                port: 8001,
                server_bin_rel: s("build/zonos3-server"),
                model_rel: s("gguf/backbone-ptq.gguf"),
                model_name: s("zonos3-mini"),
                probe_timeout_ms: 600,
                http_timeout_secs: 25,
                probe_paths: vec![s("/health")],
            },
        }
    }
}
