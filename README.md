# EchoDock 會議記錄

EchoDock 是以 Rust 撰寫的 Windows 桌面會議記錄應用：擷取麥克風、即時產生逐字稿、自動分段，並可匯出 TXT / SRT / VTT。所有語音辨識都在**本機**完成，不外送音訊。它整合了輕量語音辨識（TinyASR）與 SAPI 5 自然語音朗讀，提供全文朗讀、句子高亮、配音音檔匯出，以及錄音回放與逐字稿雙向同步等完整能力。

> 本專案基於 [tinyasr](https://github.com/dkaraush/tinyasr)（Apache-2.0 授權）打造。

## 目錄（中文）

- [功能](#-功能)
- [系統需求](#-系統需求)
- [安裝](#-安裝)
- [使用說明](#-使用說明)
- [設定與資料儲存](#-設定與資料儲存)
- [專案架構](#-專案架構)
- [建構](#-建構)
- [授權](#-授權)
- [致謝](#-致謝)
- 跳到 [English version](#echodock-meeting-transcriber)

## ✦ 功能

- **即時逐字稿**：邊說邊串流顯示未定案文字，自動分段、標點、大小寫與換行；所有處理在本機完成。
- **多語言**：支援繁體中文、簡體中文、英文（含即時語言切換）。
- **簡繁轉換**：一鍵把逐字稿在簡體與繁體間互轉。
- **匯入 / 匯出逐字稿**：支援匯出與匯入純文字（TXT）、字幕（SRT / WebVTT）；匯入時會去除 UTF-8 BOM、正確解析毫秒位數，並保留原始每條字幕 cue 的起訖時間。
- **全文朗讀**：以本機 Windows SAPI 5 自然語音朗讀整份逐字稿，**逐句高亮**並自動捲動，可隨時停止。
- **選取朗讀**：選取逐字稿中的文字即可朗讀該區域。
- **配音音檔匯出（內建純 Rust Edge TTS）**：無需安裝外部 `edge-tts` 命令列工具，直接透過 WebSocket 呼叫 Edge TTS 線上服務並將逐字稿合成為 `24 kHz / 單聲道 / 16-bit PCM WAV`：
  - 內建 `Sec-MS-GEC v2` 權杖計算、HTTP `Date` 時鐘偏差自動校正與失敗重試退避機制。
  - 自動清理 HTML/ASS 標籤、內嵌時間戳與特殊符號（保留自然停頓標點），並依每批 `<= 950` 字元安全分段送出。
  - 依 `WordBoundary` 時間標記切段並**精準對齊字幕時間軸**；單句語音略長時自動套用 **WSOLA 不變調加速**（上限 `1.5x`，預留 `35ms` 間隙）。
  - 匯入字幕時直接保留每條原始 cue 的時間節奏；麥克風錄音時則依 ASR 詞級時間戳切段對齊。
  - 於背景執行緒非同步執行並即時顯示分段進度，完成後彈出對話框提示輸出路徑與對齊統計；匯出會將朗讀下拉選單所選語音名稱對應至最接近的 Edge TTS Neural 語音（非直接錄製本機 SAPI 角色）。
- **錄音回放同步**：錄音時同步保存 WAV，也可「匯入錄音音頻」；播放時逐字稿**逐字高亮並自動捲動**，點擊某字即可從該字開始朗讀或跳播對應錄音。
- **可調整介面**：字型、字級、行距、字距皆可調，且會**記憶設定**，下次啟動不重設。
- **多語言介面**：安裝程式與應用程式介面支援繁體中文、簡體中文、英文，依系統語言自動切換。
- **版本提示與自動升級**：「逐字稿」旁顯示目前版本；當倉庫發布新版本時會出現小徽章，點擊並確認後即自動下載、安裝並重新啟動，過程不彈出干擾視窗。

## ✦ v0.5.7 更新內容

- **全新內建純 Rust Edge TTS 配音引擎**（[edge_tts.rs](windows_app/src/edge_tts.rs)）：完全移除對外部 `edge-tts` Python CLI 的依賴，直接於應用程式內透過 WebSocket 合成 WAV，並移植 `srt-edge-tts` 的完整時間對齊管線（`Sec-MS-GEC v2` DRM、時鐘偏差校正、`<= 950` 字分段、`symphonia` MP3 解碼、`WordBoundary` 切段、WSOLA 不變調加速對齊、`hound` 24 kHz WAV 寫入）。
- **精準配合字幕時間節奏**：新增 `has_imported_cues` 標記，匯入 SRT / VTT / TXT 字幕後直接保留每條原始 cue 的起訖時間；麥克風錄音則使用詞級時間戳切出句段。
- **背景非同步匯出**：匯出配音 WAV 改於背景執行緒執行，避免介面卡頓，並在狀態列顯示目前批次進度與完成統計（句數、批數、片段數、自動加速／順延段數）。
- **語音名稱自動對應**：自動將下拉選單所選的 SAPI / NaturalVoice 語音對應到 Edge TTS Neural 語音（如 `Microsoft Xiaoxiao` → `zh-CN-XiaoxiaoNeural`、`HsiaoChen` → `zh-TW-HsiaoChenNeural`、`Yunxi` → `zh-CN-YunxiNeural`）。
- **字幕匯入解析修正**：`parse_srt` / `parse_vtt` / `parse_txt` 新增去除 UTF-8 BOM、忽略 WebVTT 行尾座標，並修正 `parse_timestamp` 正確解析 1 / 2 / 3 位毫秒數字。
- **多語系對話框修正**：補齊 `i18n.rs` 中漏接的 `tts.voiceover_exported_title`、`tts.voiceover_exported_msg`、`tts.edge_tts_generating` 等 5 個鍵，解決配音完成對話框顯示原始鍵名的問題；並修正簡體中文語系中混用繁體的提示文字。
- **程式碼清理**：移除先前殘留且無法編譯的舊版 `edge-tts` CLI 呼叫與 WAV 合併程式碼。

## ✦ 系統需求

- Windows 10 / 11（64 位元）
- 麥克風與喇叭
- 約 75 MB 的模型資料（隨附於 `models/` 目錄）
- 若要用「自然語音」朗讀，需系統安裝 [NaturalVoiceSAPIAdapter](https://github.com/kazzida/NaturalVoiceSAPIAdapter) 或等值元件；否則會用系統預設 SAPI 語音

## ✦ 安裝

1. 從 GitHub 的 **Releases** 下載 `EchoDock-0.5.7-setup.exe`（安裝包）並執行安裝。
   - 安裝時會顯示**免責聲明與使用條款**，需同意後才能繼續。
   - 安裝程式介面依系統語言自動顯示繁體中文、簡體中文或英文（其他語系預設英文）。
   - 可選擇是否建立桌面與開始功能表捷徑。
2. 首次啟動會再次顯示條款，同意後才進入主畫面。

> 發佈包內的 `EchoDock.exe` 與同層的 `models/` 目錄不可分離；模型放在執行檔同層的 `models/` 才會被載入。

## ✦ 使用說明

- **開始 / 停止錄音**：頂部工具列按鈕。錄音中即時顯示未定案文字。
- **語言**：切換後會自動載入對應模型；對已定案內容可用「簡→繁」「繁→簡」轉換。
- **逐字稿工具列**：
  - 「儲存逐字稿」：選擇 TXT / SRT / VTT 匯出。
  - 「清除逐字稿」：清空目前內容。
  - 「字體 / 字級」：調整顯示，修改會自動記住。
- **朗讀列**：
  - 「朗讀選取」：唸目前選取的文字（無選取時停用）。
  - 「朗讀全文」：逐句唸整份逐字稿並高亮當前句。
  - 「停止朗讀」：停止目前朗讀。
  - 語音下拉：選擇系統預設或自然語音。
- **回放列**：
  - 「播放 / 暫停 / 停止」：播放錄音。
  - 逐字稿上**點擊某字**：從該字開始朗讀，並同步定位錄音進度；播放中點擊則跳播到該字。
  - 播放中，逐字稿會逐字高亮目前正在唸的字並自動捲動。
- **右鍵逐字稿**：複製選取文字、複製全部、朗讀選取文字、從此處的字開始朗讀／播放。

## ✦ 設定與資料儲存

| 項目 | 路徑 |
|---|---|
| 字型、字級、朗讀語音等設定 | `%APPDATA%\EchoDock\settings.json` |
| 錄音 WAV 檔 | `%APPDATA%\EchoDock\recordings\` |

設定為 JSON，可直接編輯；欄位含 `font_family`、`font_size`、`voice_id`。

## ✦ 專案架構

```
EchoDock/
├─ src/                # tinyasr 語音辨識核心（上游）
├─ include/            # tinyasr / tinylid C 語言介面
├─ models/             # 量化 INT4 Zipformer 模型（.gz）
├─ web/               # WebAssembly 示範
└─ windows_app/        # 本專案：EchoDock 桌面應用
   └─ src/
      ├─ main.rs       # 介面與逐字稿 / 朗讀 / 回放 / 配音匯出 UI
      ├─ worker.rs     # 麥克風擷取與串流轉錄執行緒
      ├─ edge_tts.rs   # 純 Rust Edge TTS 合成、WordBoundary 對齊與 WAV 匯出
      ├─ tts.rs        # SAPI 5 系統朗讀
      ├─ playback.rs   # WAV 讀寫與播放控制
      ├─ fonts.rs      # 系統字型列舉、簡繁轉換
      ├─ i18n.rs       # 多語言翻譯模組
      └─ updater.rs    # 版本檢查與自動升級
```

- **執行緒模型**：音訊與 ASR 全在獨立工作執行緒（`worker.rs`），TTS 朗讀另有一條 COM 執行緒（`tts.rs`），UI 在主執行緒，互不阻塞。
- **模型**：`models/` 內為壓縮（`.gz`）的 Zipformer INT4 模型、Silero VAD、tinylid 語言識別與 tinypar 段落模型，啟動時解壓到記憶體。

## ✦ 建構

```bash
cd windows_app
cargo build --release
```

產物在 `windows_app/target/release/EchoDock.exe`。執行時需在旁邊放置 `models/` 目錄。

測試：

```bash
cargo test --release
```

## ✦ 授權

本專案授權條款詳見 [LICENSE.md](LICENSE.md)，包含免責聲明與使用條款。核心語音辨識元件 [tinyasr](https://github.com/dkaraush/tinyasr) 採用 Apache-2.0 授權，模型資料採用 Apache-2.0（詳見其授權說明）。

## ✦ 致謝

本專案能運作，感謝以下開源專案與資源：

| 專案 | 用途 | 授權 |
|---|---|---|
| [tinyasr](https://github.com/dkaraush/tinyasr) | 輕量多語言語音辨識核心與量化 Zipformer 模型 | Apache-2.0 |
| [Silero VAD](https://github.com/snakers4/silero-vad) | 語音活動偵測（內建於 tinyasr） | MIT |
| tinylid / tinypar | 語言識別與段落切斷模型（內建於 tinyasr） | Apache-2.0 |
| [egui / eframe](https://github.com/emilc/egui) | Rust GUI 框架 | MIT / Apache-2.0 |
| [cpal](https://github.com/rustypoint/cpal) | 跨平台音訊 I/O | MIT |
| [NaturalVoiceSAPIAdapter](https://github.com/kazzida/NaturalVoiceSAPIAdapter) | SAPI 5 自然語音適配器（選用） | MIT |
| [Windows crate](https://github.com/microsoft/windows-rs) | Windows API 綁定（DirectWrite、SAPI、COM） | MIT / Apache-2.0 |

---

# EchoDock Meeting Transcriber

EchoDock is a Windows desktop meeting-transcription app written in Rust: it captures microphone audio, produces a live transcript with automatic paragraphing, and can export TXT / SRT / VTT. All speech recognition happens **on-device** — no audio is sent anywhere. It pairs a lightweight recognizer (TinyASR) with SAPI 5 natural-speech output, offering full-text read-aloud with sentence highlighting, voiced narration export, and two-way sync between recorded audio and the transcript.

> This project is built on [tinyasr](https://github.com/dkaraush/tinyasr) (Apache-2.0).

## Contents (English)

- [Features](#-features-1)
- [System requirements](#-system-requirements-1)
- [Installation](#-installation-1)
- [Usage](#-usage-1)
- [Settings & data storage](#-settings--data-storage)
- [Project layout](#-project-layout-1)
- [Building](#-building-1)
- [License](#-license-1)
- [Acknowledgements](#-acknowledgements-1)
- 跳到 [中文版](#-功能)

## ✦ Features

- **Live transcript**: transcribe as you speak, with automatic paragraphing, punctuation, and capitalization — all on-device.
- **Multilingual**: Traditional Chinese, Simplified Chinese, and English, with on-the-fly language switching.
- **Simplified ⇄ Traditional**: one-click conversion of the transcript.
- **Import / Export transcripts**: export and import plain text (TXT) and subtitles (SRT / WebVTT); imports strip UTF-8 BOM, parse milliseconds accurately, and preserve each cue's original timing.
- **Full-text read-aloud**: read the whole transcript with local Windows SAPI 5 natural voices, **highlighting** each sentence and auto-scrolling; stop anytime.
- **Read selection**: read just the selected region of the transcript.
- **Voiced narration export (built-in pure-Rust Edge TTS)**: synthesizes the transcript directly to `24 kHz / mono / 16-bit PCM WAV` over WebSocket without requiring the external `edge-tts` CLI:
  - Built-in `Sec-MS-GEC v2` token generation, HTTP `Date` clock-skew auto-adjustment, and retry backoff.
  - Cleans HTML/ASS tags, embedded timestamps, and special symbols while keeping natural pause punctuation; chunks safely at `<= 950` chars per request.
  - Slices audio with `WordBoundary` metadata and **aligns clips to subtitle timestamps**, applying pitch-preserving **WSOLA speed-up** (up to `1.5x`, `35ms` safety gap) when a clip exceeds its window.
  - Preserves exact cue timings for imported SRT / VTT / TXT files, and uses ASR word-level timestamps for live microphone recordings.
  - Runs asynchronously on a background thread with progress updates and a summary dialog; maps the selected dropdown voice name to the closest Edge TTS Neural voice (does not capture local SAPI voice audio directly).
- **Audio playback sync**: recordings are saved as WAV while transcribing, and external WAV files can be imported; during playback the transcript **highlights and scrolls** with the audio, and clicking a word jumps to it.
- **Adjustable UI**: font, size, line and letter spacing are all adjustable and **persisted** across launches.
- **Multilingual UI**: installer and app UI support Traditional Chinese, Simplified Chinese, and English; auto-detects system language.

## ✦ What's New in v0.5.7

- **Pure-Rust Edge TTS exporter** (`windows_app/src/edge_tts.rs`): removed the external `edge-tts` CLI dependency and ported the full `srt-edge-tts` pipeline (`Sec-MS-GEC v2` DRM, clock-skew adjustment, `<= 950`-char chunking, `symphonia` MP3 decoding, `WordBoundary` slicing, pitch-preserving WSOLA time-alignment, `hound` 24 kHz WAV writer).
- **Exact subtitle timing preservation**: added `has_imported_cues` so imported SRT / VTT / TXT cues retain their original start/end timestamps during WAV export, while microphone recordings use word-level ASR cues.
- **Non-blocking background export**: displays per-chunk progress and final alignment stats (cues, chunks, clips, sped-up/overlapped counts) without freezing the UI.
- **Voice name mapping**: maps selected SAPI / NaturalVoice names to Edge TTS Neural voices (e.g., `Microsoft Xiaoxiao` → `zh-CN-XiaoxiaoNeural`).
- **Subtitle import fixes**: stripped UTF-8 BOM, ignored trailing WebVTT cue settings, and fixed `parse_timestamp` for 1/2/3-digit milliseconds.
- **i18n dialog fixes**: wired up 5 missing `tts.*` keys (`voiceover_exported_title`, `voiceover_exported_msg`, `edge_tts_generating`, `edge_tts_available`, `edge_tts_unavailable`) in `i18n.rs`, and fixed Traditional Chinese wording in `zh-Hans.json`.

## ✦ System requirements

- Windows 10 / 11 (64-bit)
- A microphone and speakers
- About 75 MB of model data (shipped in `models/`)
- For "natural voices" in read-aloud, install [NaturalVoiceSAPIAdapter](https://github.com/kazzida/NaturalVoiceSAPIAdapter) or equivalent; otherwise the default system SAPI voice is used

## ✦ Installation

1. Download `EchoDock-0.5.7-setup.exe` (installer) from GitHub **Releases**, and run it.
   - Setup shows a **disclaimer and terms of use** that you must accept to continue.
   - Installer UI follows system locale: Traditional Chinese, Simplified Chinese, or English (other languages default to English).
2. On first launch the terms are shown again; the app proceeds only after you accept.

> The `EchoDock.exe` in the release package must stay next to its `models/` folder; models are only loaded from `models/` in the same directory as the executable.

## ✦ Usage

- **Start / Stop recording**: buttons in the top toolbar; partial text appears live while recording.
- **Language**: switching loads the matching model; use 「简→繁」/「繁→简」 to convert already-committed text.
- **Transcript toolbar**:
  - Save transcript: choose TXT / SRT / VTT export.
  - Clear transcript: clear current content.
  - Font / Size: adjust display; changes are remembered.
- **Read-aloud row**:
  - "Read selection": speak the current selection (disabled when nothing is selected).
  - "Read all": speak the whole transcript sentence by sentence, highlighting the current one.
  - "Stop": stop the current read-aloud.
  - Voice dropdown: pick the system default or a natural voice.
- **Playback row**:
  - Play / Pause / Stop the recording.
  - Click a transcript segment to jump playback to its start.
  - While playing, the transcript auto-highlights and scrolls to the current segment.
- **Right-click the transcript**: copy selection, copy all, read the selected text.

## ✦ Settings & data storage

| Item | Path |
|---|---|
| Font, size, voice and other settings | `%APPDATA%\EchoDock\settings.json` |
| Recorded WAV files | `%APPDATA%\EchoDock\recordings\` |

Settings are JSON and can be edited directly; fields include `font_family`, `font_size`, and `voice_id`.

## ✦ Project layout

```
EchoDock/
├─ src/                # tinyasr speech-recognition core (upstream)
├─ include/            # tinyasr / tinylid C API
├─ models/             # quantized INT4 Zipformer models (.gz)
├─ web/                # WebAssembly demo
└─ windows_app/        # this project: the EchoDock desktop app
   └─ src/
      ├─ main.rs       # UI: transcript / read-aloud / playback / export
      ├─ worker.rs     # mic capture & streaming transcription thread
      ├─ edge_tts.rs   # pure-Rust Edge TTS synthesis, alignment & WAV export
      ├─ tts.rs        # SAPI 5 system read-aloud
      ├─ playback.rs   # WAV read/write & playback control
      ├─ fonts.rs      # system font enumeration, simplified⇄traditional
      ├─ i18n.rs       # multilingual translation module
      └─ updater.rs    # update check & silent installer launcher
```

- **Threading model**: audio and ASR run on a dedicated worker thread (`worker.rs`), TTS read-aloud on a separate COM thread (`tts.rs`), and the UI on the main thread — they do not block each other.
- **Models**: `models/` holds gzip-compressed Zipformer INT4 models plus Silero VAD, tinylid language ID, and tinypar paragraph models, decompressed into memory at startup.

## ✦ Building

```bash
cd windows_app
cargo build --release
```

Output: `windows_app/target/release/EchoDock.exe`. Place a `models/` directory next to it to run.

Tests:

```bash
cargo test --release
```

## ✦ License

Full license terms, including the disclaimer and terms of use, are in [LICENSE.md](LICENSE.md). The core recognizer [tinyasr](https://github.com/dkaraush/tinyasr) is Apache-2.0; the model data is Apache-2.0 (see its license notes).

## ✦ Acknowledgements

This project exists thanks to the following open-source projects and resources:

| Project | Role | License |
|---|---|---|
| [tinyasr](https://github.com/dkaraush/tinyasr) | lightweight multilingual ASR core & quantized Zipformer models | Apache-2.0 |
| [Silero VAD](https://github.com/snakers4/silero-vad) | voice activity detection (built into tinyasr) | MIT |
| tinylid / tinypar | language ID & paragraph models (built into tinyasr) | Apache-2.0 |
| [egui / eframe](https://github.com/emilc/egui) | Rust GUI framework | MIT / Apache-2.0 |
| [cpal](https://github.com/rustypoint/cpal) | cross-platform audio I/O | MIT |
| [NaturalVoiceSAPIAdapter](https://github.com/kazzida/NaturalVoiceSAPIAdapter) | SAPI 5 natural-voice adapter (optional) | MIT |
| [Windows crate](https://github.com/microsoft/windows-rs) | Windows API bindings (DirectWrite, SAPI, COM) | MIT / Apache-2.0 |
