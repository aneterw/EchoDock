// Windows 桌面版：EchoDock 會議記錄應用
// 純 Rust：eframe/egui 介面 + cpal 麥克風 + tinyasr 庫（本機端，不外送音訊）

// release 建置時隱藏主控台視窗（debug 保留以便看 log）
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

mod ai_summary;
mod edge_tts;
mod fonts;
mod i18n;
mod playback;
mod tts;
mod updater;
mod worker;

/// 背景匯出配音 WAV 執行緒回傳的事件
enum VoiceoverEvt {
    Progress(String),
    Done { path: String, summary: String },
    Error(String),
}

const TRANSCRIPT_FAMILY: &str = "transcript";

/// 錄音存檔資料夾：%APPDATA%\EchoDock\recordings
fn recordings_dir() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("EchoDock").join("recordings")
}

/// 使用者設定（字型、字級、朗讀語音、EULA 同意狀態、語言偏好、視窗大小、摘要對話框設定）
#[derive(Default)]
struct Settings {
    font_family: Option<String>,
    font_size: Option<f32>,
    voice_id: Option<String>,
    tts_rate_percent: Option<i32>,
    eula_accepted: bool,
    language: Option<String>,
    github_token: Option<String>,
    pub summary_settings: ai_summary::SummarySettings,
    window_width: Option<f32>,
    window_height: Option<f32>,
    summary_font_family: Option<String>,
    summary_font_size: Option<f32>,
}

fn settings_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("."));
    base.join("EchoDock").join("settings.json")
}

fn load_settings() -> Settings {
    load_settings_from(&settings_path())
}

fn load_settings_from(path: &std::path::Path) -> Settings {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Settings::default();
    };
    let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) else {
        return Settings::default();
    };
    Settings {
        font_family: v
            .get("font_family")
            .and_then(|x| x.as_str())
            .map(str::to_string),
        font_size: v.get("font_size").and_then(|x| x.as_f64()).map(|x| x as f32),
        voice_id: v
            .get("voice_id")
            .and_then(|x| x.as_str())
            .map(str::to_string),
        tts_rate_percent: v
            .get("tts_rate_percent")
            .and_then(|x| x.as_i64())
            .map(|x| x as i32),
        eula_accepted: v.get("eula_accepted").and_then(|x| x.as_bool()).unwrap_or(false),
        language: v
            .get("language")
            .and_then(|x| x.as_str())
            .map(str::to_string),
        github_token: None,
        summary_settings: v
            .get("summary_settings")
            .and_then(|x| serde_json::from_value(x.clone()).ok())
            .unwrap_or_default(),
        window_width: v.get("window_width").and_then(|x| x.as_f64()).map(|x| x as f32),
        window_height: v.get("window_height").and_then(|x| x.as_f64()).map(|x| x as f32),
        summary_font_family: v
            .get("summary_font_family")
            .and_then(|x| x.as_str())
            .map(str::to_string),
        summary_font_size: v
            .get("summary_font_size")
            .and_then(|x| x.as_f64())
            .map(|x| x as f32),
    }
}

fn write_settings(
    path: &std::path::Path,
    font_family: Option<String>,
    font_size: f32,
    voice_id: Option<String>,
    tts_rate_percent: Option<i32>,
    eula_accepted: bool,
    language: Option<String>,
    summary_settings: &ai_summary::SummarySettings,
    window_width: Option<f32>,
    window_height: Option<f32>,
    summary_font_family: Option<String>,
    summary_font_size: Option<f32>,
) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let existing_token = std::fs::read_to_string(path).ok().and_then(|text| {
        serde_json::from_str::<serde_json::Value>(&text)
            .ok()
            .and_then(|v| v.get("github_token").and_then(|t| t.as_str()).map(str::to_string))
    });
    let value = serde_json::json!({
        "font_family": font_family,
        "font_size": font_size,
        "voice_id": voice_id,
        "tts_rate_percent": tts_rate_percent,
        "eula_accepted": eula_accepted,
        "language": language,
        "github_token": existing_token,
        "summary_settings": serde_json::to_value(summary_settings).unwrap_or_default(),
        "window_width": window_width,
        "window_height": window_height,
        "summary_font_family": summary_font_family,
        "summary_font_size": summary_font_size,
    });
    std::fs::write(path, value.to_string())
}

/// 建立 egui 字型設定：
/// - Proportional / Monospace 掛上系統 CJK 後備字型
/// - 逐字稿專用字型家族（可選使用者透過 DirectWrite 字型清單選的字型）
fn apply_fonts(ctx: &egui::Context, selected: Option<&fonts::FontEntry>) {
    let fonts_dir = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("C:/Windows"))
        .join("Fonts");

    // 依序嘗試：微軟雅黑 → 黑體 → 細明體 → 正黑體 → 日文 → 韓文
    let candidates = [
        "msyh.ttc",
        "simhei.ttf",
        "simsun.ttc",
        "msjh.ttc",
        "meiryo.ttc",
        "msgothic.ttc",
    ];

    let mut defs = egui::FontDefinitions::default();
    let mut cjk_keys = Vec::new();
    for name in candidates {
        let path = fonts_dir.join(name);
        if let Ok(bytes) = std::fs::read(&path) {
            let key = format!("cjk-{name}");
            defs.font_data
                .insert(key.clone(), egui::FontData::from_owned(bytes));
            cjk_keys.push(key);
        }
    }
    if cjk_keys.is_empty() {
        eprintln!("找不到系統中文字型，介面文字可能無法顯示");
    }
    for family in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
        let list = defs.families.entry(family).or_default();
        list.extend(cjk_keys.iter().cloned());
    }

    // 逐字稿字型家族：使用者選的字型 → egui 預設（已含 CJK 後備）
    let default_prop = defs
        .families
        .get(&egui::FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let mut transcript_list: Vec<String> = Vec::new();
    if let Some(entry) = selected {
        match std::fs::read(&entry.path) {
            Ok(bytes) => {
                let mut data = egui::FontData::from_owned(bytes);
                data.index = entry.index;
                let key = "transcript-user".to_string();
                defs.font_data.insert(key.clone(), data);
                transcript_list.push(key);
            }
            Err(e) => eprintln!("讀取字型 {} 失敗：{e}", entry.path.display()),
        }
    }
    transcript_list.extend(default_prop);
    defs.families.insert(
        egui::FontFamily::Name(TRANSCRIPT_FAMILY.into()),
        transcript_list,
    );
    ctx.set_fonts(defs);
}

fn transcript_font(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name(TRANSCRIPT_FAMILY.into()))
}

/// UI 與音訊執行緒之間的命令
#[derive(Clone, Debug)]
enum Cmd {
    Start,
    Stop,
    SetLang(String),
    Quit,
}

/// 音訊執行緒回傳的事件
#[derive(Clone, Debug)]
enum Evt {
    /// 狀態訊息：若以 "i18n:" 開頭，視為翻譯鍵值
    Status(String),
    Partial(String),
    Commit {
        text: String,
        start: f32,
        end: f32,
        words: Vec<tinyasr::Word>,
    },
    Replace {
        start: f32,
        end: f32,
        text: String,
        words: Vec<tinyasr::Word>,
    },
    /// 錄音已存成 WAV
    AudioSaved(PathBuf),
    Error(String),
}

/// 一筆致詞，用於逐字稿顯示與匯出
#[derive(Clone, Debug)]
struct Caption {
    start: f32,
    end: f32,
    text: String,
}

struct App {
    cmd_tx: mpsc::Sender<Cmd>,
    evt_rx: mpsc::Receiver<Evt>,
    worker: Option<thread::JoinHandle<()>>,

    lang: String,
    sent_lang: String,
    /// (語言代碼, 顯示名稱)
    languages: Vec<(String, String)>,
    is_recording: bool,
    status: String,
    rec_started: Option<Instant>,

    captions: Vec<Caption>,
    /// 所有已定案單字（含時間），供字幕檔匯出使用
    words: Vec<tinyasr::Word>,
    partial: String,

    /// DirectWrite 列出的系統字型家族
    font_entries: Vec<fonts::FontEntry>,
    /// 目前選用的字型索引（None = 預設字型）
    font_choice: Option<usize>,
    /// 逐字稿字級
    font_size: f32,

    /// SAPI 可用語音（含 NaturalVoiceSAPIAdapter 的自然語音）
    voices: Vec<tts::VoiceInfo>,
    /// 目前選用的朗讀語音 id（None = 系統預設）
    voice_choice: Option<String>,
    /// 朗讀控制器
    tts: tts::Tts,
    /// 全文朗讀狀態
    reading: Option<ReadingState>,
    /// 逐字稿高亮字元範圍（朗讀句或播放中的段落）
    highlight: Option<(usize, usize)>,
    /// 下一個要自動捲動到的字元索引
    scroll_to_char: Option<usize>,
    /// 目前高亮的播放單字索引
    playback_word: Option<usize>,
    /// 錄音回放播放器
    player: playback::Player,
    /// 最近一次錄音檔路徑
    rec_path: Option<PathBuf>,
    /// 是否已同意使用條款（未同意前顯示 EULA 對話框）
    eula_accepted: bool,

    models_dir: PathBuf,
    scroll_bottom: bool,
    /// 逐字稿捲動位置（用於拖曳選取文字到視窗邊緣時自動捲動）
    scroll_offset: f32,

    /// 背景檢查新版本的結果通道
    update_tx: mpsc::Sender<Result<Option<updater::UpdateInfo>, String>>,
    update_rx: mpsc::Receiver<Result<Option<updater::UpdateInfo>, String>>,
    /// 可用的新版本資訊
    update_info: Option<updater::UpdateInfo>,
    /// 是否顯示升級確認對話框
    confirm_update: bool,
    /// 使用者已取消本次升級提示
    update_dismissed: bool,
    /// 升級下載狀態訊息
    update_status: Option<String>,
    /// 語音配音匯出完成提示
    voiceover_export_done: Option<String>,
    /// 語音配音匯出對話框顯示的路徑
    voiceover_export_path: Option<String>,
    /// 語音配音匯出對話框是否開啟
    voiceover_export_dialog_open: bool,
    /// 語音配音對話框是否應關閉（由按鈕點擊設定）
    voiceover_export_should_close: bool,
    /// 背景匯出配音 WAV 的結果通道（Some 表示匯出中）
    voiceover_rx: Option<mpsc::Receiver<VoiceoverEvt>>,
    /// 目前逐字稿是否來自匯入的字幕/文字檔（true 時匯出配音直接保留原始每條 cue 的時間軸）
    has_imported_cues: bool,
    /// 朗讀語速調整（-20~+20%）
    tts_rate_percent: Option<i32>,
    /// AI 摘要設定
    summary_settings: ai_summary::SummarySettings,
    /// 背景摘要執行緒回傳的結果
    summary_rx: Option<std::sync::mpsc::Receiver<Result<String, String>>>,
    /// 模型列表刷新結果
    model_list_rx: Option<std::sync::mpsc::Receiver<Result<Vec<String>, String>>>,
    /// 是否正在產生摘要
    summarizing: bool,
    /// 摘要結果顯示對話框
    summary_dialog_open: bool,
    summary_result: Option<String>,
    /// 摘要對話框字型
    summary_font_family: Option<String>,
    /// 摘要對話框字級
    summary_font_size: Option<f32>,
    /// 視窗寬度/高度（用於記憶大小）
    window_width: Option<f32>,
    window_height: Option<f32>,
    /// 可用模型列表（用於下拉選單）
    available_models: Vec<String>,
    /// 目前選擇的模型索引
    selected_model_idx: Option<usize>,
    /// 摘要匯出對話框
    summary_export_dialog_open: bool,
    /// 摘要朗讀狀態
    summary_tts_playing: bool,
    /// 摘要朗讀專用狀態（不干擾主逐字稿區域的 reading/highlight）
    summary_reading: Option<ReadingState>,
}

/// 全文朗讀狀態：逐句送進 TTS，每唸完一句就往下一句
struct ReadingState {
    sentences: Vec<(usize, usize)>,
    current: usize,
    last_completed: u64,
}

/// 取得指定字元範圍的文字
fn slice_chars(text: &str, start: usize, end: usize) -> Option<String> {
    let chars: Vec<char> = text.chars().collect();
    let start = start.min(chars.len());
    let end = end.min(chars.len());
    if start >= end {
        return None;
    }
    Some(chars[start..end].iter().collect())
}

/// 把字元索引轉成位元組索引（用於切分 LayoutJob）
fn char_to_byte(text: &str, char_idx: usize) -> usize {
    text.char_indices()
        .nth(char_idx)
        .map(|(b, _)| b)
        .unwrap_or(text.len())
}

fn append_word_len(cur: &mut usize, ends_nl: &mut bool, w: &tinyasr::Word) {
    if w.text == "\n" || w.text == "\n\n" {
        if *cur > 0 && !*ends_nl {
            *cur += 1;
            *ends_nl = true;
        }
    } else {
        if *cur > 0 && !*ends_nl && !w.join {
            *cur += 1;
        }
        *cur += w.text.chars().count();
        *ends_nl = w.text.ends_with('\n');
    }
}

/// 計算每個有時間資訊的單字在整份逐字稿中的字元範圍
fn word_char_spans(captions: &[Caption], words: &[tinyasr::Word]) -> Vec<(usize, usize, f32, f32)> {
    let mut out = Vec::with_capacity(words.len());
    let mut char_off = 0usize;
    let mut wi = 0usize;
    for c in captions {
        let cap_len = c.text.chars().count();
        let cap_begin = char_off;
        let mut group_len = 0usize;
        let mut ends_nl = false;
        let mut used = 0usize;
        while wi + used < words.len() {
            let mut next_len = group_len;
            let mut next_nl = ends_nl;
            append_word_len(&mut next_len, &mut next_nl, &words[wi + used]);
            if next_len > cap_len {
                break;
            }
            group_len = next_len;
            ends_nl = next_nl;
            used += 1;
            if group_len == cap_len {
                break;
            }
        }
        if used > 0 {
            let scale = if group_len > 0 && group_len != cap_len {
                cap_len as f32 / group_len as f32
            } else {
                1.0
            };
            let mut cur = 0usize;
            let mut nl = false;
            for k in 0..used {
                let w = &words[wi + k];
                let w_start = cur;
                let lead_space = cur > 0 && !nl && !w.join;
                append_word_len(&mut cur, &mut nl, w);
                if w.text == "\n" || w.text == "\n\n" {
                    continue;
                }
                let a = cap_begin
                    + ((w_start.saturating_add(usize::from(lead_space)) as f32 * scale).round()
                        as usize)
                        .min(cap_len);
                let b = cap_begin + ((cur as f32 * scale).round() as usize).min(cap_len);
                if b > a {
                    out.push((a, b, w.start, w.end));
                }
            }
        }
        char_off = cap_begin + cap_len + 1;
        wi += used;
    }
    out
}

/// 將文字逐字元切成帶時間的 Word（匯入逐字稿沒有詞級時間時使用）
fn timed_char_words(text: &str, start: f32, end: f32) -> Vec<tinyasr::Word> {
    let chars: Vec<char> = text.chars().collect();
    let n = chars.len().max(1);
    let dur = (end - start).max(0.0);
    let mut out = Vec::with_capacity(n);
    let mut i = 0usize;
    while i < n {
        if chars[i] == '\n' {
            let mut j = i;
            while j < n && chars[j] == '\n' {
                j += 1;
            }
            let s = start + dur * i as f32 / n as f32;
            let e = start + dur * j as f32 / n as f32;
            let tok: String = chars[i..j].iter().collect();
            out.push(tinyasr::Word {
                text: if j - i >= 2 { "\n\n".to_string() } else { tok },
                start: s,
                end: e,
                join: true,
            });
            i = j;
        } else {
            let s = start + dur * i as f32 / n as f32;
            let e = start + dur * (i + 1) as f32 / n as f32;
            out.push(tinyasr::Word {
                text: chars[i].to_string(),
                start: s,
                end: e,
                join: true,
            });
            i += 1;
        }
    }
    out
}

/// 將逐字稿切成句子（字元範圍），用於全文朗讀與高亮
fn split_sentences(text: &str) -> Vec<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    let is_end = |c: char| matches!(c, '。' | '！' | '？' | '!' | '?' | '.' | '\n');
    while i < chars.len() {
        if is_end(chars[i]) {
            // 把句尾的引號、括號一起納入本句
            let mut end = i + 1;
            while end < chars.len()
                && matches!(
                    chars[end],
                    '"' | '\'' | '”' | '’' | ')' | '）' | '」' | '』' | ']' | '】'
                )
            {
                end += 1;
            }
            let mut s = start;
            while s < end && chars[s].is_whitespace() {
                s += 1;
            }
            let mut e = end;
            while e > s && chars[e - 1].is_whitespace() {
                e -= 1;
            }
            if s < e {
                out.push((s, e));
            }
            start = end;
            i = end;
        } else {
            i += 1;
        }
    }
    if start < chars.len() {
        let mut s = start;
        while s < chars.len() && chars[s].is_whitespace() {
            s += 1;
        }
        let mut e = chars.len();
        while e > s && chars[e - 1].is_whitespace() {
            e -= 1;
        }
        if s < e {
            out.push((s, e));
        }
    }
    // 太長的句子再依逗號或長度切段，避免一次朗讀過久
    const MAX_CHARS: usize = 120;
    let mut refined = Vec::new();
    for (s, e) in out {
        let mut cur = s;
        while e - cur > MAX_CHARS {
            let mut cut = cur + MAX_CHARS;
            for j in (cur + MAX_CHARS / 2..cur + MAX_CHARS).rev() {
                if matches!(chars[j], '，' | ',' | '、' | '；' | ';' | '：' | ':') {
                    cut = j + 1;
                    break;
                }
            }
            refined.push((cur, cut));
            cur = cut;
            while cur < e && chars[cur].is_whitespace() {
                cur += 1;
            }
        }
        if cur < e {
            refined.push((cur, e));
        }
    }
    refined
}

fn format_time(secs: f32) -> String {
    let total = secs.max(0.0) as u64;
    format!("{:02}:{:02}", total / 60, total % 60)
}

/// 清理文字：移除時間戳、特殊符號、多餘空白
pub fn clean_text_for_tts(text: &str) -> String {
    let mut cleaned = text.to_string();

    // 移除 [start->end] 時間戳格式
    cleaned = regex::Regex::new(r"\[\s*[\d.]+->[\d.]+\]\s*")
        .unwrap()
        .replace_all(&cleaned, "")
        .to_string();

    // 移除 SRT/VTT 時間戳行 (00:00:00,000 --> 00:00:00,000)
    cleaned = regex::Regex::new(r"(?m)^\s*\d{2}:\d{2}:\d{2}[,.]\d{3}\s*-->\s*\d{2}:\d{2}:\d{2}[,.]\d{3}\s*$")
        .unwrap()
        .replace_all(&cleaned, "")
        .to_string();

    // 移除 SRT 序號行 (純數字行)
    cleaned = regex::Regex::new(r"(?m)^\s*\d+\s*$")
        .unwrap()
        .replace_all(&cleaned, "")
        .to_string();

    // 移除 WEBVTT 標頭
    cleaned = cleaned.replace("WEBVTT", "");

    // 移除 HTML/SSML 標籤
    cleaned = regex::Regex::new(r"<[^>]+>")
        .unwrap()
        .replace_all(&cleaned, "")
        .to_string();

    // 移除多餘空白行，合併多餘空白
    cleaned = regex::Regex::new(r"\n\s*\n")
        .unwrap()
        .replace_all(&cleaned, "\n")
        .to_string();
    cleaned = regex::Regex::new(r"[ \t]+")
        .unwrap()
        .replace_all(&cleaned, " ")
        .to_string();

    cleaned.trim().to_string()
}

/// 清理 Markdown 語法符號，讓摘要以純文字方式顯示，避免 #、|、* 等符號雜亂
pub fn clean_markdown_for_display(text: &str) -> String {
    let mut cleaned = text.to_string();

    // 移除程式碼塊標記 ``` 或 ~~~
    cleaned = regex::Regex::new(r"(?m)^\s*{3,}[`~].*$")
        .unwrap()
        .replace_all(&cleaned, "")
        .to_string();

    // 移除標題標記 #, ##, ###...
    cleaned = regex::Regex::new(r"(?m)^\s*#{1,6}\s+")
        .unwrap()
        .replace_all(&cleaned, "")
        .to_string();

    // 移除區塊引用 >
    cleaned = regex::Regex::new(r"(?m)^\s*>\s+")
        .unwrap()
        .replace_all(&cleaned, "")
        .to_string();

    // 移除強調標記 **, *, __, _
    cleaned = cleaned.replace("**", "");
    cleaned = cleaned.replace("*", "");
    cleaned = cleaned.replace("__", "");
    cleaned = cleaned.replace("_", "");

    // 移除表格分隔線 |---|---|
    cleaned = regex::Regex::new(r"(?m)^\s*\|?\s*:?-{3,}:?\s*(\|:?-{3,}:?\s*)+\|?\s*$")
        .unwrap()
        .replace_all(&cleaned, "")
        .to_string();

    // 移除表格欄位分隔 |
    cleaned = cleaned.replace("|", "");

    // 移除連結標記 [text](url) -> text
    cleaned = regex::Regex::new(r"\[([^\]]*)\]\([^)]*\)")
        .unwrap()
        .replace_all(&cleaned, "$1")
        .to_string();

    // 移除 HTML 標籤 <...>
    cleaned = regex::Regex::new(r"<[^>]*>")
        .unwrap()
        .replace_all(&cleaned, "")
        .to_string();

    // 移除列表標記 -, *, + 開頭
    cleaned = regex::Regex::new(r"(?m)^\s*[-*+]\s+")
        .unwrap()
        .replace_all(&cleaned, "")
        .to_string();

    // 移除有序列表 1. 2. 開頭
    cleaned = regex::Regex::new(r"(?m)^\s*\d+\.\s+")
        .unwrap()
        .replace_all(&cleaned, "")
        .to_string();

    // 合併多餘空白行，保留段落間隔
    cleaned = regex::Regex::new(r"\n\s*\n")
        .unwrap()
        .replace_all(&cleaned, "\n\n")
        .to_string();

    // 合併行內多餘空白
    cleaned = regex::Regex::new(r"[ \t]+")
        .unwrap()
        .replace_all(&cleaned, " ")
        .to_string();

    cleaned.trim_end().to_string()
}

/// 將文字分段，每段不超過 max_chars 字元，盡量在句號處斷開
pub fn split_text_into_chunks(text: &str, max_chars: usize) -> Vec<String> {
    if text.chars().count() <= max_chars {
        return vec![text.to_string()];
    }

    let mut chunks = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut start = 0usize;

    while start < chars.len() {
        let end = (start + max_chars).min(chars.len());
        let mut chunk_end = end;

        if end < chars.len() {
            // 向前找最近的斷句符號
            for i in (start..end).rev() {
                if matches!(chars[i], '。' | '？' | '！' | '!' | '?' | '.' | '\n' | '；' | ';') {
                    chunk_end = i + 1;
                    break;
                }
            }
        }

        let chunk: String = chars[start..chunk_end].iter().collect();
        chunks.push(chunk);
        start = chunk_end;
    }

    chunks
}

/// 從 TextEdit 的游標範圍取出選取的文字（egui 的索引是字元數）
fn selected_text(text: &str, range: egui::text::CursorRange) -> Option<String> {
    let a = range
        .primary
        .ccursor
        .index
        .min(range.secondary.ccursor.index);
    let b = range
        .primary
        .ccursor
        .index
        .max(range.secondary.ccursor.index);
    if a == b {
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let b = b.min(chars.len());
    if a >= b {
        return None;
    }
    Some(chars[a..b].iter().collect())
}

impl App {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        let settings = load_settings();
        // 字型：egui 預設字型不含 CJK，需載入 Windows 系統中文字型
        let font_entries = fonts::enumerate_system_fonts();
        let font_choice = settings.font_family.as_deref().and_then(|name| {
            font_entries
                .iter()
                .position(|f| f.family.eq_ignore_ascii_case(name))
        });
        apply_fonts(&cc.egui_ctx, font_choice.and_then(|i| font_entries.get(i)));
        let font_size = settings
            .font_size
            .map(|s| s.clamp(10.0, 48.0))
            .unwrap_or(18.0);
        let voices = tts::enumerate_voices();
        let voice_choice = settings
            .voice_id
            .filter(|id| voices.iter().any(|v| &v.id == id));

        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (evt_tx, evt_rx) = mpsc::channel();
        let (update_tx, update_rx) = mpsc::channel();

        // 模型資料夾：執行檔同層的 models/
        let models_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."))
            .join("models");

        let languages = i18n::available_languages();
        let saved_lang = settings.language.unwrap_or_else(|| "zh-Hant".to_string());
        i18n::set_language(&saved_lang);

        let mut app = Self {
            cmd_tx,
            evt_rx,
            worker: None,
            lang: saved_lang.clone(),
            sent_lang: saved_lang,
            languages,
            is_recording: false,
            status: i18n::t("toolbar.status_standby"),
            rec_started: None,
            captions: Vec::new(),
            words: Vec::new(),
            partial: String::new(),
            font_entries,
            font_choice,
            font_size,
            voices,
            voice_choice,
            tts_rate_percent: settings.tts_rate_percent,
            summary_settings: settings.summary_settings.clone(),
            tts: tts::Tts::spawn(),
            reading: None,
            highlight: None,
            scroll_to_char: None,
            playback_word: None,
            player: playback::Player::new(),
            rec_path: None,
            eula_accepted: settings.eula_accepted,
            models_dir,
            scroll_bottom: false,
            scroll_offset: 0.0,
            update_tx: update_tx.clone(),
            update_rx,
            update_info: None,
            confirm_update: false,
            update_dismissed: false,
            update_status: None,
            voiceover_export_done: None,
            voiceover_export_path: None,
            voiceover_export_dialog_open: false,
            voiceover_export_should_close: false,
            voiceover_rx: None,
            has_imported_cues: false,
            summary_rx: None,
            model_list_rx: None,
            summarizing: false,
            summary_dialog_open: false,
            summary_result: None,
            summary_font_family: settings.summary_font_family.clone(),
            summary_font_size: settings.summary_font_size,
            window_width: settings.window_width,
            window_height: settings.window_height,
            available_models: Vec::new(),
            selected_model_idx: None,
            summary_export_dialog_open: false,
            summary_tts_playing: false,
            summary_reading: None,
        };

        // 啟動音訊 + ASR 工作者執行緒
        let handle = worker::start_worker(cmd_rx, evt_tx, app.models_dir.clone());
        app.worker = Some(handle);

        thread::spawn(move || {
            let _ = update_tx.send(updater::check_latest());
        });

        app
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if !self.eula_accepted {
            self.show_eula(ctx);
            return;
        }
        while let Ok(res) = self.update_rx.try_recv() {
            match res {
                Ok(Some(info)) => {
                    if !self.update_dismissed {
                        self.update_info = Some(info);
                    }
                }
                Ok(None) => {
                    if self.update_status.is_some() {
                        self.save_settings();
                        self.tts.shutdown();
                        let _ = self.cmd_tx.send(Cmd::Quit);
                        std::process::exit(0);
                    }
                }
                Err(e) => {
                    if self.update_status.is_some() {
                        self.update_status = Some(format!("{} {}", i18n::t("update.failed"), e));
                    } else {
                        eprintln!("版本檢查失敗：{e}");
                    }
                }
            }
        }
        // 排空配音 WAV 背景匯出進度與結果
        let mut voiceover_finished = false;
        if let Some(rx) = &self.voiceover_rx {
            while let Ok(evt) = rx.try_recv() {
                match evt {
                    VoiceoverEvt::Progress(msg) => {
                        self.status = msg;
                    }
                    VoiceoverEvt::Done { path, summary } => {
                        self.status = format!(
                            "{} {} ({})",
                            i18n::t("tts.voiceover_exported"),
                            path,
                            summary
                        );
                        self.voiceover_export_done = Some(path);
                        voiceover_finished = true;
                    }
                    VoiceoverEvt::Error(err) => {
                        self.status = format!("{} {}", i18n::t("tts.voiceover_export_failed"), err);
                        voiceover_finished = true;
                    }
                }
            }
        }
        if voiceover_finished {
            self.voiceover_rx = None;
        }
        // 排空 AI 摘要結果
        if let Some(rx) = &self.summary_rx {
            while let Ok(res) = rx.try_recv() {
                self.summarizing = false;
                match res {
                    Ok(summary) => {
                        self.summary_result = Some(summary.clone());
                        self.summary_dialog_open = true;
                    }
                    Err(e) => {
                        eprintln!("[DEBUG] Summary error: {}", e);
                        self.status = format!("{} {}", i18n::t("summary.summarize_failed"), e);
                    }
                }
            }
        }
        if self.summarizing {
            self.status = i18n::t("summary.summarizing").to_string();
        }
        // 處理模型列表刷新結果
        if let Some(rx) = &self.model_list_rx {
            while let Ok(res) = rx.try_recv() {
                match res {
                    Ok(models) => {
                        self.available_models = models;
                        // 如果當前選的模型不在列表中，清空選擇
                        if !self.available_models.contains(&self.summary_settings.model) {
                            self.summary_settings.model.clear();
                        }
                    }
                    Err(e) => {
                        self.status = format!("{} {}", i18n::t("summary.summarize_failed"), e);
                    }
                }
            }
        }
        // 排空所有 ASR 事件
        while let Ok(evt) = self.evt_rx.try_recv() {
            match evt {
                Evt::Status(s) => {
                    if s.starts_with("i18n:") {
                        self.status = i18n::t(&s[5..]);
                    } else {
                        self.status = s;
                    }
                }
                Evt::Partial(s) => {
                    self.partial = s;
                    if !self.partial.is_empty() {
                        self.scroll_bottom = true;
                    }
                }
                Evt::Commit { text, start, end, words } => {
                    self.has_imported_cues = false;
                    self.captions.push(Caption { start, end, text });
                    self.words.extend(words);
                    self.scroll_bottom = true;
                }
                Evt::Replace { start, end, text, words } => {
                    // tinypar 全文重新排版：取代所有已定案內容
                    self.has_imported_cues = false;
                    self.captions.clear();
                    self.captions.push(Caption { start, end, text });
                    self.words = words;
                    self.scroll_bottom = true;
                    ctx.data_mut(|d| {
                        d.insert_temp(egui::Id::new("last_selection"), String::new());
                        d.insert_temp(egui::Id::new("last_selection_range"), (0usize, 0usize));
                    });
                }
                Evt::AudioSaved(path) => {
                    match self.player.load(&path) {
                        Ok(()) => {
                            self.status = format!("{} {}", i18n::t("recording.saved_status"), path.display());
                        }
                        Err(e) => self.status = format!("{} {}", i18n::t("recording.load_failed"), e),
                    }
                    self.rec_path = Some(path);
                }
                Evt::Error(s) => {
                    self.status = format!("{} {}", i18n::t("toolbar.status_error_prefix"), s);
                    self.is_recording = false;
                }
            }
        }
        if let Some(e) = self.tts.take_error() {
            if e.starts_with("i18n:") {
                let parts: Vec<&str> = e[5..].splitn(2, ' ').collect();
                let key = parts[0];
                let detail = parts.get(1).map(|s| format!(" {}", s)).unwrap_or_default();
                self.status = format!("{}{}", i18n::t(key), detail);
            } else {
                self.status = format!("{} {}", i18n::t("tts_engine.speak_error"), e);
            }
            self.reading = None;
            self.highlight = None;
        }

        // 全文朗讀：每唸完一句就往下一句
        let full_text = self.transcript_text();
        if let Some(state) = &mut self.reading {
            let completed = self.tts.completed_count();
            if completed > state.last_completed {
                state.last_completed = completed;
                state.current += 1;
                if state.current < state.sentences.len() {
                    let (a, b) = state.sentences[state.current];
                    if let Some(s) = slice_chars(&full_text, a, b) {
                        self.tts.speak(&s, self.voice_choice.as_deref(), self.tts_rate_percent.unwrap_or(0));
                        self.highlight = Some((a, b));
                        self.scroll_to_char = Some(a);
                    }
                } else {
                    self.reading = None;
                    self.highlight = None;
                }
            }
        }

        // 摘要朗讀：使用獨立的 summary_reading 狀態，不干擾主逐字稿區域
        if let Some(state) = &mut self.summary_reading {
            let completed = self.tts.completed_count();
            if completed > state.last_completed {
                state.last_completed = completed;
                state.current += 1;
                if state.current < state.sentences.len() {
                    let (a, b) = state.sentences[state.current];
                    // 唸之前先清洗 MD 符號，避免朗讀到 #、|、* 等雜訊
                    let full = self.summary_result.as_deref().unwrap_or("");
                    if let Some(s) = slice_chars(full, a, b) {
                        let clean = clean_markdown_for_display(&s);
                        if !clean.trim().is_empty() {
                            self.tts.speak(&clean, self.voice_choice.as_deref(), self.tts_rate_percent.unwrap_or(0));
                        } else {
                            // 這段清洗後為空，跳過
                            state.current += 1;
                        }
                    }
                } else {
                    self.summary_reading = None;
                    self.summary_tts_playing = false;
                }
            }
        }
        // 錄音回放：依播放位置逐字高亮
        if self.reading.is_none() {
            if self.player.is_playing() {
                let pos = self.player.position_secs();
                let spans = word_char_spans(&self.captions, &self.words);
                let mut found = spans
                    .iter()
                    .enumerate()
                    .find(|(_, (_, _, s, e))| pos >= *s && pos <= (*e).max(*s + 0.05));
                if found.is_none() {
                    found = spans
                        .iter()
                        .enumerate()
                        .rev()
                        .find(|(_, (_, _, s, _))| *s <= pos);
                }
                if let Some((i, (a, b, _, _))) = found {
                    if self.playback_word != Some(i) {
                        self.playback_word = Some(i);
                        self.highlight = Some((*a, *b));
                        self.scroll_to_char = Some(*a);
                    }
                }
            } else if self.playback_word.take().is_some() {
                self.highlight = None;
            }
        }

        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading(i18n::t("app.title"));
                ui.separator();
                ui.label(i18n::t("toolbar.language"));
                let lang_label = self
                    .languages
                    .iter()
                    .find(|(code, _)| code == &self.lang)
                    .map(|(_, label)| label.clone())
                    .unwrap_or_else(|| self.lang.clone());
                egui::ComboBox::from_id_salt("lang")
                    .selected_text(lang_label)
                    .show_ui(ui, |ui| {
                        for (code, label) in &self.languages {
                            ui.selectable_value(&mut self.lang, code.clone(), label);
                        }
                    });
                if self.lang != self.sent_lang {
                    self.sent_lang = self.lang.clone();
                    i18n::set_language(&self.lang);
                    let _ = self.cmd_tx.send(Cmd::SetLang(self.lang.clone()));
                }
                ui.separator();
                let btn = if self.is_recording {
                    egui::Button::new(i18n::t("toolbar.stop_recording")).fill(egui::Color32::from_rgb(200, 60, 60))
                } else {
                    egui::Button::new(i18n::t("toolbar.start_recording")).fill(egui::Color32::from_rgb(60, 140, 60))
                };
                if ui.add(btn).clicked() {
                    if self.is_recording {
                        let _ = self.cmd_tx.send(Cmd::Stop);
                        self.is_recording = false;
                        self.status = i18n::t("toolbar.status_stopping");
                    } else {
                        self.partial.clear();
                        self.rec_started = Some(Instant::now());
                        let _ = self.cmd_tx.send(Cmd::Start);
                        self.is_recording = true;
                        self.status = i18n::t("toolbar.status_listening");
                    }
                }
                ui.separator();
                ui.label(&self.status);
                ui.separator();
                // 顯示字符/單字統計
                let total_chars: usize = self.words.iter().map(|w| w.text.chars().count()).sum();
                let total_words: usize = self.words.iter().filter(|w| !w.text.chars().all(|c| c.is_whitespace()) && w.text != "\n" && w.text != "\n\n").count();
                ui.label(format!("{} {} 字 / {} {}", i18n::t("common.stats_chars"), total_chars, total_words, i18n::t("common.stats_words")));
            });
        });

        let mut upgrade_clicked = false;
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading(i18n::t("transcript.heading"));
                ui.label(
                    egui::RichText::new(format!("v{}", updater::CURRENT_VERSION))
                        .small()
                        .weak(),
                );
                if let Some(info) = &self.update_info {
                    let text = i18n::t("update.badge").replace("{}", &info.version);
                    let badge = egui::Button::new(
                        egui::RichText::new(text)
                            .small()
                            .color(egui::Color32::from_rgb(120, 200, 255)),
                    );
                    if ui.add(badge).clicked() {
                        upgrade_clicked = true;
                    }
                }
                if let Some(status) = &self.update_status {
                    ui.label(egui::RichText::new(status).small().weak());
                }
            });
            ui.horizontal_wrapped(|ui| {
                if ui.button(i18n::t("transcript.save_button")).clicked() {
                    self.export_transcript();
                }
                if ui.button(i18n::t("transcript.import_button")).clicked() {
                    self.import_transcript();
                }
                if ui.button(i18n::t("transcript.clear_button")).clicked() {
                    self.has_imported_cues = false;
                    self.captions.clear();
                    self.words.clear();
                    self.partial.clear();
                    ui.data_mut(|d| {
                        d.insert_temp(egui::Id::new("last_selection"), String::new());
                        d.insert_temp(egui::Id::new("last_selection_range"), (0usize, 0usize));
                    });
                }
                ui.separator();
                ui.label(i18n::t("transcript.font_label"));
                let current_font = self
                    .font_choice
                    .and_then(|i| self.font_entries.get(i))
                    .map(|f| f.family.clone())
                    .unwrap_or_else(|| i18n::t("transcript.font_default"));
                let mut choice = self.font_choice;
                egui::ComboBox::from_id_salt("font")
                    .selected_text(current_font)
                    .width(150.0)
                    .height(360.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut choice, None, i18n::t("transcript.font_default"));
                        for (i, f) in self.font_entries.iter().enumerate() {
                            ui.selectable_value(&mut choice, Some(i), &f.family);
                        }
                    });
                if choice != self.font_choice {
                    self.font_choice = choice;
                    apply_fonts(ctx, self.font_choice.and_then(|i| self.font_entries.get(i)));
                    self.save_settings();
                }
                ui.separator();
                ui.label(i18n::t("transcript.font_size_label"));
                let old_size = self.font_size;
                if ui.button(i18n::t("transcript.font_size_decrease")).clicked() {
                    self.font_size = (self.font_size - 2.0).max(10.0);
                }
                ui.label(format!("{:.0}", self.font_size));
                if ui.button(i18n::t("transcript.font_size_increase")).clicked() {
                    self.font_size = (self.font_size + 2.0).min(48.0);
                }
                if self.font_size != old_size {
                    self.save_settings();
                }
                ui.separator();
                if ui.button(i18n::t("transcript.simplified_to_traditional")).clicked() {
                    for c in &mut self.captions {
                        c.text = fonts::convert_chinese(&c.text, true);
                    }
                    for w in &mut self.words {
                        w.text = fonts::convert_chinese(&w.text, true);
                    }
                    self.partial = fonts::convert_chinese(&self.partial, true);
                    ui.data_mut(|d| {
                        d.insert_temp(egui::Id::new("last_selection"), String::new());
                        d.insert_temp(egui::Id::new("last_selection_range"), (0usize, 0usize));
                    });
                }
                if ui.button(i18n::t("transcript.traditional_to_simplified")).clicked() {
                    for c in &mut self.captions {
                        c.text = fonts::convert_chinese(&c.text, false);
                    }
                    for w in &mut self.words {
                        w.text = fonts::convert_chinese(&w.text, false);
                    }
                    self.partial = fonts::convert_chinese(&self.partial, false);
                    ui.data_mut(|d| {
                        d.insert_temp(egui::Id::new("last_selection"), String::new());
                        d.insert_temp(egui::Id::new("last_selection_range"), (0usize, 0usize));
                    });
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(i18n::t("tts.heading"));
                let sel_now = ui
                    .data(|d| d.get_temp::<String>(egui::Id::new("last_selection")))
                    .filter(|s| !s.is_empty());
                let has_text = !self.captions.is_empty();
                if self.tts.is_speaking() {
                    if ui.button(i18n::t("tts.stop_button")).clicked() {
                        self.tts.stop();
                        self.reading = None;
                        self.highlight = None;
                    }
                } else {
                    if ui
                        .add_enabled(sel_now.is_some(), egui::Button::new(i18n::t("tts.speak_selection")))
                        .clicked()
                    {
                        if let Some(s) = sel_now {
                            self.reading = None;
                            self.highlight = None;
                            self.tts.speak(&s, self.voice_choice.as_deref(), self.tts_rate_percent.unwrap_or(0));
                        }
                    }
                    if ui
                        .add_enabled(has_text, egui::Button::new(i18n::t("tts.speak_all")))
                        .clicked()
                    {
                        let text = self.transcript_text();
                        let sentences = split_sentences(&text);
                        if let Some(&(a, b)) = sentences.first() {
                            if let Some(s) = slice_chars(&text, a, b) {
                                let last_completed = self.tts.completed_count();
                                self.reading = Some(ReadingState {
                                    sentences,
                                    current: 0,
                                    last_completed,
                                });
                                self.highlight = Some((a, b));
                                self.scroll_to_char = Some(a);
                                self.tts.speak(&s, self.voice_choice.as_deref(), self.tts_rate_percent.unwrap_or(0));
                            }
                        }
                    }
                }
                let voice_name = self
                    .voice_choice
                    .as_ref()
                    .and_then(|id| self.voices.iter().find(|v| &v.id == id))
                    .map(|v| v.name.clone())
                    .unwrap_or_else(|| i18n::t("tts.voice_default"));
                let mut voice_choice = self.voice_choice.clone();
                egui::ComboBox::from_id_salt("tts_voice")
                    .selected_text(voice_name)
                    .width(260.0)
                    .height(360.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut voice_choice, None, i18n::t("tts.voice_default"));
                        for v in &self.voices {
                            ui.selectable_value(&mut voice_choice, Some(v.id.clone()), &v.name);
                        }
                    });
                if voice_choice != self.voice_choice {
                    self.voice_choice = voice_choice;
                    self.save_settings();
                }
                ui.separator();
                ui.label(i18n::t("tts.rate_title"));
                if ui
                    .button(i18n::t("tts.rate_decrease"))
                    .on_hover_text(i18n::t("tts.rate_percent"))
                    .clicked()
                {
                    self.tts_rate_percent = Some((self.tts_rate_percent.unwrap_or(0) - 5).clamp(-20, 20));
                    self.save_settings();
                }
                ui.label(format!("{}%", self.tts_rate_percent.unwrap_or(0)));
                if ui
                    .button(i18n::t("tts.rate_increase"))
                    .on_hover_text(i18n::t("tts.rate_percent"))
                    .clicked()
                {
                    self.tts_rate_percent = Some((self.tts_rate_percent.unwrap_or(0) + 5).clamp(-20, 20));
                    self.save_settings();
                }
                ui.separator();
                let exporting = self.voiceover_rx.is_some();
                if ui
                    .add_enabled(has_text && !exporting, egui::Button::new(i18n::t("tts.export_voiceover")))
                    .clicked()
                {
                    self.export_voiceover();
                }
                ui.separator();
                ui.label(i18n::t("summary.heading"));
                let mut provider = self.summary_settings.provider.clone();
                let provider_display = match &provider {
                    ai_summary::ProviderType::OpenAI => i18n::t("summary.provider_openai"),
                    ai_summary::ProviderType::AzureOpenAI => "Azure OpenAI".to_string(),
                    ai_summary::ProviderType::Anthropic => "Anthropic (Claude)".to_string(),
                    ai_summary::ProviderType::Ollama => i18n::t("summary.provider_ollama"),
                    ai_summary::ProviderType::Custom => "自定義 (OpenAI 相容)".to_string(),
                };
                egui::ComboBox::from_id_salt("summary_provider")
                    .selected_text(provider_display)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut provider, ai_summary::ProviderType::OpenAI, i18n::t("summary.provider_openai"));
                        ui.selectable_value(&mut provider, ai_summary::ProviderType::AzureOpenAI, "Azure OpenAI");
                        ui.selectable_value(&mut provider, ai_summary::ProviderType::Anthropic, "Anthropic (Claude)");
                        ui.selectable_value(&mut provider, ai_summary::ProviderType::Ollama, i18n::t("summary.provider_ollama"));
                        ui.selectable_value(&mut provider, ai_summary::ProviderType::Custom, "自定義 (OpenAI 相容)");
                    });
                if provider != self.summary_settings.provider {
                    self.summary_settings.provider = provider;
                    // 切換提供商時重置 base_url 為預設值
                    let default_url = self.summary_settings.provider.default_base_url();
                    if !default_url.is_empty() {
                        self.summary_settings.base_url = default_url.to_string();
                    }
                    // 切換提供商時建議預設模型
                    if let Some(first_model) = self.summary_settings.provider.default_models().first() {
                        self.summary_settings.model = first_model.to_string();
                    }
                    self.save_settings();
                }
                ui.label(i18n::t("summary.base_url_label"));
                let mut base_url = self.summary_settings.base_url.clone();
                let base_url_resp = ui.add_enabled(!self.summarizing, egui::TextEdit::singleline(&mut base_url));
                if base_url_resp.changed() {
                    self.summary_settings.base_url = base_url;
                    self.save_settings();
                }
                ui.label(i18n::t("summary.api_key_label"));
                let mut api_key = self.summary_settings.api_key.clone();
                let api_key_resp = ui.add_enabled(!self.summarizing, egui::TextEdit::singleline(&mut api_key).password(true));
                if api_key_resp.changed() {
                    self.summary_settings.api_key = api_key;
                    self.save_settings();
                }
                if ui.add_enabled(!self.summarizing, egui::Button::new(i18n::t("summary.refresh_models"))).clicked() {
                    let provider = self.summary_settings.provider.clone();
                    let base_url = self.summary_settings.base_url.clone();
                    let api_key = self.summary_settings.api_key.clone();
                    let (tx, rx) = std::sync::mpsc::channel();
                    self.model_list_rx = Some(rx);
                    thread::spawn(move || {
                        let rt = tokio::runtime::Builder::new_current_thread()
                            .enable_all()
                            .build()
                            .unwrap();
                        let res = rt.block_on(ai_summary::fetch_available_models(&provider, &base_url, &api_key));
                        let _ = tx.send(res);
                    });
                }
                ui.label(i18n::t("summary.model_label"));
                
                // Use ComboBox for model selection if we have available models
                if !self.available_models.is_empty() {
                    let mut model = self.summary_settings.model.clone();
                    egui::ComboBox::from_id_salt("summary_model")
                        .selected_text(if model.is_empty() { "選擇模型" } else { &model })
                        .show_ui(ui, |ui| {
                            for m in &self.available_models {
                                ui.selectable_value(&mut model, m.clone(), m);
                            }
                        });
                    if model != self.summary_settings.model {
                        self.summary_settings.model = model;
                        self.save_settings();
                    }
                } else {
                    let mut model = self.summary_settings.model.clone();
                    ui.add_enabled(!self.summarizing, egui::TextEdit::singleline(&mut model));
                    if model != self.summary_settings.model {
                        self.summary_settings.model = model;
                        self.save_settings();
                    }
                }
                ui.label(i18n::t("summary.temperature_label"));
                let mut temp = self.summary_settings.temperature;
                ui.add_enabled(!self.summarizing, egui::DragValue::new(&mut temp).speed(0.1).range(0.0..=2.0));
                if temp != self.summary_settings.temperature {
                    self.summary_settings.temperature = temp;
                    self.save_settings();
                }
                ui.label(i18n::t("summary.max_tokens_label"));
                let mut max_tokens = self.summary_settings.max_tokens;
                ui.add_enabled(!self.summarizing, egui::DragValue::new(&mut max_tokens).speed(1).range(0..=4096));
                if max_tokens != self.summary_settings.max_tokens {
                    self.summary_settings.max_tokens = max_tokens;
                    self.save_settings();
                }
                if ui.add_enabled(has_text && !self.summarizing, egui::Button::new(i18n::t("summary.summarize_zh")))
                    .clicked()
                {
                    let transcript = self.transcript_text();
                    if transcript.trim().is_empty() {
                        self.status = format!("{}：逐字稿為空", i18n::t("summary.summarize_failed"));
                    } else {
                        let mut settings = self.summary_settings.clone();
                        settings.language = "zh".to_string();
                        settings.system_prompt = ai_summary::DEFAULT_SYSTEM_PROMPT.to_string();
                        settings.user_prompt_template = ai_summary::DEFAULT_USER_PROMPT_TEMPLATE.to_string();
                        let (tx, rx) = std::sync::mpsc::channel();
                        self.summary_rx = Some(rx);
                        self.summarizing = true;
                        thread::spawn(move || {
                            let rt = tokio::runtime::Builder::new_current_thread()
                                .enable_all()
                                .build()
                                .unwrap();
                            let client = ai_summary::SummaryClient::new(settings);
                            let res = match client {
                                Ok(c) => rt.block_on(c.summarize(&transcript)).map(|r| r.content).map_err(|e| e.to_string()),
                                Err(e) => Err(e.to_string()),
                            };
                            let _ = tx.send(res);
                        });
                    }
                }
                if ui.add_enabled(has_text && !self.summarizing, egui::Button::new(i18n::t("summary.summarize_en")))
                    .clicked()
                {
                    let transcript = self.transcript_text();
                    if transcript.trim().is_empty() {
                        self.status = format!("{}：逐字稿為空", i18n::t("summary.summarize_failed"));
                    } else {
                        let mut settings = self.summary_settings.clone();
                        settings.language = "en".to_string();
                        settings.system_prompt = ai_summary::DEFAULT_SYSTEM_PROMPT_EN.to_string();
                        settings.user_prompt_template = ai_summary::DEFAULT_USER_PROMPT_TEMPLATE_EN.to_string();
                        let (tx, rx) = std::sync::mpsc::channel();
                        self.summary_rx = Some(rx);
                        self.summarizing = true;
                        thread::spawn(move || {
                            let rt = tokio::runtime::Builder::new_current_thread()
                                .enable_all()
                                .build()
                                .unwrap();
                            let client = ai_summary::SummaryClient::new(settings);
                            let res = match client {
                                Ok(c) => rt.block_on(c.summarize(&transcript)).map(|r| r.content).map_err(|e| e.to_string()),
                                Err(e) => Err(e.to_string()),
                            };
                            let _ = tx.send(res);
                        });
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(i18n::t("playback.heading"));
                let loaded = self.player.is_loaded();
                if self.player.is_playing() {
                    if ui.button(i18n::t("playback.pause_button")).clicked() {
                        self.player.pause();
                    }
                } else if ui.add_enabled(loaded, egui::Button::new(i18n::t("playback.play_button"))).clicked() {
                    let mut start = self.player.position_secs();
                    if start >= self.player.duration_secs() - 0.05 {
                        start = 0.0;
                    }
                    if let Err(e) = self.player.play_from(start) {
                        self.status = format!("{} {}", i18n::t("playback.play_failed"), e);
                    }
                }
                if ui.add_enabled(loaded, egui::Button::new(i18n::t("playback.stop_button"))).clicked() {
                    self.player.stop();
                        if self.reading.is_none() {
                        self.highlight = None;
                    }
                }
                if ui.button(i18n::t("playback.import_audio")).clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("WAV Audio", &["wav"])
                        .pick_file()
                    {
                        if let Err(e) = self.player.load(&path) {
                            self.status = format!("{} {}", i18n::t("playback.load_failed"), e);
                        } else {
                            self.rec_path = Some(path.clone());
                            self.status = format!("{} {}", i18n::t("playback.loaded"), path.display());
                        }
                    }
                }
                if ui.add_enabled(loaded, egui::Button::new(i18n::t("playback.clear_imported"))).clicked() {
                    self.player.unload();
                    self.rec_path = None;
                    self.status = i18n::t("playback.cleared_imported");
                }
                ui.label(format!(
                    "{} / {}",
                    format_time(self.player.position_secs()),
                    format_time(self.player.duration_secs())
                ));
                if let Some(p) = &self.rec_path {
                    let filename = p.file_name()
                        .map(|s| s.to_string_lossy().to_string())
                        .unwrap_or_else(|| i18n::t("playback.unknown_file"));
                    ui.horizontal(|ui| {
                        ui.label(i18n::t("playback.recording_label"));
                        ui.label(egui::RichText::new(&filename).monospace().size(12.0))
                            .on_hover_text(p.to_string_lossy().to_string());
                    });
                }
            });
            ui.separator();
            let tfont = transcript_font(self.font_size);
            let (transcript_text, committed_len) = self.display_transcript();
            let mut scroll_to_bottom = false;
            if self.scroll_bottom && !transcript_text.is_empty() {
                scroll_to_bottom = true;
                self.scroll_bottom = false;
            }
            let mut edit_text = transcript_text.clone();
            let mut speak_request: Option<String> = None;
            let mut speak_from: Option<usize> = None;
            let mut seek_to: Option<f32> = None;
            let word_spans = word_char_spans(&self.captions, &self.words);
            let has_recording = self.player.is_loaded();
            let highlight = self.highlight;
            let line_height = (self.font_size * 1.6).round();
            let letter_spacing = (self.font_size * 0.08).round();
            let mut layouter = |ui: &egui::Ui, text: &str, wrap_width: f32| {
                let fmt = egui::TextFormat {
                    font_id: tfont.clone(),
                    color: ui.visuals().text_color(),
                    extra_letter_spacing: letter_spacing,
                    line_height: Some(line_height),
                    ..Default::default()
                };
                let mut job = egui::text::LayoutJob::default();
                job.wrap.max_width = wrap_width;
                let committed_bytes = char_to_byte(text, committed_len);
                let hl = highlight.filter(|(a, _)| *a < committed_len);
                if let Some((a, b)) = hl {
                    let start = char_to_byte(text, a);
                    let end = char_to_byte(text, b).min(committed_bytes);
                    if start > 0 {
                        job.append(&text[..start], 0.0, fmt.clone());
                    }
                    if end > start {
                        let mut hfmt = fmt.clone();
                        hfmt.background = egui::Color32::from_rgb(255, 210, 90);
                        hfmt.color = egui::Color32::from_rgb(30, 25, 10);
                        job.append(&text[start..end], 0.0, hfmt);
                    }
                    if committed_bytes > end {
                        job.append(&text[end..committed_bytes], 0.0, fmt.clone());
                    }
                } else if committed_bytes > 0 {
                    job.append(&text[..committed_bytes], 0.0, fmt.clone());
                }
                if committed_bytes < text.len() {
                    let mut pfmt = fmt;
                    pfmt.color = ui.visuals().weak_text_color();
                    job.append(&text[committed_bytes..], 0.0, pfmt);
                }
                ui.fonts(|f| f.layout_job(job))
            };
            let scroll_out = egui::ScrollArea::vertical()
                .id_salt("transcript")
                .auto_shrink([false; 2])
                .drag_to_scroll(false)
                .vertical_scroll_offset(self.scroll_offset)
                .show(ui, |ui| {
                    let out = egui::TextEdit::multiline(&mut edit_text)
                        .id_salt("transcript_edit")
                        .font(tfont.clone())
                        .layouter(&mut layouter)
                        .frame(false)
                        .margin(egui::Margin::same(0.0))
                        .desired_width(f32::INFINITY)
                        .desired_rows(1)
                        .show(ui);
                    let clicked_char = out
                        .state
                        .cursor
                        .char_range()
                        .map(|r| r.primary.index.min(r.secondary.index));
                    let clicked_time = clicked_char.and_then(|idx| {
                        word_spans
                            .iter()
                            .find(|(a, b, _, _)| idx >= *a && idx < *b)
                            .or_else(|| word_spans.iter().find(|(a, _, _, _)| *a > idx))
                            .or_else(|| word_spans.last())
                            .map(|(_, _, s, _)| *s)
                    });
                    if out.response.clicked() {
                        if let (Some(idx), Some(start)) = (clicked_char, clicked_time) {
                            if self.player.is_playing() {
                                seek_to = Some(start);
                            } else {
                                if has_recording {
                                    self.player.seek(start);
                                }
                                if idx < committed_len {
                                    speak_from = Some(idx);
                                }
                            }
                        }
                    }
                    let selected = out
                        .cursor_range
                        .and_then(|r| selected_text(&transcript_text, r))
                        .filter(|s| !s.is_empty());
                    if let Some(s) = &selected {
                        // 記住最近一次選取：右鍵點擊可能把選取收合成單一游標
                        ui.data_mut(|d| d.insert_temp(egui::Id::new("last_selection"), s.clone()));
                    }
                    // 右鍵點擊時 egui 會把選取收合成單一游標；這裡把原本的選取範圍還原，
                    // 讓右鍵選單打開時選取區域仍然可見。
                    let range_id = egui::Id::new("last_selection_range");
                    let prev_range = ui.data(|d| d.get_temp::<(usize, usize)>(range_id));
                    let cur_range = out.state.cursor.char_range();
                    let cur_nonempty = cur_range
                        .map(|r| r.primary.index != r.secondary.index)
                        .unwrap_or(false);
                    if cur_nonempty {
                        if let Some(r) = cur_range {
                            let a = r.primary.index.min(r.secondary.index);
                            let b = r.primary.index.max(r.secondary.index);
                            ui.data_mut(|d| d.insert_temp(range_id, (a, b)));
                        }
                    } else if out.response.hovered()
                        && ui.input(|i| i.pointer.secondary_pressed())
                    {
                        if let Some((a, b)) = prev_range {
                            if a < b {
                                let mut st = out.state.clone();
                                st.cursor.set_char_range(Some(egui::text::CCursorRange::two(
                                    egui::text::CCursor::new(a),
                                    egui::text::CCursor::new(b),
                                )));
                                st.store(ui.ctx(), out.response.id);
                                ui.ctx().request_repaint();
                            }
                        }
                    } else if ui.input(|i| i.pointer.primary_pressed()) {
                        ui.data_mut(|d| d.insert_temp(range_id, (0usize, 0usize)));
                    }
                    out.response.context_menu(|ui| {
                        if ui.button(i18n::t("common.copy")).clicked() {
                            let to_copy = selected.clone().or_else(|| {
                                ui.data(|d| d.get_temp::<String>(egui::Id::new("last_selection")))
                            });
                            if let Some(s) = to_copy {
                                ui.ctx().copy_text(s);
                            }
                            ui.close_menu();
                        }
                        if ui.button(i18n::t("common.copy_all")).clicked() {
                            ui.ctx().copy_text(transcript_text.clone());
                            ui.close_menu();
                        }
                        if ui.button(i18n::t("common.speak_selection")).clicked() {
                            let to_read = selected.clone().or_else(|| {
                                ui.data(|d| d.get_temp::<String>(egui::Id::new("last_selection")))
                            });
                            if let Some(s) = to_read {
                                speak_request = Some(s);
                            }
                            ui.close_menu();
                        }
                        if let Some(idx) = clicked_char.filter(|i| *i < committed_len) {
                            if ui.button(i18n::t("transcript.speak_from_here")).clicked() {
                                speak_from = Some(idx);
                                ui.close_menu();
                            }
                        }
                        if has_recording {
                            if let Some(start) = clicked_time {
                                if ui.button(i18n::t("playback.play_from_here")).clicked() {
                                    if self.reading.take().is_some() {
                                        self.tts.stop();
                                    }
                                    self.playback_word = None;
                                    if let Err(e) = self.player.play_from(start) {
                                        self.status = format!("{} {}", i18n::t("playback.play_failed"), e);
                                    }
                                    ui.close_menu();
                                }
                            }
                        }
                    });
                    out.response
                });
            self.scroll_offset = scroll_out.state.offset.y;
            if let Some(text) = speak_request {
                self.reading = None;
                self.highlight = None;
                self.playback_word = None;
                self.tts.speak(&text, self.voice_choice.as_deref(), self.tts_rate_percent.unwrap_or(0));
            }
            if let Some(idx) = speak_from {
                self.player.pause();
                self.start_reading_from(idx);
            }
            if let Some(t) = seek_to {
                if self.reading.take().is_some() {
                    self.tts.stop();
                }
                self.playback_word = None;
                if self.player.is_playing() {
                    if let Err(e) = self.player.play_from(t) {
                        self.status = format!("{} {}", i18n::t("playback.play_failed"), e);
                    }
                } else {
                    self.player.seek(t);
                    self.highlight = None;
                }
            }

            // 拖曳選取文字到可視區上/下邊緣時自動捲動，讓選取能延伸超出畫面
            let edit_resp = scroll_out.inner;
            let view_rect = scroll_out.inner_rect;
            let max_offset = (scroll_out.content_size.y - view_rect.height()).max(0.0);
            self.scroll_offset = self.scroll_offset.clamp(0.0, max_offset);
            if scroll_to_bottom {
                // 新內容出現時捲到底部（下一幀套用）
                self.scroll_offset = max_offset;
                ctx.request_repaint();
            }
            if let Some(char_idx) = self.scroll_to_char.take() {
                // 朗讀／播放高亮換段時，把該段捲到可視範圍
                let prefix: String = transcript_text.chars().take(char_idx).collect();
                let wrap_width = scroll_out.inner_rect.width().max(50.0);
                let mut job = egui::text::LayoutJob::simple(
                    prefix,
                    tfont.clone(),
                    egui::Color32::WHITE,
                    wrap_width,
                );
                for section in &mut job.sections {
                    section.format.line_height = Some(line_height);
                    section.format.extra_letter_spacing = letter_spacing;
                }
                let galley = ctx.fonts(|f| f.layout_job(job));
                let y = galley.size().y;
                let view_h = view_rect.height();
                let target = (y - view_h * 0.35).clamp(0.0, max_offset);
                self.scroll_offset = target;
                ctx.request_repaint();
            }
            if edit_resp.dragged() && max_offset > 0.0 {
                if let Some(pos) = ctx.input(|i| i.pointer.interact_pos()) {
                    if pos.x >= view_rect.left() && pos.x <= view_rect.right() {
                        let edge = 40.0;
                        let speed = 18.0;
                        let delta = if pos.y < view_rect.top() + edge {
                            -speed * ((view_rect.top() + edge - pos.y) / edge).clamp(0.0, 1.0)
                        } else if pos.y > view_rect.bottom() - edge {
                            speed * ((pos.y - (view_rect.bottom() - edge)) / edge).clamp(0.0, 1.0)
                        } else {
                            0.0
                        };
                        if delta != 0.0 {
                            let new_offset = (self.scroll_offset + delta).clamp(0.0, max_offset);
                            if new_offset != self.scroll_offset {
                                self.scroll_offset = new_offset;
                                ctx.request_repaint();
                            }
                        }
                    }
                }
            }

        });

        if upgrade_clicked {
            self.confirm_update = true;
        }
        if self.confirm_update {
            let mut open = true;
            let mut confirmed = false;
            let mut cancelled = false;
            egui::Window::new("EchoDock")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.label(i18n::t("update.confirm"));
                    ui.horizontal(|ui| {
                        if ui.button(i18n::t("common.ok")).clicked() {
                            confirmed = true;
                        }
                        if ui.button(i18n::t("common.cancel")).clicked() {
                            cancelled = true;
                        }
                    });
                });
            if confirmed || cancelled || !open {
                self.confirm_update = false;
            }
            if cancelled {
                self.update_dismissed = true;
                self.update_info = None;
            }
            if confirmed {
                if let Some(info) = self.update_info.clone() {
                    self.update_status = Some(i18n::t("update.downloading"));
                    let tx = self.update_tx.clone();
                    thread::spawn(move || {
                        let res = updater::download_and_launch(&info).map(|()| None);
                        let _ = tx.send(res);
                    });
                }
            }
        }

        // 語音配音匯出完成提示
        if let Some(path) = self.voiceover_export_done.take() {
            self.voiceover_export_path = Some(path);
            self.voiceover_export_dialog_open = true;
        }
        if let Some(path) = &self.voiceover_export_path {
            if self.voiceover_export_dialog_open {
                egui::Window::new(i18n::t("tts.voiceover_exported_title"))
                    .collapsible(false)
                    .resizable(false)
                    .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                    .min_width(400.0)
                    .open(&mut self.voiceover_export_dialog_open)
                    .show(ctx, |ui| {
                        ui.label(i18n::t("tts.voiceover_exported_msg"));
                        ui.add_space(8.0);
                        ui.label(path);
                        ui.add_space(16.0);
                        ui.horizontal(|ui| {
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.button(i18n::t("common.ok")).clicked() {
                                    self.voiceover_export_should_close = true;
                                }
                            });
                        });
                    });
                if self.voiceover_export_should_close {
                    self.voiceover_export_dialog_open = false;
                    self.voiceover_export_should_close = false;
                }
            }
        } else {
            self.voiceover_export_dialog_open = false;
        }

        // 語音配音匯出完成提示
        if let Some(path) = &self.voiceover_export_done {
            // handled above
        }

        // AI 摘要結果對話框
        if self.summary_dialog_open {
            if let Some(summary) = &self.summary_result {
                let summary_owned = summary.clone();
                let font_size = self.summary_font_size.unwrap_or(22.0).clamp(12.0, 48.0);
                // 使用固定的 Monospace 字型，避免動態字型載入問題
                let font_id = egui::FontId::new(font_size, egui::FontFamily::Monospace);

                let mut dialog_open = self.summary_dialog_open;
                let resp = egui::Window::new(i18n::t("summary.summary_title"))
                    .open(&mut dialog_open)
                    .default_size([800.0, 600.0])
                    .min_size([600.0, 400.0])
                    .resizable(true)
                    .show(ctx, |ui| {
                        // Toolbar
                        ui.horizontal(|ui| {
                            // Font size
                            ui.label(i18n::t("summary.summary_font_size_label"));
                            let mut fs = font_size;
                            if ui.add(egui::DragValue::new(&mut fs).speed(0.5).range(12.0..=48.0).suffix("pt")).changed() {
                                self.summary_font_size = Some(fs);
                                self.save_settings();
                            }

                            ui.separator();

                            // Export MD
                            if ui.button(i18n::t("summary.export_summary")).clicked() {
                                self.summary_export_dialog_open = true;
                            }

                            ui.separator();

                            // 簡繁轉換
                            if ui.button(i18n::t("summary.convert_to_traditional")).clicked() {
                                if let Some(s) = self.summary_result.as_mut() {
                                    *s = fonts::convert_chinese(s, true);
                                }
                            }
                            if ui.button(i18n::t("summary.convert_to_simplified")).clicked() {
                                if let Some(s) = self.summary_result.as_mut() {
                                    *s = fonts::convert_chinese(s, false);
                                }
                            }

                            ui.separator();

                            // Speak/Stop
                            if !self.summary_tts_playing {
                                if ui.button(i18n::t("summary.speak_summary")).clicked() {
                                    self.start_speaking_summary(self.summary_result.as_ref().unwrap().clone());
                                }
                            } else {
                                if ui.button(i18n::t("summary.stop_speak_summary")).clicked() {
                                    self.tts.stop();
                                    self.summary_tts_playing = false;
                                    self.summary_reading = None;
                                }
                            }
                        });

                        ui.separator();

                        // Summary text (editable) - with both horizontal and vertical scroll
                        let font_id_clone = font_id.clone();
                        // 補兩行空白避免最後一行被視窗邊緣截斷
                        let mut display_summary = format!("{}\n\n", self.summary_result.as_ref().unwrap());
                        egui::ScrollArea::both()
                            .id_salt("summary_scroll")
                            .auto_shrink([false; 2])
                            .show(ui, |ui| {
                                ui.add(
                                    egui::TextEdit::multiline(&mut display_summary)
                                        .font(font_id_clone)
                                        .desired_width(f32::INFINITY)
                                        .desired_rows(30)
                                );
                            });

                        ui.horizontal(|ui| {
                            if ui.button(i18n::t("summary.copy_summary")).clicked() {
                                ui.ctx().copy_text(self.summary_result.as_ref().unwrap().clone());
                            }
                        });
                    });

                // Update dialog open state
                let was_dialog_open = self.summary_dialog_open;
                self.summary_dialog_open = dialog_open;

                // 對話框被使用者關閉，且已有摘要結果，更新狀態列
                if was_dialog_open && !dialog_open && self.summary_result.is_some() {
                    self.status = i18n::t("summary.summarize_done").to_string();
                }

                // Save window size when dialog closes
                if let Some(inner) = resp {
                    let rect = inner.response.rect;
                    self.window_width = Some(rect.width());
                    self.window_height = Some(rect.height());
                }

                // Export dialog
                if self.summary_export_dialog_open {
                    let mut export_open = true;
                    egui::Window::new(i18n::t("summary.summary_export_dialog_title"))
                        .resizable(false)
                        .collapsible(false)
                        .show(ctx, |ui| {
                            ui.label("匯出為 Markdown 檔案");
                            ui.add_space(8.0);
                            if ui.button("選擇儲存位置並匯出").clicked() {
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("Markdown", &["md"])
                                    .set_file_name("EchoDock-Summary.md")
                                    .save_file()
                                {
                                    let md_content = format!("# {}\n\n{}", i18n::t("summary.summary_title"), summary_owned);
                                    match std::fs::write(&path, md_content) {
                                        Ok(()) => {
                                            // 匯出成功，自動關閉匯出對話框
                                            export_open = false;
                                            self.status = format!("{} {}", i18n::t("summary.exported"), path.display());
                                        }
                                        Err(e) => {
                                            eprintln!("匯出失敗: {}", e);
                                            self.status = format!("{} {}", i18n::t("summary.export_failed"), e);
                                        }
                                    }
                                }
                            }
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                    if ui.button(i18n::t("common.cancel")).clicked() {
                                        export_open = false;
                                    }
                                });
                            });
                        });
                    self.summary_export_dialog_open = export_open;
                }
            }
        }

        // 追蹤主視窗大小變化，用於下次啟動記憶
        let screen_rect = ctx.screen_rect();
        let w = screen_rect.width() as f32;
        let h = screen_rect.height() as f32;
        if self.window_width != Some(w) || self.window_height != Some(h) {
            self.window_width = Some(w);
            self.window_height = Some(h);
            self.save_settings();
        }

        let active = self.is_recording
            || self.player.is_playing()
            || self.reading.is_some()
            || self.tts.is_speaking()
            || self.voiceover_rx.is_some()
            || self.summary_rx.is_some();
        ctx.request_repaint_after(Duration::from_millis(if active { 40 } else { 200 }));
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        self.save_settings();
        self.tts.shutdown();
        let _ = self.cmd_tx.send(Cmd::Quit);
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}

impl App {
    /// 把逐字稿段落串成單一文字（段落間以換行分隔）
    fn transcript_text(&self) -> String {
        let mut text = String::new();
        for (i, c) in self.captions.iter().enumerate() {
            if i > 0 {
                text.push('\n');
            }
            text.push_str(&c.text);
        }
        text
    }

    /// 顯示用文字：已定案內容加上即時 partial，回傳 (全文, 已定案字元數)
    fn display_transcript(&self) -> (String, usize) {
        let committed = self.transcript_text();
        let committed_len = committed.chars().count();
        if self.partial.is_empty() {
            return (committed, committed_len);
        }
        let mut text = committed;
        if !text.is_empty() && !text.ends_with('\n') {
            text.push('\n');
        }
        text.push_str(&self.partial);
        (text, committed_len)
    }

    fn start_reading_from(&mut self, start_char: usize) {
        let text = self.transcript_text();
        if text.is_empty() {
            return;
        }
        let start_char = start_char.min(text.chars().count().saturating_sub(1));
        let mut sentences = split_sentences(&text)
            .into_iter()
            .filter(|(_, b)| *b > start_char)
            .collect::<Vec<_>>();
        if let Some((a, _)) = sentences.first_mut() {
            *a = (*a).max(start_char);
        }
        if sentences.is_empty() {
            return;
        }
        let (a, b) = sentences[0];
        if let Some(s) = slice_chars(&text, a, b) {
            self.reading = Some(ReadingState {
                sentences,
                current: 0,
                last_completed: self.tts.completed_count(),
            });
            self.highlight = Some((a, b));
            self.scroll_to_char = Some(a);
            self.playback_word = None;
            self.tts.speak(&s, self.voice_choice.as_deref(), self.tts_rate_percent.unwrap_or(0));
        }
    }

    fn start_speaking_summary(&mut self, summary: String) {
        eprintln!("[DEBUG] start_speaking_summary called, summary len: {}", summary.len());
        if summary.trim().is_empty() {
            eprintln!("[DEBUG] Summary is empty, returning");
            return;
        }
        let sentences = split_sentences(&summary)
            .into_iter()
            .filter(|(_, b)| *b > 0)
            .collect::<Vec<_>>();
        eprintln!("[DEBUG] Split into {} sentences", sentences.len());
        if sentences.is_empty() {
            eprintln!("[DEBUG] No sentences, returning");
            return;
        }
        let (a, b) = sentences[0];
        eprintln!("[DEBUG] First sentence range: {} - {}", a, b);
        if let Some(s) = slice_chars(&summary, a, b) {
            eprintln!("[DEBUG] First sentence text: '{}'", s);
            self.summary_reading = Some(ReadingState {
                sentences,
                current: 0,
                last_completed: self.tts.completed_count(),
            });
            self.summary_tts_playing = true;
            eprintln!("[DEBUG] About to call tts.speak");
            self.tts.speak(&s, self.voice_choice.as_deref(), self.tts_rate_percent.unwrap_or(0));
            eprintln!("[DEBUG] tts.speak returned");
        } else {
            eprintln!("[DEBUG] slice_chars returned None");
        }
    }

    fn subtitle_duration_secs(&self) -> f32 {
        self.captions.last().map(|c| c.end).unwrap_or(0.0)
    }

    fn export_voiceover(&mut self) {
        if self.voiceover_rx.is_some() {
            return;
        }
        let cues = if self.has_imported_cues && !self.captions.is_empty() {
            // 匯入字幕時直接保留每一條原始 cue 的起訖時間，與 srt-edge-tts 行為一致
            self.captions
                .iter()
                .map(|c| Cue {
                    start: c.start,
                    end: c.end,
                    text: c.text.clone(),
                })
                .collect()
        } else {
            // 麥克風錄音時使用詞級時間戳重新切出精準句段
            self.subtitle_cues()
        };
        if cues.is_empty() || self.transcript_text().trim().is_empty() {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter(i18n::t("tts.export_voiceover_filter"), &["wav"])
            .set_file_name(i18n::t("tts.export_voiceover_title"))
            .save_file()
        else {
            return;
        };
        let path = if path.extension().is_none() {
            path.with_extension("wav")
        } else {
            path
        };

        let selected_voice_name = self
            .voice_choice
            .as_deref()
            .and_then(|id| self.voices.iter().find(|v| v.id == id))
            .map(|v| v.name.as_str());
        let edge_voice = edge_tts::resolve_edge_voice(
            self.voice_choice.as_deref(),
            selected_voice_name,
            &self.lang,
        );

        let target_end_ms = if self.player.is_loaded() {
            Some((self.player.duration_secs().max(0.0) as f64 * 1000.0).round() as u64)
        } else {
            let sub_dur = self.subtitle_duration_secs();
            if sub_dur > 0.0 {
                Some((sub_dur as f64 * 1000.0).round() as u64)
            } else {
                None
            }
        };

        let input_cues: Vec<edge_tts::InputCue> = cues
            .into_iter()
            .enumerate()
            .map(|(i, c)| edge_tts::InputCue {
                index: i + 1,
                start_ms: (c.start.max(0.0) as f64 * 1000.0).round() as u64,
                end_ms: (c.end.max(0.0) as f64 * 1000.0).round() as u64,
                text: c.text,
            })
            .collect();

        let options = edge_tts::ExportOptions {
            voice: edge_voice.clone(),
            target_end_ms,
            ..Default::default()
        };

        self.status = format!("{} ({})", i18n::t("tts.edge_tts_generating"), edge_voice);
        let (tx, rx) = mpsc::channel();
        self.voiceover_rx = Some(rx);

        thread::spawn(move || {
            let voice_label = options.voice.clone();
            let result = edge_tts::export_cues_to_wav_blocking(
                &input_cues,
                &path,
                &options,
                |progress| {
                    let msg = match progress {
                        edge_tts::ExportProgress::Chunk {
                            current,
                            total,
                            chars,
                        } => format!(
                            "Edge TTS 合成第 {current}/{total} 批（{chars} 字，{voice_label}）..."
                        ),
                        edge_tts::ExportProgress::Assembling => {
                            "Edge TTS 正在對齊並寫入 WAV...".to_string()
                        }
                    };
                    let _ = tx.send(VoiceoverEvt::Progress(msg));
                },
            );
            match result {
                Ok(report) => {
                    let dur_secs = report.stats.final_duration_ms as f64 / 1000.0;
                    let summary = if report.aligned {
                        if report.stats.overlapped_clips > 0 {
                            format!(
                                "{voice_label}, {} Hz, {:.1}s, {} 句 / {} 批 / {} 片段（{} 段加速，{} 段略長順延）",
                                report.sample_rate,
                                dur_secs,
                                report.cue_count,
                                report.chunk_count,
                                report.stats.total_clips,
                                report.stats.sped_up_clips,
                                report.stats.overlapped_clips
                            )
                        } else {
                            format!(
                                "{voice_label}, {} Hz, {:.1}s, {} 句 / {} 批 / {} 片段（{} 段自動加速對齊）",
                                report.sample_rate,
                                dur_secs,
                                report.cue_count,
                                report.chunk_count,
                                report.stats.total_clips,
                                report.stats.sped_up_clips
                            )
                        }
                    } else {
                        format!(
                            "{voice_label}, {} Hz, {:.1}s, {} 批",
                            report.sample_rate, dur_secs, report.chunk_count
                        )
                    };
                    let _ = tx.send(VoiceoverEvt::Done {
                        path: path.to_string_lossy().to_string(),
                        summary,
                    });
                }
                Err(err) => {
                    let _ = tx.send(VoiceoverEvt::Error(err));
                }
            }
        });
    }

    fn save_settings(&self) {
        let font_family = self
            .font_choice
            .and_then(|i| self.font_entries.get(i))
            .map(|f| f.family.clone());
        if let Err(e) = write_settings(
            &settings_path(),
            font_family,
            self.font_size,
            self.voice_choice.clone(),
            self.tts_rate_percent,
            self.eula_accepted,
            Some(self.lang.clone()),
            &self.summary_settings,
            self.window_width,
            self.window_height,
            self.summary_font_family.clone(),
            self.summary_font_size,
        ) {
            eprintln!("{} {}", i18n::t("settings.save_failed"), e);
        }
    }

    fn accept_eula(&mut self) {
        self.eula_accepted = true;
        self.save_settings();
    }

    /// 首次啟動的 EULA 對話框：未同意前顯示條款，點「我同意」才進入主畫面
    fn show_eula(&mut self, ctx: &egui::Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading(i18n::t("eula.title"));
            ui.separator();
            let eula = include_str!("EULA.md");
            egui::ScrollArea::vertical()
                .show(ui, |ui| {
                    for line in eula.lines() {
                        ui.label(line);
                        ui.add_space(4.0);
                    }
                });
            ui.separator();
            ui.horizontal(|ui| {
                if ui.button(i18n::t("eula.disagree_button")).clicked() {
                    std::process::exit(0);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(i18n::t("eula.agree_button")).clicked() {
                        self.accept_eula();
                    }
                });
            });
        });
    }
}

impl App {
    fn export_transcript(&self) {
        if self.captions.is_empty() {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter(i18n::t("transcript.export_txt"), &["txt"])
            .add_filter(i18n::t("transcript.export_srt"), &["srt"])
            .add_filter(i18n::t("transcript.export_vtt"), &["vtt"])
            .save_file()
        else {
            return;
        };
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let content = match ext.as_str() {
            "srt" => build_srt(&self.subtitle_cues()),
            "vtt" => build_vtt(&self.subtitle_cues()),
            _ => build_txt(&self.lang, &self.captions),
        };
        if let Err(e) = std::fs::write(&path, content) {
            eprintln!("{} {}", i18n::t("common.export"), e);
        }
    }

    fn import_transcript(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter(i18n::t("transcript.import_txt"), &["txt"])
            .add_filter(i18n::t("transcript.import_srt"), &["srt"])
            .add_filter(i18n::t("transcript.import_vtt"), &["vtt"])
            .pick_file()
        else {
            return;
        };
        let ext = path
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let content = match std::fs::read_to_string(&path) {
            Ok(c) => c,
            Err(e) => {
                self.status = format!("{} {}", i18n::t("common.import"), e);
                return;
            }
        };
        let (captions, words, lang) = match ext.as_str() {
            "srt" => parse_srt(&content),
            "vtt" => parse_vtt(&content),
            _ => parse_txt(&content),
        };
        self.captions = captions;
        self.words = words;
        self.has_imported_cues = !self.captions.is_empty();
        if let Some(l) = lang {
            self.lang = l;
            self.sent_lang = self.lang.clone();
            i18n::set_language(&self.lang);
        }
        self.scroll_bottom = true;
        self.status = i18n::t("common.imported");
    }

    fn subtitle_cues(&self) -> Vec<Cue> {
        if self.words.is_empty() {
            self.captions
                .iter()
                .map(|c| Cue {
                    start: c.start,
                    end: c.end,
                    text: c.text.clone(),
                })
                .collect()
        } else {
            build_cues(&self.words)
        }
    }

    /// 靜態版本：用於命令列工具
    fn build_cues_static(captions: &[Caption], words: &[tinyasr::Word]) -> Vec<Cue> {
        if words.is_empty() {
            captions
                .iter()
                .map(|c| Cue {
                    start: c.start,
                    end: c.end,
                    text: c.text.clone(),
                })
                .collect()
        } else {
            build_cues(words)
        }
    }
}

/// 字幕的一條 cue
#[derive(Clone, Debug, PartialEq)]
struct Cue {
    start: f32,
    end: f32,
    text: String,
}

const CUE_MAX_CHARS: usize = 42;
const CUE_MAX_SECS: f32 = 8.0;

/// 把已定案單字依句號、問號、驚嘆號與換行切成句子，再依長度與時間切成字幕 cue
fn build_cues(words: &[tinyasr::Word]) -> Vec<Cue> {
    let mut sentences: Vec<Vec<tinyasr::Word>> = Vec::new();
    let mut cur: Vec<tinyasr::Word> = Vec::new();
    for w in words {
        if w.text == "\n" || w.text == "\n\n" {
            if !cur.is_empty() {
                sentences.push(std::mem::take(&mut cur));
            }
            continue;
        }
        cur.push(w.clone());
        if ends_sentence(&w.text) {
            sentences.push(std::mem::take(&mut cur));
        }
    }
    if !cur.is_empty() {
        sentences.push(cur);
    }

    let mut cues: Vec<Cue> = Vec::new();
    for sent in sentences {
        let mut chunk: Vec<tinyasr::Word> = Vec::new();
        let mut chars = 0usize;
        for w in sent {
            let space = if !chunk.is_empty() && !w.join { 1 } else { 0 };
            let wchars = w.text.chars().count() + space;
            let chunk_start = chunk.first().map(|x| x.start).unwrap_or(w.start);
            let too_long = !chunk.is_empty() && chars + wchars > CUE_MAX_CHARS;
            let too_slow = !chunk.is_empty() && (w.end - chunk_start) > CUE_MAX_SECS;
            if too_long || too_slow {
                cues.push(make_cue(&chunk));
                chunk.clear();
                chars = 0;
            }
            let space = if !chunk.is_empty() && !w.join { 1 } else { 0 };
            chars += w.text.chars().count() + space;
            chunk.push(w);
        }
        if !chunk.is_empty() {
            cues.push(make_cue(&chunk));
        }
    }

    // 時間整理：確保開始時間單調、結束不早於開始、不與下一條重疊
    let mut prev_start = 0.0f32;
    for c in &mut cues {
        if c.start < prev_start {
            c.start = prev_start;
        }
        if c.end <= c.start {
            c.end = c.start + 0.5;
        }
        prev_start = c.start;
    }
    for i in 0..cues.len().saturating_sub(1) {
        let next = cues[i + 1].start;
        if cues[i].end > next && next > cues[i].start {
            cues[i].end = next;
        }
    }
    cues
}

fn make_cue(words: &[tinyasr::Word]) -> Cue {
    let mut start = f32::INFINITY;
    let mut end = 0.0f32;
    let mut text = String::new();
    for w in words {
        start = start.min(w.start);
        end = end.max(w.end);
        if !text.is_empty() && !w.join {
            text.push(' ');
        }
        text.push_str(&w.text);
    }
    let start = if start.is_finite() { start.max(0.0) } else { 0.0 };
    Cue {
        start,
        end: end.max(start),
        text,
    }
}

fn ends_sentence(text: &str) -> bool {
    let t = text.trim_end_matches(|c: char| {
        matches!(
            c,
            '"' | '\'' | '”' | '’' | ')' | '）' | '」' | '』' | ']' | '】'
        )
    });
    t.chars()
        .last()
        .is_some_and(|c| matches!(c, '.' | '!' | '?' | '。' | '！' | '？'))
}

fn format_timestamp(secs: f32, sep: char) -> String {
    let total_ms = (secs.max(0.0) as f64 * 1000.0).round() as u64;
    let ms = total_ms % 1000;
    let total_s = total_ms / 1000;
    let s = total_s % 60;
    let m = (total_s / 60) % 60;
    let h = total_s / 3600;
    format!("{h:02}:{m:02}:{s:02}{sep}{ms:03}")
}
fn build_txt(lang: &str, captions: &[Caption]) -> String {

    let mut text = String::new();
    text.push_str(&format!("{} {}\n", i18n::t("transcript.export_title_prefix"), i18n::t("app.window_title")));
    text.push_str(&format!("{} {}\n\n", i18n::t("transcript.export_lang_label"), lang));
    for c in captions {
        // 存儲時間戳作為註釋：[start->end] text
        text.push_str(&format!("[{:.3}->{:.3}] {}\n", c.start, c.end, c.text));
    }
    text
}

fn build_srt(cues: &[Cue]) -> String {
    let mut out = String::new();
    for (i, c) in cues.iter().enumerate() {
        out.push_str(&format!(
            "{}\n{} --> {}\n{}\n\n",
            i + 1,
            format_timestamp(c.start, ','),
            format_timestamp(c.end, ','),
            c.text
        ));
    }
    out
}

fn build_vtt(cues: &[Cue]) -> String {
    let mut out = String::from("WEBVTT\n\n");
    for c in cues {
        out.push_str(&format!(
            "{} --> {}\n{}\n\n",
            format_timestamp(c.start, '.'),
            format_timestamp(c.end, '.'),
            c.text
        ));
    }
    out
}

/// 解析 SRT 字幕格式
fn parse_srt(content: &str) -> (Vec<Caption>, Vec<tinyasr::Word>, Option<String>) {
    let mut captions = Vec::new();
    let mut words = Vec::new();
    let mut lang = None;

    // 去除 UTF-8 BOM，按行分割解析（支援無尾隨空行、不同換行符）
    let content = content.trim_start_matches('\u{feff}');
    let lines: Vec<&str> = content.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim();

        // 跳過空行
        if line.is_empty() {
            i += 1;
            continue;
        }

        // 跳過標題行
        if line.starts_with("# EchoDock") {
            i += 1;
            continue;
        }
        if line.starts_with("語言：") || line.starts_with("Language:") {
            lang = Some(line.split_once(' ').map(|(_, v)| v.to_string()).unwrap_or_default());
            i += 1;
            continue;
        }

        // 序號行（可選，直接跳過）
        if line.chars().all(|c| c.is_ascii_digit()) {
            i += 1;
        }

        // 時間碼行
        if i < lines.len() {
            if let Some(time_line) = lines[i].trim().split_once("-->") {
                let start = parse_timestamp(time_line.0.trim());
                let end_str = time_line.1.split_whitespace().next().unwrap_or("");
                let end = parse_timestamp(end_str);

                // 收集文字行（直到空行或結束）
                let mut text_lines = Vec::new();
                i += 1;
                while i < lines.len() && !lines[i].trim().is_empty() {
                    text_lines.push(lines[i].trim());
                    i += 1;
                }

                let text = text_lines.join("\n");
                if !text.trim().is_empty() {
                    captions.push(Caption { start, end, text: text.clone() });
                    words.extend(timed_char_words(&text, start, end));
                }
            } else {
                i += 1;
            }
        } else {
            i += 1;
        }
    }
    (captions, words, lang)
}

/// 解析 VTT 字幕格式
fn parse_vtt(content: &str) -> (Vec<Caption>, Vec<tinyasr::Word>, Option<String>) {
    let mut captions = Vec::new();
    let mut words = Vec::new();
    let mut lang = None;

    let content = content.trim_start_matches('\u{feff}');
    let lines: Vec<&str> = content.lines().collect();
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i].trim();

        if line.is_empty() {
            i += 1;
            continue;
        }
        if line == "WEBVTT" {
            i += 1;
            continue;
        }
        if line.starts_with("# EchoDock") {
            i += 1;
            continue;
        }
        if line.starts_with("語言：") || line.starts_with("Language:") {
            lang = Some(line.split_once(' ').map(|(_, v)| v.to_string()).unwrap_or_default());
            i += 1;
            continue;
        }

        // 時間碼行
        if let Some((start_str, rest)) = line.split_once("-->") {
            let start = parse_timestamp(start_str.trim());
            let end_str = rest.split_whitespace().next().unwrap_or("");
            let end = parse_timestamp(end_str);

            let mut text_lines = Vec::new();
            i += 1;
            while i < lines.len() && !lines[i].trim().is_empty() {
                text_lines.push(lines[i].trim());
                i += 1;
            }

            let text = text_lines.join("\n");
            if !text.trim().is_empty() {
                captions.push(Caption { start, end, text: text.clone() });
                words.extend(timed_char_words(&text, start, end));
            }
        } else {
            i += 1;
        }
    }
    (captions, words, lang)
}

/// 解析純文字格式
fn parse_txt(content: &str) -> (Vec<Caption>, Vec<tinyasr::Word>, Option<String>) {
    let mut captions = Vec::new();
    let mut words = Vec::new();
    let mut lang = None;
    let mut current_time = 0.0f32;

    for line in content.trim_start_matches('\u{feff}').lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line.starts_with("# EchoDock") {
            continue;
        }
        if line.starts_with("語言：") || line.starts_with("Language:") {
            lang = Some(line.split_once(' ').map(|(_, v)| v.to_string()).unwrap_or_default());
            continue;
        }
        // 支援 [start->end] text 格式
        if let Some(rest) = line.strip_prefix('[') {
            if let Some((time_part, text)) = rest.split_once(']') {
                if let Some((start_str, end_str)) = time_part.split_once("->") {
                    if let (Ok(start), Ok(end)) = (start_str.trim().parse::<f32>(), end_str.trim().parse::<f32>()) {
                        let text = text.trim().to_string();
                        if !text.is_empty() {
                            captions.push(Caption { start, end, text: text.clone() });
                            words.extend(timed_char_words(&text, start, end));
                            current_time = end;
                            continue;
                        }
                    }
                }
            }
        }
        // 兼容舊格式：純文字行，預估 5 秒
        if !line.is_empty() {
            let start = current_time;
            let end = current_time + 5.0; // 預估每行 5 秒
            captions.push(Caption { start, end, text: line.to_string() });
            words.extend(timed_char_words(line, start, end));
            current_time = end;
        }
    }
    (captions, words, lang)
}

/// 解析時間戳記 (支援 SRT: 00:00:00,000 和 VTT: 00:00:00.000 或 MM:SS.mmm)
fn parse_timestamp(ts: &str) -> f32 {
    let ts = ts.trim().replace(',', ".");
    let (hms, ms_str) = match ts.rsplit_once('.') {
        Some((a, b)) => (a, b),
        None => (ts.as_str(), "0"),
    };
    let nums: Vec<f32> = hms.split(':').filter_map(|p| p.parse().ok()).collect();
    let (h, m, s) = match nums.as_slice() {
        [h, m, s] => (*h, *m, *s),
        [m, s] => (0.0, *m, *s),
        _ => return 0.0,
    };
    let ms_digits: String = ms_str.chars().take(3).collect();
    let ms_val: f32 = ms_digits.parse().unwrap_or(0.0);
    let ms = match ms_digits.len() {
        1 => ms_val * 100.0,
        2 => ms_val * 10.0,
        _ => ms_val,
    };
    h * 3600.0 + m * 60.0 + s + ms / 1000.0
}

/// 從內嵌的 PNG 產生視窗圖示
fn load_window_icon() -> Option<egui::IconData> {
    let bytes = include_bytes!("../../assets/EchoDock.png");
    let img = image::load_from_memory(bytes).ok()?.to_rgba8();
    let (width, height) = img.dimensions();
    Some(egui::IconData {
        rgba: img.into_raw(),
        width,
        height,
    })
}

fn main() -> eframe::Result {
    let title = i18n::t("app.window_title");
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1000.0, 700.0]) // 預設大小
        .with_title(&title);

    // 嘗試從設定檔讀取記憶的視窗大小
    if let Ok(text) = std::fs::read_to_string(settings_path()) {
        if let Ok(v) = serde_json::from_str::<serde_json::Value>(&text) {
            if let (Some(w), Some(h)) = (
                v.get("window_width").and_then(|x| x.as_f64()),
                v.get("window_height").and_then(|x| x.as_f64()),
            ) {
                if w > 0.0 && h > 0.0 {
                    viewport = viewport.with_inner_size([w as f32, h as f32]);
                }
            }
        }
    }

    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        &title,
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::worker::join_words;

    fn collect_text(shapes: &[egui::epaint::ClippedShape]) -> String {
        let mut s = String::new();
        for cs in shapes {
            if let egui::epaint::Shape::Text(t) = &cs.shape {
                s.push_str(t.galley.text());
                s.push('\n');
            }
            if let egui::epaint::Shape::Vec(v) = &cs.shape {
                for sh in v {
                    if let egui::epaint::Shape::Text(t) = sh {
                        s.push_str(t.galley.text());
                        s.push('\n');
                    }
                }
            }
        }
        s
    }

    #[test]
    fn textedit_in_scrollarea_shows_text() {
        let ctx = egui::Context::default();
        apply_fonts(&ctx, None);
        let transcript_text = String::from("hello world 你好");
        let mut edit_text = transcript_text.clone();
        let tfont = transcript_font(18.0);
        let mut scroll_offset = 0.0f32;
        let mut scroll_bottom = true;
        let mut input = egui::RawInput::default();
        input.screen_rect = Some(egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1000.0, 700.0)));
        let mut painted = String::new();
        for _ in 0..3 {
            let out = ctx.run(input.clone(), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| {
                    ui.heading("逐字稿");
                    let mut scroll_to_bottom = false;
                    if scroll_bottom {
                        scroll_to_bottom = true;
                        scroll_bottom = false;
                    }
                    let scroll_out = egui::ScrollArea::vertical()
                        .id_salt("transcript")
                        .auto_shrink([false; 2])
                        .drag_to_scroll(false)
                        .vertical_scroll_offset(scroll_offset)
                        .show(ui, |ui| {
                            let out = egui::TextEdit::multiline(&mut edit_text)
                                .id_salt("transcript_edit")
                                .font(tfont.clone())
                                .frame(false)
                                .margin(egui::Margin::same(0.0))
                                .desired_width(f32::INFINITY)
                                .desired_rows(1)
                                .show(ui);
                            out.response
                        });
                    let max_offset = (scroll_out.content_size.y - scroll_out.inner_rect.height()).max(0.0);
                    scroll_offset = scroll_out.state.offset.y.clamp(0.0, max_offset);
                    if scroll_to_bottom {
                        scroll_offset = max_offset;
                        ctx.request_repaint();
                    }
                });
            });
            painted = collect_text(&out.shapes);
            eprintln!("frame offset={scroll_offset} painted={painted:?}");
        }
        assert!(painted.contains("hello world 你好"), "逐字稿文字未顯示，實際畫出：{painted:?}");
    }

    fn w(text: &str, start: f32, end: f32, join: bool) -> tinyasr::Word {
        tinyasr::Word {
            text: text.to_string(),
            start,
            end,
            join,
        }
    }

    #[test]
    fn settings_roundtrip() {
        let dir = std::env::temp_dir().join(format!("echodock-test-{}", std::process::id()));
        let path = dir.join("settings.json");
        write_settings(
            &path,
            Some("Microsoft YaHei".to_string()),
            26.0,
            Some("voice-abc".to_string()),
            true,
            None,
            &ai_summary::SummarySettings::default(),
            None,
            None,
            None,
            None,
        )
        .unwrap();
        let s = load_settings_from(&path);
        assert_eq!(s.font_family.as_deref(), Some("Microsoft YaHei"));
        assert_eq!(s.font_size, Some(26.0));
        assert_eq!(s.voice_id.as_deref(), Some("voice-abc"));
        assert!(s.eula_accepted);
        // 不存在的設定檔要回傳預設值
        let missing = load_settings_from(&dir.join("missing.json"));
        assert!(missing.font_family.is_none()
            && missing.font_size.is_none()
            && !missing.eula_accepted);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn split_sentences_handles_punctuation_and_newlines() {
        let text = "第一句。第二句！\n第三句？English sentence. Next one!";
        let s = split_sentences(text);
        let pieces: Vec<String> = s
            .iter()
            .map(|&(a, b)| slice_chars(text, a, b).unwrap())
            .collect();
        assert_eq!(
            pieces,
            vec!["第一句。", "第二句！", "第三句？", "English sentence.", "Next one!"]
        );
        // 長句依長度切段
        let long: String = "字".repeat(300);
        let parts = split_sentences(&long);
        assert!(parts.len() >= 3);
        assert!(parts.iter().all(|&(a, b)| b - a <= 120));
    }

    #[test]
    fn cues_split_sentences_and_format_srt_vtt() {
        let words = vec![
            w("Hello", 0.5, 0.9, false),
            w("world.", 1.0, 1.5, false),
            w("你好。", 2.0, 3.0, true),
            w("再見。", 3.5, 4.2, true),
        ];
        let cues = build_cues(&words);
        assert_eq!(cues.len(), 3);
        assert_eq!(cues[0].text, "Hello world.");
        assert!((cues[0].start - 0.5).abs() < 1e-6 && (cues[0].end - 1.5).abs() < 1e-6);
        assert_eq!(cues[1].text, "你好。");
        assert!((cues[1].start - 2.0).abs() < 1e-6);
        assert_eq!(cues[2].text, "再見。");

        let srt = build_srt(&cues);
        assert!(srt.contains("1\n00:00:00,500 --> 00:00:01,500\nHello world.\n\n"));
        assert!(srt.contains("2\n00:00:02,000 --> 00:00:03,000\n你好。\n\n"));
        let vtt = build_vtt(&cues);
        assert!(vtt.starts_with("WEBVTT\n\n"));
        assert!(vtt.contains("00:00:00.500 --> 00:00:01.500\nHello world.\n\n"));
    }

    #[test]
    fn cues_split_long_text_by_length_and_duration() {
        let words: Vec<tinyasr::Word> = (0..30)
            .map(|i| w("字", i as f32 * 0.4, i as f32 * 0.4 + 0.3, true))
            .collect();
        let cues = build_cues(&words);
        assert!(cues.len() > 1);
        for c in &cues {
            assert!(c.text.chars().count() <= CUE_MAX_CHARS);
            assert!(c.end - c.start <= CUE_MAX_SECS + 1e-3);
        }
        let joined: String = cues.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(joined.chars().count(), 30);
    }

    #[test]
    fn word_char_spans_align_with_transcript() {
        let words = vec![
            w("Hello", 0.1, 0.4, false),
            w("world", 0.5, 0.9, false),
            w("你好", 1.0, 1.4, true),
            w("。", 1.4, 1.6, true),
        ];
        let text = join_words(&words);
        let captions = vec![Caption { start: 0.1, end: 1.6, text: text.clone() }];
        let spans = word_char_spans(&captions, &words);
        assert_eq!(spans.len(), 4);
        assert_eq!(&text[char_to_byte(&text, spans[0].0)..char_to_byte(&text, spans[0].1)], "Hello");
        assert_eq!(&text[char_to_byte(&text, spans[1].0)..char_to_byte(&text, spans[1].1)], "world");
        assert_eq!(&text[char_to_byte(&text, spans[2].0)..char_to_byte(&text, spans[2].1)], "你好");
        assert_eq!(&text[char_to_byte(&text, spans[3].0)..char_to_byte(&text, spans[3].1)], "。");
    }

    #[test]
    fn word_char_spans_across_captions_and_imports() {
        let c1 = "你好，世界。";
        let c2 = "這是測試";
        let w1 = timed_char_words(c1, 0.0, 3.0);
        let w2 = timed_char_words(c2, 3.0, 5.0);
        let mut words = w1;
        words.extend(w2);
        let captions = vec![
            Caption { start: 0.0, end: 3.0, text: c1.to_string() },
            Caption { start: 3.0, end: 5.0, text: c2.to_string() },
        ];
        let text = format!("{c1}\n{c2}");
        let spans = word_char_spans(&captions, &words);
        assert_eq!(spans.len(), c1.chars().count() + c2.chars().count());
        for (a, b, _, _) in &spans {
            assert_eq!(b - a, 1);
            assert!(*a < text.chars().count());
        }
        assert_eq!(&text[char_to_byte(&text, spans[0].0)..char_to_byte(&text, spans[0].1)], "你");
        assert_eq!(&text[char_to_byte(&text, spans[c1.chars().count()].0)..char_to_byte(&text, spans[c1.chars().count()].1)], "這");
    }

    #[test]
    fn parse_srt_handles_bom_and_preserves_cue_timestamps() {
        let raw = "\u{feff}1\r\n00:00:04,320 --> 00:00:10,5\r\n第一句字幕\r\n\r\n2\r\n00:00:10,480 --> 00:00:12,05\r\n第二句字幕\r\n";
        let (captions, _words, _lang) = parse_srt(raw);
        assert_eq!(captions.len(), 2);
        assert!((captions[0].start - 4.32).abs() < 1e-3);
        assert!((captions[0].end - 10.5).abs() < 1e-3);
        assert_eq!(captions[0].text, "第一句字幕");
        assert!((captions[1].start - 10.48).abs() < 1e-3);
        assert!((captions[1].end - 12.05).abs() < 1e-3);
        assert_eq!(captions[1].text, "第二句字幕");
    }
}
