// SAPI 5 語音朗讀：透過 SpVoice 呼叫系統 SAPI 語音。
// 若系統安裝了 NaturalVoiceSAPIAdapter，其自然語音也會出現在列舉清單中。

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

use windows::core::{BSTR, ComInterface, PCWSTR};
use windows::Win32::Foundation::{WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Media::Speech::*;
use windows::Win32::System::Com::*;
use windows::Win32::System::Threading::WaitForSingleObject;

/// 一個 SAPI 語音（id 用於設定語音，name 用於顯示）
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct VoiceInfo {
    pub id: String,
    pub name: String,
}

/// 確保目前執行緒有 COM apartment，離開作用域時自動反初始化
struct ComInit;

impl ComInit {
    fn new() -> Result<Self, String> {
        unsafe {
            CoInitializeEx(None, COINIT_APARTMENTTHREADED)
                .map_err(|e| format!("COM 初始化失敗：{e}"))?;
        }
        Ok(Self)
    }
}

impl Drop for ComInit {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

fn create_voice() -> Result<ISpVoice, String> {
    unsafe {
        CoCreateInstance(&SpVoice, None, CLSCTX_ALL)
            .map_err(|e| format!("建立 SAPI 語音物件失敗：{e}"))
    }
}

fn list_voices(voice: &ISpeechVoice) -> Result<Vec<VoiceInfo>, String> {
    unsafe {
        let tokens = voice
            .GetVoices(&BSTR::new(), &BSTR::new())
            .map_err(|e| format!("列舉語音失敗：{e}"))?;
        let count = tokens
            .Count()
            .map_err(|e| format!("列舉語音失敗：{e}"))?;
        let mut out = Vec::new();
        for i in 0..count {
            let Ok(tok) = tokens.Item(i) else { continue };
            let name = tok
                .GetDescription(0)
                .map(|b| b.to_string())
                .unwrap_or_default();
            let id = tok.Id().map(|b| b.to_string()).unwrap_or_default();
            if id.is_empty() {
                continue;
            }
            out.push(VoiceInfo {
                id,
                name: if name.is_empty() {
                    "未命名語音".to_string()
                } else {
                    name
                },
            });
        }
        Ok(out)
    }
}

/// 在獨立執行緒列舉可用語音（避免干擾主執行緒的 COM apartment）
pub fn enumerate_voices() -> Vec<VoiceInfo> {
    std::thread::spawn(|| {
        let Ok(_com) = ComInit::new() else {
            return Vec::new();
        };
        let voice = match create_voice() {
            Ok(v) => v,
            Err(e) => {
                eprintln!("{e}");
                return Vec::new();
            }
        };
        let speech: ISpeechVoice = match voice.cast() {
            Ok(s) => s,
            Err(e) => {
                eprintln!("取得語音列舉介面失敗：{e}");
                return Vec::new();
            }
        };
        list_voices(&speech).unwrap_or_else(|e| {
            eprintln!("{e}");
            Vec::new()
        })
    })
    .join()
    .unwrap_or_default()
}

fn set_voice(voice: &ISpVoice, id: &str) -> Result<(), String> {
    unsafe {
        let speech: ISpeechVoice = voice
            .cast()
            .map_err(|e| format!("取得語音列舉介面失敗：{e}"))?;
        let tokens = speech
            .GetVoices(&BSTR::new(), &BSTR::new())
            .map_err(|e| format!("列舉語音失敗：{e}"))?;
        let count = tokens
            .Count()
            .map_err(|e| format!("列舉語音失敗：{e}"))?;
        for i in 0..count {
            let Ok(tok) = tokens.Item(i) else { continue };
            let tid = tok.Id().map(|b| b.to_string()).unwrap_or_default();
            if tid == id {
                let sp_tok: ISpObjectToken = tok
                    .cast()
                    .map_err(|e| format!("轉換語音權杖失敗：{e}"))?;
                voice
                    .SetVoice(&sp_tok)
                    .map_err(|e| format!("設定語音失敗：{e}"))?;
                return Ok(());
            }
        }
        Err(format!("找不到語音：{id}"))
    }
}

/// 將文字以指定語音合成為 WAV 檔（使用 SAPI 檔案串流，16 kHz 16-bit 單聲道）
pub fn export_wav(text: &str, voice_id: Option<&str>, path: &Path) -> Result<(), String> {
    export_wav_internal(text, voice_id, path, None)
}

/// 將文字以指定語音合成為 WAV 檔，並調整語速使輸出時長接近目標時長
pub fn export_wav_with_duration(
    text: &str,
    voice_id: Option<&str>,
    path: &Path,
    target_duration_secs: f32,
) -> Result<(), String> {
    export_wav_internal(text, voice_id, path, Some(target_duration_secs))
}

fn export_wav_internal(
    text: &str,
    voice_id: Option<&str>,
    path: &Path,
    target_duration_secs: Option<f32>,
) -> Result<(), String> {
    let text = text.to_string();
    let voice_id = voice_id.map(str::to_string);
    let path = path.to_path_buf();
    std::thread::spawn(move || -> Result<(), String> {
        let _com = ComInit::new()?;
        let voice = create_voice()?;
        if let Some(id) = voice_id.as_deref() {
            set_voice(&voice, id)?;
        }
        unsafe {
            let voice_clone = voice.clone();
            let speech: ISpeechVoice = voice_clone
                .cast()
                .map_err(|e| format!("取得語音合成介面失敗：{e}"))?;

            let mut rate_adjusted = false;

            if let Some(target_duration) = target_duration_secs {
                // 先以預設語速 (rate=0) 合成一次到暫存檔測量時長
                let temp_dir = std::env::temp_dir();
                let temp_path = temp_dir.join(format!("echodock_tts_measure_{}.wav", std::process::id()));

                // 合成到暫存檔（使用單獨的 voice 實例）
                {
                    let _com2 = ComInit::new()?;
                    let voice2 = create_voice()?;
                    if let Some(id) = voice_id.as_deref() {
                        set_voice(&voice2, id)?;
                    }
                    unsafe {
                        let speech2: ISpeechVoice = voice2
                            .cast()
                            .map_err(|e| format!("取得語音合成介面失敗：{e}"))?;
                        synthesize_to_file_unsafe(&speech2, &text, &temp_path, 0)?;
                    }
                }

                // 讀取暫存檔大小計算實際時長
                if let Ok(metadata) = std::fs::metadata(&temp_path) {
                    let size = metadata.len() as f32;
                    // WAV 標頭 44 bytes + 16kHz 16-bit mono = 32000 bytes/sec
                    let audio_bytes = if size > 44.0 { size - 44.0 } else { 0.0 };
                    let measured_duration = audio_bytes / 32000.0;

                    if measured_duration > 0.0 {
                        // 計算所需語速調整
                        // SAPI rate 範圍 -10~10，0 為預設
                        // 語速與時長大致成反比：rate 每增加 1，語速約增加 10%
                        let ratio = measured_duration / target_duration;
                        let rate = ((ratio - 1.0) * 10.0).round() as i32;
                        let final_rate = rate.clamp(-10, 10);

                        if final_rate != 0 {
                            speech
                                .SetRate(final_rate)
                                .map_err(|e| format!("設定語速失敗：{e}"))?;
                        }
                    }
                }

                // 清理暫存檔
                let _ = std::fs::remove_file(&temp_path);
            }

            // 正式合成輸出到檔案
            let stream: ISpeechFileStream = CoCreateInstance(&SpFileStream, None, CLSCTX_ALL)
                .map_err(|e| format!("建立音訊檔串流失敗：{e}"))?;
            let fmt: ISpeechAudioFormat = CoCreateInstance(&SpAudioFormat, None, CLSCTX_ALL)
                .map_err(|e| format!("建立音訊格式失敗：{e}"))?;
            fmt.SetType(SAFT16kHz16BitMono)
                .map_err(|e| format!("設定音訊格式失敗：{e}"))?;
            stream
                .putref_Format(&fmt)
                .map_err(|e| format!("設定串流格式失敗：{e}"))?;
            let file = BSTR::from(path.to_string_lossy().as_ref());
            stream
                .Open(&file, SSFMCreateForWrite, windows::Win32::Foundation::VARIANT_BOOL(0))
                .map_err(|e| format!("開啟輸出檔失敗：{e}"))?;
            let base: ISpeechBaseStream = stream
                .cast()
                .map_err(|e| format!("轉換音訊串流失敗：{e}"))?;
            speech
                .putref_AudioOutputStream(&base)
                .map_err(|e| format!("設定語音輸出串流失敗：{e}"))?;
            let btext = BSTR::from(text.as_str());
            speech
                .Speak(&btext, SpeechVoiceSpeakFlags(0))
                .map_err(|e| format!("語音合成失敗：{e}"))?;
            stream
                .Close()
                .map_err(|e| format!("關閉輸出檔失敗：{e}"))?;

            // 如果調整過語速，恢復預設語速
            let _ = speech.SetRate(0);
        }
        
        // 如果有目標時長，檢查並補齊靜音
        if let Some(target_duration) = target_duration_secs {
            append_silence_to_wav(&path, target_duration)?;
        }
        
        Ok(())
    })
    .join()
    .map_err(|_| "匯出執行緒異常結束".to_string())?
}

/// 將語音合成到指定檔案（指定語速，unsafe 版本供內部使用）
unsafe fn synthesize_to_file_unsafe(speech: &ISpeechVoice, text: &str, path: &Path, rate: i32) -> Result<(), String> {
    speech
        .SetRate(rate)
        .map_err(|e| format!("設定語速失敗：{e}"))?;
    let stream: ISpeechFileStream = CoCreateInstance(&SpFileStream, None, CLSCTX_ALL)
        .map_err(|e| format!("建立音訊檔串流失敗：{e}"))?;
    let fmt: ISpeechAudioFormat = CoCreateInstance(&SpAudioFormat, None, CLSCTX_ALL)
        .map_err(|e| format!("建立音訊格式失敗：{e}"))?;
    fmt.SetType(SAFT16kHz16BitMono)
        .map_err(|e| format!("設定音訊格式失敗：{e}"))?;
    stream
        .putref_Format(&fmt)
        .map_err(|e| format!("設定串流格式失敗：{e}"))?;
    let file = BSTR::from(path.to_string_lossy().as_ref());
    stream
        .Open(&file, SSFMCreateForWrite, windows::Win32::Foundation::VARIANT_BOOL(0))
        .map_err(|e| format!("開啟輸出檔失敗：{e}"))?;
    let base: ISpeechBaseStream = stream
        .cast()
        .map_err(|e| format!("轉換音訊串流失敗：{e}"))?;
    speech
        .putref_AudioOutputStream(&base)
        .map_err(|e| format!("設定語音輸出串流失敗：{e}"))?;
    let btext = BSTR::from(text);
    speech
        .Speak(&btext, SpeechVoiceSpeakFlags(0))
        .map_err(|e| format!("語音合成失敗：{e}"))?;
    stream
        .Close()
        .map_err(|e| format!("關閉輸出檔失敗：{e}"))?;
    Ok(())
}

/// 將靜音附加到 WAV 檔案末尾，使其達到目標時長
fn append_silence_to_wav(path: &Path, target_duration_secs: f32) -> Result<(), String> {
    use std::fs::{read, write};
    
    let mut data = read(path).map_err(|e| format!("讀取 WAV 失敗：{e}"))?;
    
    // 檢查 WAV 標頭
    if data.len() < 44 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return Err("不是有效的 WAV 檔".to_string());
    }
    
    // 解析格式資訊
    let channels = u16::from_le_bytes([data[22], data[23]]) as u64;
    let sample_rate = u32::from_le_bytes([data[24], data[25], data[26], data[27]]) as u64;
    let bits_per_sample = u16::from_le_bytes([data[34], data[35]]) as u64;
    
    // 目前音訊資料大小（不含標頭）
    let data_offset = 44;
    let current_audio_bytes = (data.len() - 44) as u64;
    let bytes_per_sec = sample_rate * channels * (bits_per_sample / 8);
    let current_duration = current_audio_bytes as f64 / bytes_per_sec as f64;
    
    if target_duration_secs <= current_duration as f32 {
        // 已經夠長了，不需要加靜音
        return Ok(());
    }
    
    let target_samples = (target_duration_secs as f64 * sample_rate as f64).round() as u64;
    let current_samples = (current_duration * sample_rate as f64).round() as u64;
    
    if target_duration_secs <= current_duration as f32 {
        return Ok(());
    }
    
    let silence_samples = target_samples.saturating_sub(
        (current_duration as f64 * sample_rate as f64).round() as u64
    );
    let silence_bytes = (silence_samples * channels * (bits_per_sample / 8)) as usize;
    
    // 更新 WAV 標頭中的檔案大小和資料大小
    let new_file_size = 36 + (data.len() - 44) as u64 + silence_bytes as u64;
    let new_data_size = (data.len() - 44) as u64 + silence_bytes as u64;
    
    data[4..8].copy_from_slice(&(new_file_size as u32).to_le_bytes());
    data[40..44].copy_from_slice(&(new_data_size as u32).to_le_bytes());
    
    // 附加靜音資料（零值）
    let mut silence = vec![0u8; silence_bytes];
    data.extend_from_slice(&silence);
    
    std::fs::write(path, &data).map_err(|e| format!("寫入 WAV 失敗：{e}"))?;
    Ok(())
}

enum TtsCmd {
    Speak { text: String, voice_id: Option<String>, rate_percent: i32 },
    Stop,
    Quit,
}

/// 朗讀控制器：背景執行緒持有 SpVoice，UI 只送命令與查狀態
pub struct Tts {
    tx: Sender<TtsCmd>,
    speaking: Arc<AtomicBool>,
    /// 自然朗讀完成的次數（被 Stop / 新要求打斷不計）
    completed: Arc<AtomicU64>,
    error: Arc<Mutex<Option<String>>>,
    handle: Option<JoinHandle<()>>,
}

impl Tts {
    pub fn spawn() -> Self {
        let (tx, rx) = mpsc::channel();
        let speaking = Arc::new(AtomicBool::new(false));
        let completed = Arc::new(AtomicU64::new(0));
        let error = Arc::new(Mutex::new(None));
        let speaking_bg = speaking.clone();
        let completed_bg = completed.clone();
        let error_bg = error.clone();
        let handle =
            std::thread::spawn(move || worker(rx, speaking_bg, completed_bg, error_bg));
        Self {
            tx,
            speaking,
            completed,
            error,
            handle: Some(handle),
        }
    }

    pub fn completed_count(&self) -> u64 {
        self.completed.load(Ordering::Relaxed)
    }

    pub fn speak(
        &self,
        text: &str,
        voice_id: Option<&str>,
        rate_percent: i32,
    ) {
        if text.trim().is_empty() {
            return;
        }
        *self.error.lock().unwrap() = None;
        let _ = self.tx.send(TtsCmd::Speak {
            text: text.to_string(),
            voice_id: voice_id.map(str::to_string),
            rate_percent: rate_percent.clamp(-20, 20),
        });
    }

    pub fn stop(&self) {
        let _ = self.tx.send(TtsCmd::Stop);
    }

    pub fn is_speaking(&self) -> bool {
        self.speaking.load(Ordering::Relaxed)
    }

    /// 取出並清除最近一次的錯誤訊息
    pub fn take_error(&self) -> Option<String> {
        self.error.lock().unwrap().take()
    }

    pub fn shutdown(&mut self) {
        let _ = self.tx.send(TtsCmd::Quit);
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for Tts {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn record_error(error: &Arc<Mutex<Option<String>>>, msg: String) {
    eprintln!("TTS error: {msg}");
    *error.lock().unwrap() = Some(msg);
}

/// 中止目前的朗讀（PURGEBEFORESPEAK 會清空佇列）
fn purge(voice: &ISpVoice) {
    unsafe {
        let _ = voice.Speak(PCWSTR::null(), SPF_PURGEBEFORESPEAK.0 as u32, None);
    }
}

fn worker(
    rx: Receiver<TtsCmd>,
    speaking: Arc<AtomicBool>,
    completed: Arc<AtomicU64>,
    error: Arc<Mutex<Option<String>>>,
) {
    let _com = match ComInit::new() {
        Ok(c) => c,
        Err(e) => {
            record_error(&error, format!("i18n:tts_engine.com_init_failed {e}"));
            return;
        }
    };
    let voice = match create_voice() {
        Ok(v) => v,
        Err(e) => {
            record_error(&error, format!("i18n:tts_engine.create_voice_failed {e}"));
            return;
        }
    };

    let mut pending: Option<TtsCmd> = None;
    loop {
        let cmd = match pending.take() {
            Some(c) => c,
            None => match rx.recv() {
                Ok(c) => c,
                Err(_) => break,
            },
        };
        match cmd {
            TtsCmd::Quit => break,
            TtsCmd::Stop => {
                // 閒置時收到停止：沒有可停止的朗讀
            }
            TtsCmd::Speak {
                text,
                voice_id,
                rate_percent,
            } => {
                if let Some(id) = voice_id.as_deref() {
                    if let Err(e) = set_voice(&voice, id) {
                        record_error(&error, format!("i18n:tts_engine.set_voice_failed {e}"));
                        continue;
                    }
                }
                // SAPI 速率範圍 -10~10，每級約 10%；將 -20~+20% 對映為 ±2 級
                let rate_level = (rate_percent as f32 / 10.0).round().clamp(-10.0, 10.0) as i32;
                unsafe {
                    voice.SetRate(rate_level).ok();
                }
                let wide: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
                let flags = (SPF_ASYNC.0 | SPF_PURGEBEFORESPEAK.0 | SPF_IS_NOT_XML.0) as u32;
                if let Err(e) = unsafe { voice.Speak(PCWSTR(wide.as_ptr()), flags, None) } {
                    record_error(&error, format!("i18n:tts_engine.speak_failed_msg {e}"));
                    continue;
                }
                speaking.store(true, Ordering::Relaxed);
                let ev = unsafe { voice.SpeakCompleteEvent() };
                let mut interrupted = false;
                let mut finished = false;
                loop {
                    let wait = unsafe { WaitForSingleObject(ev, 40) };
                    if wait == WAIT_OBJECT_0 {
                        finished = true;
                        break;
                    }
                    if wait != WAIT_TIMEOUT {
                        break;
                    }
                    match rx.try_recv() {
                        Ok(TtsCmd::Stop) => {
                            purge(&voice);
                            unsafe {
                                WaitForSingleObject(ev, 1000);
                            }
                            interrupted = true;
                            break;
                        }
                        Ok(TtsCmd::Quit) => {
                            purge(&voice);
                            unsafe {
                                WaitForSingleObject(ev, 1000);
                            }
                            speaking.store(false, Ordering::Relaxed);
                            return;
                        }
                        Ok(c @ TtsCmd::Speak { .. }) => {
                            // 新的朗讀要求：中斷目前朗讀，稍後處理新要求
                            purge(&voice);
                            unsafe {
                                WaitForSingleObject(ev, 1000);
                            }
                            pending = Some(c);
                            interrupted = true;
                            break;
                        }
                        Err(_) => {}
                    }
                }
                let _ = interrupted;
                if finished {
                    completed.fetch_add(1, Ordering::Relaxed);
                }
                speaking.store(false, Ordering::Relaxed);
            }
        }
    }
    speaking.store(false, Ordering::Relaxed);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_sapi_voices() {
        let voices = enumerate_voices();
        for v in &voices {
            eprintln!("語音：{} | {}", v.name, v.id);
        }
        eprintln!("共 {} 個語音", voices.len());
        assert!(!voices.is_empty(), "應至少列舉出一個 SAPI 語音");
    }

    #[test]
    fn export_wav_writes_valid_file() {
        let path = std::env::temp_dir().join(format!("echodock-tts-test-{}.wav", std::process::id()));
        let voices = enumerate_voices();
        let vid = voices
            .iter()
            .find(|v| v.id.contains("NaturalVoiceEnumerator") && v.id.contains("zh-TW"))
            .or_else(|| voices.iter().find(|v| v.id.contains("zh-TW")))
            .map(|v| v.id.clone());
        if vid.is_none() {
            eprintln!("系統沒有中文語音，略過");
            return;
        }
        export_wav("你好，這是配音測試。", vid.as_deref(), &path).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.len() > 44, "WAV 檔應含音訊資料");
        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        let (samples, rate) = crate::playback::read_wav(&path).unwrap();
        assert_eq!(rate, 16000);
        assert!(!samples.is_empty(), "應解出音訊樣本");
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn speak_with_natural_voice() {
        let voices = enumerate_voices();
        let Some(v) = voices
            .iter()
            .find(|v| v.id.contains("NaturalVoiceEnumerator") && v.id.contains("zh-TW"))
            .or_else(|| voices.iter().find(|v| v.id.contains("NaturalVoiceEnumerator")))
        else {
            eprintln!("系統沒有自然語音，略過");
            return;
        };
        eprintln!("使用語音：{}", v.name);
        let mut tts = Tts::spawn();
        tts.speak("這是一段朗讀測試。", Some(&v.id));
        std::thread::sleep(std::time::Duration::from_millis(1500));
        assert_eq!(tts.take_error(), None, "朗讀不應報錯");
        assert!(tts.is_speaking(), "應正在朗讀");
        tts.stop();
        std::thread::sleep(std::time::Duration::from_millis(500));
        assert!(!tts.is_speaking(), "停止後應不再朗讀");
        tts.shutdown();
    }
}
