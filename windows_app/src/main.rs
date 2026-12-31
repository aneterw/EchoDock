// Windows 桌面版：EchoDock 會議記錄應用
// 純 Rust：eframe/egui 介面 + cpal 麥克風 + tinyasr 庫（本機端，不外送音訊）

// release 建置時隱藏主控台視窗（debug 保留以便看 log）
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui;
use std::path::PathBuf;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

mod fonts;
mod worker;

const TRANSCRIPT_FAMILY: &str = "transcript";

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

    models_dir: PathBuf,
    scroll_bottom: bool,
    /// 逐字稿捲動位置（用於拖曳選取文字到視窗邊緣時自動捲動）
    scroll_offset: f32,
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
        // 字型：egui 預設字型不含 CJK，需載入 Windows 系統中文字型
        let font_entries = fonts::enumerate_system_fonts();
        apply_fonts(&cc.egui_ctx, None);

        let (cmd_tx, cmd_rx) = mpsc::channel();
        let (evt_tx, evt_rx) = mpsc::channel();

        // 模型資料夾：執行檔同層的 models/
        let models_dir = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
            .unwrap_or_else(|| PathBuf::from("."))
            .join("models");

        let languages = vec![
            ("zh-Hant".to_string(), "繁體中文".to_string()),
            ("zh-Hans".to_string(), "簡體中文".to_string()),
            ("en".to_string(), "English".to_string()),
        ];

        let mut app = Self {
            cmd_tx,
            evt_rx,
            worker: None,
            lang: "zh-Hant".to_string(),
            sent_lang: "zh-Hant".to_string(),
            languages,
            is_recording: false,
            status: "待機".to_string(),
            rec_started: None,
            captions: Vec::new(),
            words: Vec::new(),
            partial: String::new(),
            font_entries,
            font_choice: None,
            font_size: 18.0,
            models_dir,
            scroll_bottom: false,
            scroll_offset: 0.0,
        };

        // 啟動音訊 + ASR 工作者執行緒
        let handle = worker::start_worker(cmd_rx, evt_tx, app.models_dir.clone());
        app.worker = Some(handle);

        app
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // 排空所有 ASR 事件
        while let Ok(evt) = self.evt_rx.try_recv() {
            match evt {
                Evt::Status(s) => self.status = s,
                Evt::Partial(s) => self.partial = s,
                Evt::Commit { text, start, end, words } => {
                    self.captions.push(Caption { start, end, text });
                    self.words.extend(words);
                    self.scroll_bottom = true;
                }
                Evt::Replace { start, end, text, words } => {
                    // tinypar 全文重新排版：取代所有已定案內容
                    self.captions.clear();
                    self.captions.push(Caption { start, end, text });
                    self.words = words;
                    self.scroll_bottom = true;
                    ctx.data_mut(|d| {
                        d.insert_temp(egui::Id::new("last_selection"), String::new());
                        d.insert_temp(egui::Id::new("last_selection_range"), (0usize, 0usize));
                    });
                }
                Evt::Error(s) => {
                    self.status = format!("錯誤：{s}");
                    self.is_recording = false;
                }
            }
        }

        egui::TopBottomPanel::top("toolbar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading("EchoDock 會議記錄（本機端）");
                ui.separator();
                ui.label("語言：");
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
                    let _ = self.cmd_tx.send(Cmd::SetLang(self.lang.clone()));
                }
                ui.separator();
                let btn = if self.is_recording {
                    egui::Button::new("⏹ 停止錄音").fill(egui::Color32::from_rgb(200, 60, 60))
                } else {
                    egui::Button::new("▶ 開始錄音").fill(egui::Color32::from_rgb(60, 140, 60))
                };
                if ui.add(btn).clicked() {
                    if self.is_recording {
                        let _ = self.cmd_tx.send(Cmd::Stop);
                        self.is_recording = false;
                        self.status = "停止中...".to_string();
                    } else {
                        self.partial.clear();
                        self.rec_started = Some(Instant::now());
                        let _ = self.cmd_tx.send(Cmd::Start);
                        self.is_recording = true;
                        self.status = "聆聽中……".to_string();
                    }
                }
                ui.separator();
                ui.label(&self.status);
            });
        });

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.heading("逐字稿");
            ui.horizontal_wrapped(|ui| {
                if ui.button("💾 儲存逐字稿 (TXT / SRT / VTT)").clicked() {
                    self.export_transcript();
                }
                if ui.button("🗑 清除逐字稿").clicked() {
                    self.captions.clear();
                    self.words.clear();
                    self.partial.clear();
                    ui.data_mut(|d| {
                        d.insert_temp(egui::Id::new("last_selection"), String::new());
                        d.insert_temp(egui::Id::new("last_selection_range"), (0usize, 0usize));
                    });
                }
                ui.separator();
                ui.label("字體：");
                let current_font = self
                    .font_choice
                    .and_then(|i| self.font_entries.get(i))
                    .map(|f| f.family.clone())
                    .unwrap_or_else(|| "預設".to_string());
                let mut choice = self.font_choice;
                egui::ComboBox::from_id_salt("font")
                    .selected_text(current_font)
                    .width(220.0)
                    .height(360.0)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut choice, None, "預設");
                        for (i, f) in self.font_entries.iter().enumerate() {
                            ui.selectable_value(&mut choice, Some(i), &f.family);
                        }
                    });
                if choice != self.font_choice {
                    self.font_choice = choice;
                    apply_fonts(ctx, self.font_choice.and_then(|i| self.font_entries.get(i)));
                }
                ui.separator();
                ui.label("字級：");
                if ui.button("A-").clicked() {
                    self.font_size = (self.font_size - 2.0).max(10.0);
                }
                ui.label(format!("{:.0}", self.font_size));
                if ui.button("A+").clicked() {
                    self.font_size = (self.font_size + 2.0).min(48.0);
                }
                ui.separator();
                if ui.button("簡→繁").clicked() {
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
                if ui.button("繁→簡").clicked() {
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
            ui.separator();
            let tfont = transcript_font(self.font_size);
            // 整份逐字稿組成單一文字區，才能跨行選取與右鍵複製
            let mut transcript_text = String::new();
            for (i, c) in self.captions.iter().enumerate() {
                if i > 0 {
                    transcript_text.push('\n');
                }
                transcript_text.push_str(&c.text);
            }
            let mut scroll_to_bottom = false;
            if self.scroll_bottom && !transcript_text.is_empty() {
                scroll_to_bottom = true;
                self.scroll_bottom = false;
            }
            let mut edit_text = transcript_text.clone();
            let scroll_out = egui::ScrollArea::vertical()
                .id_salt("transcript")
                .auto_shrink([false; 2])
                .drag_to_scroll(false)
                .vertical_scroll_offset(self.scroll_offset)
                .show(ui, |ui| {
                    let out = egui::TextEdit::multiline(&mut edit_text)
                        .id_salt("transcript_edit")
                        .font(tfont.clone())
                        .frame(false)
                        .margin(egui::Margin::same(0.0))
                        .desired_width(f32::INFINITY)
                        .desired_rows(1)
                        .show(ui);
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
                        if ui.button("📋 複製選取文字").clicked() {
                            let to_copy = selected.clone().or_else(|| {
                                ui.data(|d| d.get_temp::<String>(egui::Id::new("last_selection")))
                            });
                            if let Some(s) = to_copy {
                                ui.ctx().copy_text(s);
                            }
                            ui.close_menu();
                        }
                        if ui.button("📋 複製全部逐字稿").clicked() {
                            ui.ctx().copy_text(transcript_text.clone());
                            ui.close_menu();
                        }
                    });
                    out.response
                });
            self.scroll_offset = scroll_out.state.offset.y;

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

            ui.separator();
            ui.heading("即時（未定案）");
            ui.label(egui::RichText::new(&self.partial).font(tfont.clone()));
        });

        // 持續重繪以顯示即時 partial
        ctx.request_repaint_after(Duration::from_millis(150));
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) {
        let _ = self.cmd_tx.send(Cmd::Quit);
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}

impl App {
    fn export_transcript(&self) {
        if self.captions.is_empty() {
            return;
        }
        let Some(path) = rfd::FileDialog::new()
            .add_filter("逐字稿文字 (*.txt)", &["txt"])
            .add_filter("字幕 SRT (*.srt)", &["srt"])
            .add_filter("字幕 WebVTT (*.vtt)", &["vtt"])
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
            eprintln!("匯出失敗：{e}");
        }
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
    text.push_str("# EchoDock 會議逐字稿\n");
    text.push_str(&format!("語言：{}\n\n", lang));
    for c in captions {
        text.push_str(&format!("{}\n", c.text));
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
    let mut viewport = egui::ViewportBuilder::default()
        .with_inner_size([1000.0, 700.0])
        .with_title("EchoDock 會議記錄");
    if let Some(icon) = load_window_icon() {
        viewport = viewport.with_icon(icon);
    }
    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };
    eframe::run_native(
        "EchoDock 會議記錄",
        options,
        Box::new(|cc| Ok(Box::new(App::new(cc)))),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
