// i18n 模組：多語系翻譯支援
// 支援語言：zh-Hant (繁體中文)、zh-Hans (簡體中文)、en (English)

use once_cell::sync::Lazy;
use serde::Deserialize;
use std::collections::HashMap;
use std::sync::RwLock;

#[derive(Debug, Deserialize, Clone)]
pub struct Translations {
    pub app: AppTranslations,
    pub toolbar: ToolbarTranslations,
    pub transcript: TranscriptTranslations,
    pub update: UpdateTranslations,
    pub tts: TtsTranslations,
    pub playback: PlaybackTranslations,
    pub eula: EulaTranslations,
    pub settings: SettingsTranslations,
    pub recording: RecordingTranslations,
    pub model: ModelTranslations,
    pub wav: WavTranslations,
    pub tts_engine: TtsEngineTranslations,
    pub fonts: FontsTranslations,
    pub common: CommonTranslations,
    pub summary: SummaryTranslations,
}

#[derive(Debug, Deserialize, Clone)]
pub struct AppTranslations {
    pub title: String,
    pub window_title: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ToolbarTranslations {
    pub language: String,
    pub start_recording: String,
    pub stop_recording: String,
    pub status_standby: String,
    pub status_listening: String,
    pub status_stopping: String,
    pub status_stopped: String,
    pub status_loading_model: String,
    pub status_error_prefix: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct TranscriptTranslations {
    pub heading: String,
    pub save_button: String,
    pub import_button: String,
    pub clear_button: String,
    pub font_label: String,
    pub font_default: String,
    pub font_size_label: String,
    pub font_size_decrease: String,
    pub font_size_increase: String,
    pub simplified_to_traditional: String,
    pub traditional_to_simplified: String,
    pub speak_from_here: String,
    pub live_label: String,
    pub export_txt: String,
    pub export_srt: String,
    pub export_vtt: String,
    pub import_txt: String,
    pub import_srt: String,
    pub import_vtt: String,
    pub export_title_prefix: String,
    pub export_lang_label: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct UpdateTranslations {
    pub badge: String,
    pub confirm: String,
    pub downloading: String,
    pub failed: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct TtsTranslations {
    pub heading: String,
    pub stop_button: String,
    pub speak_selection: String,
    pub speak_all: String,
    pub voice_label: String,
    pub voice_default: String,
    pub export_voiceover: String,
    pub export_voiceover_title: String,
    pub export_voiceover_filter: String,
    pub generating_voiceover: String,
    pub voiceover_exported: String,
    pub voiceover_export_failed: String,
    pub voiceover_exported_msg: String,
    pub voiceover_exported_title: String,
    pub edge_tts_available: String,
    pub edge_tts_unavailable: String,
    pub edge_tts_generating: String,
    pub rate_title: String,
    pub rate_percent: String,
    pub rate_decrease: String,
    pub rate_increase: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct PlaybackTranslations {
    pub heading: String,
    pub play_from_here: String,
    pub play_button: String,
    pub pause_button: String,
    pub stop_button: String,
    pub time_format: String,
    pub recording_label: String,
    pub no_output_device: String,
    pub play_failed: String,
    pub not_loaded: String,
    pub import_audio: String,
    pub loaded: String,
    pub load_failed: String,
    pub clear_imported: String,
    pub cleared_imported: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct EulaTranslations {
    pub title: String,
    pub disagree_button: String,
    pub agree_button: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct SettingsTranslations {
    pub saved: String,
    pub save_failed: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct RecordingTranslations {
    pub saved_status: String,
    pub load_failed: String,
    pub directory_failed: String,
    pub create_failed: String,
    pub write_header_failed: String,
    pub write_failed: String,
    pub rewrite_header_failed: String,
    pub finish_failed: String,
    pub no_input_device: String,
    pub unsupported_format: String,
    pub stream_failed: String,
    pub play_stream_failed: String,
    pub stream_error: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct ModelTranslations {
    pub load_failed: String,
    pub read_failed: String,
    pub decompress_failed: String,
    pub tinypar_load_failed: String,
    pub create_session_failed: String,
    pub push_failed: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct WavTranslations {
    pub invalid_file: String,
    pub missing_data: String,
    pub open_failed: String,
    pub read_failed: String,
    pub unsupported_format: String,
    pub speaker_format: String,
    pub build_stream_failed: String,
    pub playback_stream_error: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct TtsEngineTranslations {
    pub com_init_failed: String,
    pub create_voice_failed: String,
    pub enumerate_voices_failed: String,
    pub get_voice_interface_failed: String,
    pub unnamed_voice: String,
    pub set_voice_failed: String,
    pub voice_not_found: String,
    pub create_file_stream_failed: String,
    pub create_audio_format_failed: String,
    pub set_audio_format_failed: String,
    pub set_stream_format_failed: String,
    pub open_output_failed: String,
    pub cast_stream_failed: String,
    pub get_synthesis_interface_failed: String,
    pub set_output_stream_failed: String,
    pub speak_failed: String,
    pub close_stream_failed: String,
    pub export_thread_panic: String,
    pub speak_error: String,
    pub speak_failed_msg: String,
    pub worker_error: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct FontsTranslations {
    pub no_cjk_font: String,
    pub read_font_failed: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct CommonTranslations {
    pub ok: String,
    pub cancel: String,
    pub yes: String,
    pub no: String,
    pub save: String,
    pub load: String,
    pub export: String,
    pub import: String,
    pub import_: String,
    pub imported: String,
    pub delete: String,
    pub clear: String,
    pub copy: String,
    pub copy_all: String,
    pub paste: String,
    pub select_all: String,
    pub undo: String,
    pub redo: String,
    pub speak_selection: String,
    pub stats_chars: String,
    pub stats_words: String,
}

#[derive(Debug, Deserialize, Clone)]
pub struct SummaryTranslations {
    pub heading: String,
    pub provider_label: String,
    pub provider_ollama: String,
    pub provider_openai: String,
    pub base_url_label: String,
    pub api_key_label: String,
    pub model_label: String,
    pub refresh_models: String,
    pub temperature_label: String,
    pub max_tokens_label: String,
    pub summarize_button: String,
    pub summarize_zh: String,
    pub summarize_en: String,
    pub summarizing: String,
    pub summarize_done: String,
    pub summarize_failed: String,
    pub summary_title: String,
    pub copy_summary: String,
    pub export_summary: String,
    pub speak_summary: String,
    pub stop_speak_summary: String,
    pub summary_font_label: String,
    pub summary_font_size_label: String,
    pub summary_export_dialog_title: String,
    pub summary_export_filter: String,
    pub convert_to_traditional: String,
    pub convert_to_simplified: String,
}

static TRANSLATIONS: Lazy<RwLock<HashMap<String, Translations>>> = Lazy::new(|| {
    let mut map = HashMap::new();
    map.insert("zh-Hant".to_string(), load_translations(include_str!("./i18n/locales/zh-Hant.json")));
    map.insert("zh-Hans".to_string(), load_translations(include_str!("./i18n/locales/zh-Hans.json")));
    map.insert("en".to_string(), load_translations(include_str!("./i18n/locales/en.json")));
    RwLock::new(map)
});

static CURRENT_LANG: Lazy<RwLock<String>> = Lazy::new(|| RwLock::new("zh-Hant".to_string()));

fn load_translations(json: &str) -> Translations {
    serde_json::from_str(json).expect("Failed to parse translation JSON")
}

pub fn set_language(lang: &str) {
    if let Ok(mut current) = CURRENT_LANG.write() {
        *current = lang.to_string();
    }
}

pub fn current_language() -> String {
    CURRENT_LANG.read().map(|l| l.clone()).unwrap_or_else(|_| "zh-Hant".to_string())
}

pub fn t(key: &str) -> String {
    let lang = current_language();
    let translations = TRANSLATIONS.read().unwrap();
    let trans = translations.get(&lang).or_else(|| translations.get("zh-Hant")).unwrap();
    lookup(trans, key).unwrap_or_else(|| key.to_string())
}

fn lookup(trans: &Translations, key: &str) -> Option<String> {
    let parts: Vec<&str> = key.split('.').collect();
    if parts.len() != 2 {
        return None;
    }
    let category = parts[0];
    let field = parts[1];

    match category {
        "app" => match field {
            "title" => Some(trans.app.title.clone()),
            "window_title" => Some(trans.app.window_title.clone()),
            _ => None,
        },
        "toolbar" => match field {
            "language" => Some(trans.toolbar.language.clone()),
            "start_recording" => Some(trans.toolbar.start_recording.clone()),
            "stop_recording" => Some(trans.toolbar.stop_recording.clone()),
            "status_standby" => Some(trans.toolbar.status_standby.clone()),
            "status_listening" => Some(trans.toolbar.status_listening.clone()),
            "status_stopping" => Some(trans.toolbar.status_stopping.clone()),
            "status_stopped" => Some(trans.toolbar.status_stopped.clone()),
            "status_loading_model" => Some(trans.toolbar.status_loading_model.clone()),
            "status_error_prefix" => Some(trans.toolbar.status_error_prefix.clone()),
            _ => None,
        },
        "transcript" => match field {
            "heading" => Some(trans.transcript.heading.clone()),
            "save_button" => Some(trans.transcript.save_button.clone()),
            "clear_button" => Some(trans.transcript.clear_button.clone()),
            "font_label" => Some(trans.transcript.font_label.clone()),
            "font_default" => Some(trans.transcript.font_default.clone()),
            "font_size_label" => Some(trans.transcript.font_size_label.clone()),
            "font_size_decrease" => Some(trans.transcript.font_size_decrease.clone()),
            "font_size_increase" => Some(trans.transcript.font_size_increase.clone()),
            "simplified_to_traditional" => Some(trans.transcript.simplified_to_traditional.clone()),
            "traditional_to_simplified" => Some(trans.transcript.traditional_to_simplified.clone()),
            "speak_from_here" => Some(trans.transcript.speak_from_here.clone()),
            "live_label" => Some(trans.transcript.live_label.clone()),
            "export_txt" => Some(trans.transcript.export_txt.clone()),
            "export_srt" => Some(trans.transcript.export_srt.clone()),
            "export_vtt" => Some(trans.transcript.export_vtt.clone()),
            "import_button" => Some(trans.transcript.import_button.clone()),
            "import_txt" => Some(trans.transcript.import_txt.clone()),
            "import_srt" => Some(trans.transcript.import_srt.clone()),
            "import_vtt" => Some(trans.transcript.import_vtt.clone()),
            "export_title_prefix" => Some(trans.transcript.export_title_prefix.clone()),
            "export_lang_label" => Some(trans.transcript.export_lang_label.clone()),
            _ => None,
        },
        "update" => match field {
            "badge" => Some(trans.update.badge.clone()),
            "confirm" => Some(trans.update.confirm.clone()),
            "downloading" => Some(trans.update.downloading.clone()),
            "failed" => Some(trans.update.failed.clone()),
            _ => None,
        },
        "tts" => match field {
            "heading" => Some(trans.tts.heading.clone()),
            "stop_button" => Some(trans.tts.stop_button.clone()),
            "speak_selection" => Some(trans.tts.speak_selection.clone()),
            "speak_all" => Some(trans.tts.speak_all.clone()),
            "voice_label" => Some(trans.tts.voice_label.clone()),
            "voice_default" => Some(trans.tts.voice_default.clone()),
            "export_voiceover" => Some(trans.tts.export_voiceover.clone()),
            "export_voiceover_title" => Some(trans.tts.export_voiceover_title.clone()),
            "export_voiceover_filter" => Some(trans.tts.export_voiceover_filter.clone()),
            "generating_voiceover" => Some(trans.tts.generating_voiceover.clone()),
            "voiceover_exported" => Some(trans.tts.voiceover_exported.clone()),
            "voiceover_export_failed" => Some(trans.tts.voiceover_export_failed.clone()),
            "voiceover_exported_msg" => Some(trans.tts.voiceover_exported_msg.clone()),
            "voiceover_exported_title" => Some(trans.tts.voiceover_exported_title.clone()),
            "edge_tts_available" => Some(trans.tts.edge_tts_available.clone()),
            "edge_tts_unavailable" => Some(trans.tts.edge_tts_unavailable.clone()),
            "edge_tts_generating" => Some(trans.tts.edge_tts_generating.clone()),
            "rate_title" => Some(trans.tts.rate_title.clone()),
            "rate_percent" => Some(trans.tts.rate_percent.clone()),
            "rate_decrease" => Some(trans.tts.rate_decrease.clone()),
            "rate_increase" => Some(trans.tts.rate_increase.clone()),
            _ => None,
        },
        "playback" => match field {
            "heading" => Some(trans.playback.heading.clone()),
            "play_from_here" => Some(trans.playback.play_from_here.clone()),
            "play_button" => Some(trans.playback.play_button.clone()),
            "pause_button" => Some(trans.playback.pause_button.clone()),
            "stop_button" => Some(trans.playback.stop_button.clone()),
            "time_format" => Some(trans.playback.time_format.clone()),
            "recording_label" => Some(trans.playback.recording_label.clone()),
            "no_output_device" => Some(trans.playback.no_output_device.clone()),
            "play_failed" => Some(trans.playback.play_failed.clone()),
            "not_loaded" => Some(trans.playback.not_loaded.clone()),
            "import_audio" => Some(trans.playback.import_audio.clone()),
            "loaded" => Some(trans.playback.loaded.clone()),
            "load_failed" => Some(trans.playback.load_failed.clone()),
            "clear_imported" => Some(trans.playback.clear_imported.clone()),
            "cleared_imported" => Some(trans.playback.cleared_imported.clone()),
            _ => None,
        },
        "eula" => match field {
            "title" => Some(trans.eula.title.clone()),
            "disagree_button" => Some(trans.eula.disagree_button.clone()),
            "agree_button" => Some(trans.eula.agree_button.clone()),
            _ => None,
        },
        "settings" => match field {
            "saved" => Some(trans.settings.saved.clone()),
            "save_failed" => Some(trans.settings.save_failed.clone()),
            _ => None,
        },
        "recording" => match field {
            "saved_status" => Some(trans.recording.saved_status.clone()),
            "load_failed" => Some(trans.recording.load_failed.clone()),
            "directory_failed" => Some(trans.recording.directory_failed.clone()),
            "create_failed" => Some(trans.recording.create_failed.clone()),
            "write_header_failed" => Some(trans.recording.write_header_failed.clone()),
            "write_failed" => Some(trans.recording.write_failed.clone()),
            "rewrite_header_failed" => Some(trans.recording.rewrite_header_failed.clone()),
            "finish_failed" => Some(trans.recording.finish_failed.clone()),
            "no_input_device" => Some(trans.recording.no_input_device.clone()),
            "unsupported_format" => Some(trans.recording.unsupported_format.clone()),
            "stream_failed" => Some(trans.recording.stream_failed.clone()),
            "play_stream_failed" => Some(trans.recording.play_stream_failed.clone()),
            "stream_error" => Some(trans.recording.stream_error.clone()),
            _ => None,
        },
        "model" => match field {
            "load_failed" => Some(trans.model.load_failed.clone()),
            "read_failed" => Some(trans.model.read_failed.clone()),
            "decompress_failed" => Some(trans.model.decompress_failed.clone()),
            "tinypar_load_failed" => Some(trans.model.tinypar_load_failed.clone()),
            "create_session_failed" => Some(trans.model.create_session_failed.clone()),
            "push_failed" => Some(trans.model.push_failed.clone()),
            _ => None,
        },
        "wav" => match field {
            "invalid_file" => Some(trans.wav.invalid_file.clone()),
            "missing_data" => Some(trans.wav.missing_data.clone()),
            "open_failed" => Some(trans.wav.open_failed.clone()),
            "read_failed" => Some(trans.wav.read_failed.clone()),
            "unsupported_format" => Some(trans.wav.unsupported_format.clone()),
            "speaker_format" => Some(trans.wav.speaker_format.clone()),
            "build_stream_failed" => Some(trans.wav.build_stream_failed.clone()),
            "playback_stream_error" => Some(trans.wav.playback_stream_error.clone()),
            _ => None,
        },
        "tts_engine" => match field {
            "com_init_failed" => Some(trans.tts_engine.com_init_failed.clone()),
            "create_voice_failed" => Some(trans.tts_engine.create_voice_failed.clone()),
            "enumerate_voices_failed" => Some(trans.tts_engine.enumerate_voices_failed.clone()),
            "get_voice_interface_failed" => Some(trans.tts_engine.get_voice_interface_failed.clone()),
            "unnamed_voice" => Some(trans.tts_engine.unnamed_voice.clone()),
            "set_voice_failed" => Some(trans.tts_engine.set_voice_failed.clone()),
            "voice_not_found" => Some(trans.tts_engine.voice_not_found.clone()),
            "create_file_stream_failed" => Some(trans.tts_engine.create_file_stream_failed.clone()),
            "create_audio_format_failed" => Some(trans.tts_engine.create_audio_format_failed.clone()),
            "set_audio_format_failed" => Some(trans.tts_engine.set_audio_format_failed.clone()),
            "set_stream_format_failed" => Some(trans.tts_engine.set_stream_format_failed.clone()),
            "open_output_failed" => Some(trans.tts_engine.open_output_failed.clone()),
            "cast_stream_failed" => Some(trans.tts_engine.cast_stream_failed.clone()),
            "get_synthesis_interface_failed" => Some(trans.tts_engine.get_synthesis_interface_failed.clone()),
            "set_output_stream_failed" => Some(trans.tts_engine.set_output_stream_failed.clone()),
            "speak_failed" => Some(trans.tts_engine.speak_failed.clone()),
            "close_stream_failed" => Some(trans.tts_engine.close_stream_failed.clone()),
            "export_thread_panic" => Some(trans.tts_engine.export_thread_panic.clone()),
            "speak_error" => Some(trans.tts_engine.speak_error.clone()),
            "speak_failed_msg" => Some(trans.tts_engine.speak_failed_msg.clone()),
            "worker_error" => Some(trans.tts_engine.worker_error.clone()),
            _ => None,
        },
        "fonts" => match field {
            "no_cjk_font" => Some(trans.fonts.no_cjk_font.clone()),
            "read_font_failed" => Some(trans.fonts.read_font_failed.clone()),
            _ => None,
        },
        "common" => match field {
            "ok" => Some(trans.common.ok.clone()),
            "cancel" => Some(trans.common.cancel.clone()),
            "yes" => Some(trans.common.yes.clone()),
            "no" => Some(trans.common.no.clone()),
            "save" => Some(trans.common.save.clone()),
            "load" => Some(trans.common.load.clone()),
            "export" => Some(trans.common.export.clone()),
            "import" => Some(trans.common.import_.clone()),
            "imported" => Some(trans.common.imported.clone()),
            "delete" => Some(trans.common.delete.clone()),
            "clear" => Some(trans.common.clear.clone()),
            "copy" => Some(trans.common.copy.clone()),
            "copy_all" => Some(trans.common.copy_all.clone()),
            "paste" => Some(trans.common.paste.clone()),
            "select_all" => Some(trans.common.select_all.clone()),
            "undo" => Some(trans.common.undo.clone()),
            "redo" => Some(trans.common.redo.clone()),
            "speak_selection" => Some(trans.common.speak_selection.clone()),
            "stats_chars" => Some(trans.common.stats_chars.clone()),
            "stats_words" => Some(trans.common.stats_words.clone()),
            _ => None,
        },
        "summary" => match field {
            "heading" => Some(trans.summary.heading.clone()),
            "provider_label" => Some(trans.summary.provider_label.clone()),
            "provider_ollama" => Some(trans.summary.provider_ollama.clone()),
            "provider_openai" => Some(trans.summary.provider_openai.clone()),
            "base_url_label" => Some(trans.summary.base_url_label.clone()),
            "api_key_label" => Some(trans.summary.api_key_label.clone()),
            "model_label" => Some(trans.summary.model_label.clone()),
            "refresh_models" => Some(trans.summary.refresh_models.clone()),
            "temperature_label" => Some(trans.summary.temperature_label.clone()),
            "max_tokens_label" => Some(trans.summary.max_tokens_label.clone()),
            "summarize_button" => Some(trans.summary.summarize_button.clone()),
            "summarize_zh" => Some(trans.summary.summarize_zh.clone()),
            "summarize_en" => Some(trans.summary.summarize_en.clone()),
            "summarizing" => Some(trans.summary.summarizing.clone()),
            "summarize_done" => Some(trans.summary.summarize_done.clone()),
            "summarize_failed" => Some(trans.summary.summarize_failed.clone()),
            "summary_title" => Some(trans.summary.summary_title.clone()),
            "copy_summary" => Some(trans.summary.copy_summary.clone()),
            "export_summary" => Some(trans.summary.export_summary.clone()),
            "speak_summary" => Some(trans.summary.speak_summary.clone()),
            "stop_speak_summary" => Some(trans.summary.stop_speak_summary.clone()),
            "summary_font_label" => Some(trans.summary.summary_font_label.clone()),
            "summary_font_size_label" => Some(trans.summary.summary_font_size_label.clone()),
            "summary_export_dialog_title" => Some(trans.summary.summary_export_dialog_title.clone()),
            "summary_export_filter" => Some(trans.summary.summary_export_filter.clone()),
            "convert_to_traditional" => Some(trans.summary.convert_to_traditional.clone()),
            "convert_to_simplified" => Some(trans.summary.convert_to_simplified.clone()),
            _ => None,
        },
        _ => None,
    }
}

#[macro_export]
macro_rules! t {
    ($key:expr) => {
        $crate::i18n::t($key)
    };
}

pub fn available_languages() -> Vec<(String, String)> {
    vec![
        ("zh-Hant".to_string(), "繁體中文".to_string()),
        ("zh-Hans".to_string(), "简体中文".to_string()),
        ("en".to_string(), "English".to_string()),
    ]
}