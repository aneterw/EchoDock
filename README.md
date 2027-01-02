# EchoDock 會議記錄 / EchoDock Meeting Transcriber

[🇹🇼 繁體中文](#echodock-會議記錄) | [🇺🇸 English](#echodock-meeting-transcriber)

---

## EchoDock 會議記錄

EchoDock 是以 Rust 撰寫的 Windows 桌面會議記錄應用程式：擷取麥克風音訊、即時產生逐字稿、自動分段，並可匯出 TXT / SRT / VTT。所有語音辨識都在**本機**完成，不外送音訊。它整合了輕量語音辨識（TinyASR）與 SAPI 5 自然語音朗讀，提供全文朗讀、句子高亮、配音音檔匯出，以及錄音回放與逐字稿雙向同步等完整能力。

> 本專案基於 [tinyasr](https://github.com/dkaraush/tinyasr)（Apache-2.0 授權）打造。

---

## 目錄（中文）

- [專案簡介](#echodock-會議記錄)
- [功能詳細說明](#-功能詳細說明)
- [AI 摘要（第三方大語言模型）](#-ai-摘要第三方大語言模型)
- [系統需求](#-系統需求)
- [安裝](#-安裝)
- [使用說明](#-使用說明)
- [設定與資料儲存](#-設定與資料儲存)
- [專案架構](#-專案架構)
- [建構](#-建構)
- [授權](#-授權)
- [致謝](#-致謝)
- [跳到 English version](#echodock-meeting-transcriber)

---

## ✦ 功能詳細說明

### 即時逐字稿
邊說邊串流顯示未定案文字，自動分段、標點、大小寫與換行；所有處理在本機完成，不依賴雲端語音辨識服務。

### 多語言支援
支援繁體中文、簡體中文、英文，含即時語言切換。切換語言後會自動載入對應的語音辨識模型。

### 簡繁轉換
一鍵把逐字稿在簡體與繁體間互轉，適用於已定案內容。

### AI 摘要中英文切換
提供「產生中文摘要」與「產生英文摘要」兩個獨立按鈕，分別使用對應的系統提示詞，摘要語言更精準。

### 摘要簡繁轉換
摘要結果對話框新增「簡→繁」「繁→簡」按鈕，可直接轉換摘要內容的簡繁體。

### 匯入 / 匯出逐字稿
支援匯出與匯入純文字（TXT）和字幕（SRT / WebVTT）。匯入時會去除 UTF-8 BOM、正確解析毫秒位數，並保留原始每條字幕 cue 的起訖時間。

### 全文朗讀
以本機 Windows SAPI 5 自然語音朗讀整份逐字稿，**逐句高亮**並自動捲動，可隨時停止。

### 選取朗讀
選取逐字稿中的文字即可朗讀該區域。

### 配音音檔匯出（內建純 Rust Edge TTS）
無需安裝外部 `edge-tts` 命令列工具，直接透過 WebSocket 呼叫 Edge TTS 線上服務並將逐字稿合成為 `24 kHz / 單聲道 / 16-bit PCM WAV`：

- 內建 `Sec-MS-GEC v2` 權杖計算、HTTP `Date` 時鐘偏差自動校正與失敗重試退避機制。
- 自動清理 HTML/ASS 標籤、內嵌時間戳與特殊符號（保留自然停頓標點），並依每批 `<= 950` 字元安全分段送出。
- 依 `WordBoundary` 時間標記切段並**精準對齊字幕時間軸**；單句語音略長時自動套用 **WSOLA 不變調加速**（上限 `1.5x`，預留 `35ms` 間隙）。
- 匯入字幕時直接保留每條原始 cue 的時間節奏；麥克風錄音時則依 ASR 詞級時間戳切段對齊。
- 於背景執行緒非同步執行並即時顯示分段進度，完成後彈出對話框提示輸出路徑與對齊統計；匯出會將朗讀下拉選單所選語音名稱對應至最接近的 Edge TTS Neural 語音。

### 錄音回放同步
錄音時同步保存 WAV，也可「匯入錄音音頻」；播放時逐字稿**逐字高亮並自動捲動**，點擊某字即可從該字開始朗讀或跳播對應錄音。

### 可調整介面
字型、字級、行距、字距皆可調，且會**記憶設定**，下次啟動不重設。

### 多語言介面
安裝程式與應用程式介面支援繁體中文、簡體中文、英文，依系統語言自動切換。

### 版本提示與自動升級
「逐字稿」旁顯示目前版本；當 GitHub 倉庫發布新版本時會出現小徽章，點擊並確認後即自動下載、安裝並重新啟動，過程不彈出干擾視窗。

---

## ✦ AI 摘要（第三方大語言模型）

EchoDock 的 AI 摘要功能透過第三方大語言模型（LLM）對逐字稿進行摘要與總結。使用者需自行提供 API 金鑰與模型設定，摘要內容由選定的模型產生，EchoDock 僅負責傳輸逐字稿與顯示結果。

### 支援的模型提供商

| 提供商 | 說明 |
|--------|------|
| **OpenAI 相容 API** | 支援 OpenAI 官方 API 與所有 OpenAI 相容的第三方端點（如 Azure OpenAI、OneAPI 等） |
| **Anthropic (Claude)** | 支援 Claude 系列模型，透過 Anthropic API 進行摘要 |
| **Ollama (本地)** | 支援本地運行的 Ollama 模型，適合不想將數據外送的使用者 |
| **自定義 (OpenAI 相容)** | 可自訂 Base URL，對接任何 OpenAI 相容 API 的模型服務 |

### 摘要設定項目

- **模型來源**：選擇 OpenAI、Azure OpenAI、Anthropic、Ollama 或自定義端點
- **Base URL**：模型服務的 API 端點網址
- **API Key**：模型服務的認證金鑰（Ollama 本地模型可不需要）
- **模型名稱**：例如 `gpt-4o`、`claude-3-5-sonnet`、`llama3.1` 等
- **溫度 (Temperature)**：控制摘要的隨機性，建議設為 0.3 左右
- **最大 Token**：摘要回應的最大長度上限

### 摘要輸出格式
AI 摘要會以 Markdown 格式輸出，包含以下章節（視內容決定是否包含）：

- **會議概覽**：會議主題、時間、參與者、會議類型
- **關鍵決策**：會議中做出的重要決定
- **行動項目**：具體任務、負責人、截止日期
- **重點討論**：主要討論話題與觀點摘要
- **後續追蹤**：需要後續跟進的事項

### 操作流程
1. 在設定區塊填入模型提供商、Base URL、API Key 與模型名稱
2. 點擊「產生中文摘要」或「產生英文摘要」
3. 等待模型回應，摘要結果會以對話框顯示
4. 在對話框內可調整字級、複製摘要、匯出為 Markdown 檔案、或朗讀摘要
5. 摘要內容支援「簡→繁」「繁→簡」轉換

---

## ✦ 系統需求

- Windows 10 / 11（64 位元）
- 麥克風與喇叭
- 約 75 MB 的模型資料（隨附於 `models/` 目錄）
- 若要用「自然語音」朗讀，需系統安裝 [NaturalVoiceSAPIAdapter](https://github.com/kazzida/NaturalVoiceSAPIAdapter) 或等值元件；否則會用系統預設 SAPI 語音

---

## ✦ 安裝

1. 從 GitHub 的 **Releases** 下載 `EchoDock-0.6.x-setup.exe`（安裝包）並執行安裝。
   - 安裝時會顯示**免責聲明與使用條款**，需同意後才能繼續。
   - 安裝程式介面依系統語言自動顯示繁體中文、簡體中文或英文（其他語系預設英文）。
   - 可選擇是否建立桌面與開始功能表捷徑。
2. 首次啟動會再次顯示條款，同意後才進入主畫面。

> 發佈包內的 `EchoDock.exe` 與同層的 `models/` 目錄不可分離；模型放在執行檔同層的 `models/` 才會被載入。

---

## ✦ 使用說明

### 錄音與逐字稿
- **開始 / 停止錄音**：頂部工具列按鈕。錄音中即時顯示未定案文字。
- **語言**：切換後會自動載入對應模型；對已定案內容可用「簡→繁」「繁→簡」轉換。
- **儲存逐字稿**：選擇 TXT / SRT / VTT 格式匯出。
- **清除逐字稿**：清空目前內容。
- **字體 / 字級**：調整顯示，修改會自動記住。

### 朗讀
- **朗讀選取**：唸目前選取的文字（無選取時停用）。
- **朗讀全文**：逐句唸整份逐字稿並高亮當前句。
- **停止朗讀**：停止目前朗讀。
- **語音下拉**：選擇系統預設或自然語音。

### AI 摘要
- **產生中文摘要**：以繁體中文產生會議摘要。
- **產生英文摘要**：以英文產生會議摘要。
- **匯出摘要 (MD)**：將摘要匯出為 Markdown 檔案。
- **🔊 朗讀摘要** / **⏹ 停止朗讀**：朗讀摘要內容。
- **簡→繁** / **繁→簡**：在摘要對話框內轉換中文簡繁體。

### 回放
- **播放 / 暫停 / 停止**：播放錄音。
- 逐字稿上**點擊某字**：從該字開始朗讀，並同步定位錄音進度；播放中點擊則跳播到該字。
- 播放中，逐字稿會逐字高亮目前正在唸的字並自動捲動。

### 右鍵選單
複製選取文字、複製全部、朗讀選取文字、從此處的字開始朗讀／播放。

---

## ✦ 設定與資料儲存

| 項目 | 路徑 |
|------|------|
| 字型、字級、朗讀語音等設定 | `%APPDATA%\EchoDock\settings.json` |
| 錄音 WAV 檔 | `%APPDATA%\EchoDock\recordings\` |

設定為 JSON，可直接編輯；欄位含 `font_family`、`font_size`、`voice_id`、`summary_settings`、`window_width`、`window_height` 等。

---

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
      ├─ ai_summary.rs # AI 摘要客戶端（OpenAI / Anthropic / Ollama / Custom）
      └─ updater.rs    # 版本檢查與自動升級
```

- **執行緒模型**：音訊與 ASR 全在獨立工作執行緒（`worker.rs`），TTS 朗讀另有一條 COM 執行緒（`tts.rs`），UI 在主執行緒，互不阻塞。
- **模型**：`models/` 內為壓縮（`.gz`）的 Zipformer INT4 模型、Silero VAD、tinylid 語言識別與 tinypar 段落模型，啟動時解壓到記憶體。

---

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

---

## ✦ 授權

本專案授權條款詳見 [LICENSE.md](LICENSE.md)，包含免責聲明與使用條款。核心語音辨識元件 [tinyasr](https://github.com/dkaraush/tinyasr) 採用 Apache-2.0 授權，模型資料採用 Apache-2.0（詳見其授權說明）。

---

## ✦ 致謝

本專案能運作，感謝以下開源專案與資源：

| 專案 | 用途 | 授權 |
|------|------|------|
| [tinyasr](https://github.com/dkaraush/tinyasr) | 輕量多語言語音辨識核心與量化 Zipformer 模型 | Apache-2.0 |
| [Silero VAD](https://github.com/snakers4/silero-vad) | 語音活動偵測（內建於 tinyasr） | MIT |
| tinylid / tinypar | 語言識別與段落切斷模型（內建於 tinyasr） | Apache-2.0 |
| [egui / eframe](https://github.com/emilc/egui) | Rust GUI 框架 | MIT / Apache-2.0 |
| [cpal](https://github.com/rustypoint/cpal) | 跨平台音訊 I/O | MIT |
| [NaturalVoiceSAPIAdapter](https://github.com/kazzida/NaturalVoiceSAPIAdapter) | SAPI 5 自然語音適配器（選用） | MIT |
| [Windows crate](https://github.com/microsoft/windows-rs) | Windows API 綁定（DirectWrite、SAPI、COM） | MIT / Apache-2.0 |

---

# EchoDock Meeting Transcriber

[🇹🇼 繁體中文](#echodock-會議記錄) | [🇺🇸 English](#echodock-meeting-transcriber)

---

EchoDock is a Windows desktop meeting-transcription app written in Rust: it captures microphone audio, produces a live transcript with automatic paragraphing, and can export TXT / SRT / VTT. All speech recognition happens **on-device** — no audio is sent anywhere. It pairs a lightweight recognizer (TinyASR) with SAPI 5 natural-speech output, offering full-text read-aloud with sentence highlighting, voiced narration export, and two-way sync between recorded audio and the transcript.

> This project is built on [tinyasr](https://github.com/dkaraush/tinyasr) (Apache-2.0).

---

## Contents (English)

- [Project Introduction](#echodock-meeting-transcriber)
- [Feature Details](#-feature-details)
- [AI Summary (Third-Party LLM)](#-ai-summary-third-party-llm)
- [System Requirements](#-system-requirements)
- [Installation](#-installation)
- [Usage](#-usage)
- [Settings & Data Storage](#-settings--data-storage)
- [Project Layout](#-project-layout)
- [Building](#-building)
- [License](#-license)
- [Acknowledgements](#-acknowledgements)
- 跳到 [中文版](#-功能)

---

## ✦ Feature Details

### Live Transcript
Transcribe as you speak, with automatic paragraphing, punctuation, and capitalization — all on-device.

### Multilingual Support
Supports Traditional Chinese, Simplified Chinese, and English, with on-the-fly language switching. Switching language loads the matching ASR model automatically.

### Simplified ⇄ Traditional
One-click conversion of the transcript between Simplified and Traditional Chinese.

### AI Summary in Chinese or English
Separate "Generate Chinese Summary" / "Generate English Summary" buttons, each using its own system prompt for accurate language output.

### Summary Simplified ⇄ Traditional
The summary result dialog adds "Simplified → Traditional" / "Traditional → Simplified" buttons to convert summary content directly.

### Import / Export Transcripts
Export and import plain text (TXT) and subtitles (SRT / WebVTT). Imports strip UTF-8 BOM, parse milliseconds accurately, and preserve each cue's original timing.

### Full-Text Read-Aloud
Read the whole transcript with local Windows SAPI 5 natural voices, **highlighting** each sentence and auto-scrolling; stop anytime.

### Read Selection
Read just the selected region of the transcript.

### Voiced Narration Export (Built-in Pure-Rust Edge TTS)
Synthesizes the transcript directly to `24 kHz / mono / 16-bit PCM WAV` over WebSocket without requiring the external `edge-tts` CLI:

- Built-in `Sec-MS-GEC v2` token generation, HTTP `Date` clock-skew auto-adjustment, and retry backoff.
- Cleans HTML/ASS tags, embedded timestamps, and special symbols while keeping natural pause punctuation; chunks safely at `<= 950` chars per request.
- Slices audio with `WordBoundary` metadata and **aligns clips to subtitle timestamps**, applying pitch-preserving **WSOLA speed-up** (up to `1.5x`, `35ms` safety gap) when a clip exceeds its window.
- Preserves exact cue timings for imported SRT / VTT / TXT files, and uses ASR word-level timestamps for live microphone recordings.
- Runs asynchronously on a background thread with progress updates and a summary dialog; maps the selected dropdown voice name to the closest Edge TTS Neural voice.

### Audio Playback Sync
Recordings are saved as WAV while transcribing, and external WAV files can be imported; during playback the transcript **highlights and scrolls** with the audio, and clicking a word jumps to it.

### Adjustable UI
Font, size, line and letter spacing are all adjustable and **persisted** across launches.

### Multilingual UI
Installer and app UI support Traditional Chinese, Simplified Chinese, and English; auto-detects system language.

### Version Badge & Auto-Update
Current version shown next to "Transcript"; when a new release is published on GitHub, a badge appears. Click and confirm to auto-download, install, and restart — no distracting pop-up windows.

---

## ✦ AI Summary (Third-Party LLM)

EchoDock's AI summary feature summarizes and transcripts via third-party Large Language Models (LLM). Users need to provide their own API keys and model settings. The summary content is generated by the selected model; EchoDock only transmits the transcript and displays the result.

### Supported Model Providers

| Provider | Description |
|----------|-------------|
| **OpenAI Compatible API** | Supports OpenAI official API and all OpenAI-compatible third-party endpoints (e.g., Azure OpenAI, OneAPI, etc.) |
| **Anthropic (Claude)** | Supports Claude series models via Anthropic API |
| **Ollama (Local)** | Supports locally running Ollama models, suitable for users who don't want data sent externally |
| **Custom (OpenAI Compatible)** | Custom Base URL, connect to any OpenAI-compatible API model service |

### Summary Settings

- **Model Provider**: Choose OpenAI, Azure OpenAI, Anthropic, Ollama, or Custom endpoint
- **Base URL**: Model service API endpoint URL
- **API Key**: Authentication key for the model service (Ollama local models may not need it)
- **Model Name**: e.g., `gpt-4o`, `claude-3-5-sonnet`, `llama3.1`, etc.
- **Temperature**: Controls randomness of the summary, recommended around 0.3
- **Max Tokens**: Maximum length of the summary response

### Summary Output Format
AI summary outputs in Markdown format, including the following sections (depending on content):

- **Meeting Overview**: meeting topic, time, participants, meeting type
- **Key Decisions**: important decisions made during the meeting
- **Action Items**: specific tasks, assignees, deadlines
- **Key Discussions**: main discussion topics and viewpoints summary
- **Follow-ups**: items that need follow-up

### Workflow
1. Fill in model provider, Base URL, API Key, and model name in the settings area.
2. Click "Generate Chinese Summary" or "Generate English Summary".
3. Wait for model response; the summary result will be displayed in a dialog.
4. In the dialog, you can adjust font size, copy summary, export as Markdown file, or speak the summary.
5. Summary content supports "Simplified → Traditional" / "Traditional → Simplified" conversion.

---

## ✦ System Requirements

- Windows 10 / 11 (64-bit)
- A microphone and speakers
- About 75 MB of model data (shipped in `models/`)
- For "natural voices" in read-aloud, install [NaturalVoiceSAPIAdapter](https://github.com/kazzida/NaturalVoiceSAPIAdapter) or equivalent; otherwise the default system SAPI voice is used

---

## ✦ Installation

1. Download `EchoDock-0.6.x-setup.exe` (installer) from GitHub **Releases**, and run it.
   - Setup shows a **disclaimer and terms of use** that you must accept to continue.
   - Installer UI follows system locale: Traditional Chinese, Simplified Chinese, or English (other languages default to English).
   - Optionally create desktop and Start Menu shortcuts.
2. On first launch the terms are shown again; the app proceeds only after you accept.

> The `EchoDock.exe` in the release package must stay next to its `models/` folder; models are only loaded from `models/` in the same directory as the executable.

---

## ✦ Usage

### Recording & Transcript
- **Start / Stop recording**: buttons in the top toolbar; partial text appears live while recording.
- **Language**: switching loads the matching model; use Simplified ⇄ Traditional to convert already-committed text.
- **Transcript toolbar**:
  - Save transcript: choose TXT / SRT / VTT export.
  - Clear transcript: clear current content.
  - Font / Size: adjust display; changes are remembered.

### Read-Aloud
- **Read selection**: speak the current selection (disabled when nothing is selected).
- **Read all**: speak the whole transcript sentence by sentence, highlighting the current one.
- **Stop**: stop the current read-aloud.
- **Voice dropdown**: pick the system default or a natural voice.

### AI Summary
- **Generate Chinese Summary**: generate meeting summary in Traditional Chinese.
- **Generate English Summary**: generate meeting summary in English.
- **Export Summary (MD)**: export summary to a Markdown file.
- **🔊 Speak Summary** / **⏹ Stop Speaking**: speak the summary content.
- **Simplified → Traditional** / **Traditional → Simplified**: convert Simplified ⇄ Traditional in the summary dialog.

### Playback
- **Play / Pause / Stop**: play the recording.
- Click a transcript segment to jump playback to its start.
- While playing, the transcript auto-highlights and scrolls to the current segment.

### Right-Click Menu
Copy selection, copy all, read the selected text, read/play from here.

---

## ✦ Settings & Data Storage

| Item | Path |
|------|------|
| Font, size, voice and other settings | `%APPDATA%\EchoDock\settings.json` |
| Recorded WAV files | `%APPDATA%\EchoDock\recordings\` |

Settings are JSON and can be edited directly; fields include `font_family`, `font_size`, `voice_id`, `summary_settings`, `window_width`, `window_height`, etc.

---

## ✦ Project Layout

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
      ├─ ai_summary.rs # AI summary client (OpenAI / Anthropic / Ollama / Custom)
      └─ updater.rs    # update check & silent installer launcher
```

- **Threading model**: audio and ASR run on a dedicated worker thread (`worker.rs`), TTS read-aloud on a separate COM thread (`tts.rs`), and the UI on the main thread — they do not block each other.
- **Models**: `models/` holds gzip-compressed Zipformer INT4 models plus Silero VAD, tinylid language ID, and tinypar paragraph models, decompressed into memory at startup.

---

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

---

## ✦ License

Full license terms, including the disclaimer and terms of use, are in [LICENSE.md](LICENSE.md). The core recognizer [tinyasr](https://github.com/dkaraush/tinyasr) is Apache-2.0; the model data is Apache-2.0 (see its license notes).

---

## ✦ Acknowledgements

This project exists thanks to the following open-source projects and resources:

| Project | Role | License |
|-------|------|---------|
| [tinyasr](https://github.com/dkaraush/tinyasr) | lightweight multilingual ASR core & quantized Zipformer models | Apache-2.0 |
| [Silero VAD](https://github.com/snakers4/silero-vad) | voice activity detection (built into tinyasr) | MIT |
| tinylid / tinypar | language ID & paragraph models (built into tinyasr) | Apache-2.0 |
| [egui / eframe](https://github.com/emilc/egui) | Rust GUI framework | MIT / Apache-2.0 |
| [cpal](https://github.com/rustypoint/cpal) | cross-platform audio I/O | MIT |
| [NaturalVoiceSAPIAdapter](https://github.com/kazzida/NaturalVoiceSAPIAdapter) | SAPI 5 natural-voice adapter (optional) | MIT |
| [Windows crate](https://github.com/microsoft/windows-rs) | Windows API bindings (DirectWrite, SAPI, COM) | MIT / Apache-2.0 |