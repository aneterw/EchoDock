// 錄音存檔（WAV 寫入/讀取）與播放控制（cpal 輸出）

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// 取樣率 16 kHz、單聲道、16-bit PCM 的 WAV 標頭
fn wav_header(sample_rate: u32, channels: u16, bits: u16, data_len: u32) -> Vec<u8> {
    let block_align = channels * bits / 8;
    let byte_rate = sample_rate * block_align as u32;
    let mut h = Vec::with_capacity(44);
    h.extend_from_slice(b"RIFF");
    h.extend_from_slice(&(36 + data_len).to_le_bytes());
    h.extend_from_slice(b"WAVE");
    h.extend_from_slice(b"fmt ");
    h.extend_from_slice(&16u32.to_le_bytes());
    h.extend_from_slice(&1u16.to_le_bytes()); // PCM
    h.extend_from_slice(&channels.to_le_bytes());
    h.extend_from_slice(&sample_rate.to_le_bytes());
    h.extend_from_slice(&byte_rate.to_le_bytes());
    h.extend_from_slice(&block_align.to_le_bytes());
    h.extend_from_slice(&bits.to_le_bytes());
    h.extend_from_slice(b"data");
    h.extend_from_slice(&data_len.to_le_bytes());
    h
}

/// 邊錄邊寫的 WAV 寫入器（16 kHz / 單聲道 / 16-bit）
pub struct WavWriter {
    file: File,
    data_len: u32,
}

impl WavWriter {
    pub fn create(path: &Path) -> Result<Self, String> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir).map_err(|e| format!("建立錄音目錄失敗：{e}"))?;
        }
        let mut file = File::create(path).map_err(|e| format!("建立錄音檔失敗：{e}"))?;
        file.write_all(&wav_header(16000, 1, 16, 0))
            .map_err(|e| format!("寫入 WAV 標頭失敗：{e}"))?;
        Ok(Self { file, data_len: 0 })
    }

    pub fn write_samples(&mut self, samples: &[f32]) -> Result<(), String> {
        let mut bytes = Vec::with_capacity(samples.len() * 2);
        for &s in samples {
            let v = (s.clamp(-1.0, 1.0) * 32767.0) as i16;
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        self.file
            .write_all(&bytes)
            .map_err(|e| format!("寫入錄音失敗：{e}"))?;
        self.data_len += bytes.len() as u32;
        Ok(())
    }

    pub fn finish(mut self) -> Result<(), String> {
        self.file
            .seek(SeekFrom::Start(0))
            .map_err(|e| format!("回寫 WAV 標頭失敗：{e}"))?;
        self.file
            .write_all(&wav_header(16000, 1, 16, self.data_len))
            .map_err(|e| format!("回寫 WAV 標頭失敗：{e}"))?;
        self.file.flush().map_err(|e| e.to_string())
    }
}

/// 讀取 WAV 檔（支援 16-bit PCM / 32-bit float，多聲道混為單聲道）
pub fn read_wav(path: &Path) -> Result<(Vec<f32>, u32), String> {
    let mut bytes = Vec::new();
    File::open(path)
        .map_err(|e| format!("開啟錄音檔失敗：{e}"))?
        .read_to_end(&mut bytes)
        .map_err(|e| format!("讀取錄音檔失敗：{e}"))?;
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("不是有效的 WAV 檔".to_string());
    }
    let mut pos = 12usize;
    let mut format = 0u16;
    let mut channels = 1usize;
    let mut sample_rate = 16000u32;
    let mut bits = 16u16;
    let mut data: Option<&[u8]> = None;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let body_start = pos + 8;
        let body_end = (body_start + size).min(bytes.len());
        match id {
            b"fmt " if size >= 16 && body_start + 16 <= bytes.len() => {
                let b = &bytes[body_start..body_start + 16];
                format = u16::from_le_bytes([b[0], b[1]]);
                channels = u16::from_le_bytes([b[2], b[3]]).max(1) as usize;
                sample_rate = u32::from_le_bytes([b[4], b[5], b[6], b[7]]).max(1);
                bits = u16::from_le_bytes([b[14], b[15]]);
            }
            b"data" => {
                data = Some(&bytes[body_start..body_end]);
                break;
            }
            _ => {}
        }
        pos = body_start + size + (size & 1);
    }
    let data = data.ok_or_else(|| "WAV 檔缺少音訊資料".to_string())?;
    let mut samples = Vec::new();
    match (format, bits) {
        (1, 16) => {
            let frame_bytes = 2 * channels;
            for frame in data.chunks_exact(frame_bytes) {
                let mut sum = 0.0f32;
                for c in 0..channels {
                    let v = i16::from_le_bytes([frame[c * 2], frame[c * 2 + 1]]);
                    sum += v as f32 / 32768.0;
                }
                samples.push(sum / channels as f32);
            }
        }
        (3, 32) => {
            let frame_bytes = 4 * channels;
            for frame in data.chunks_exact(frame_bytes) {
                let mut sum = 0.0f32;
                for c in 0..channels {
                    let v = f32::from_le_bytes([
                        frame[c * 4],
                        frame[c * 4 + 1],
                        frame[c * 4 + 2],
                        frame[c * 4 + 3],
                    ]);
                    sum += v;
                }
                samples.push(sum / channels as f32);
            }
        }
        _ => return Err(format!("不支援的 WAV 格式（format={format}, bits={bits}）")),
    }
    Ok((samples, sample_rate))
}

struct Shared {
    samples: Vec<f32>,
    src_rate: u32,
    pos: f64,
    playing: bool,
}

/// 簡易音訊播放器：載入 WAV、從指定時間播放/暫停/停止、查詢播放位置
pub struct Player {
    shared: Arc<Mutex<Shared>>,
    stream: Option<cpal::Stream>,
}

impl Player {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(Mutex::new(Shared {
                samples: Vec::new(),
                src_rate: 16000,
                pos: 0.0,
                playing: false,
            })),
            stream: None,
        }
    }

    pub fn load(&mut self, path: &Path) -> Result<(), String> {
        let (samples, rate) = read_wav(path)?;
        let mut st = self.shared.lock().unwrap();
        st.samples = samples;
        st.src_rate = rate;
        st.pos = 0.0;
        st.playing = false;
        Ok(())
    }

    pub fn is_loaded(&self) -> bool {
        !self.shared.lock().unwrap().samples.is_empty()
    }

    /// 卸載已匯入的錄音音訊（僅清除記憶體，不刪除檔案）
    pub fn unload(&mut self) {
        self.stop();
        let mut st = self.shared.lock().unwrap();
        st.samples.clear();
        st.pos = 0.0;
        st.playing = false;
        self.stream = None;
    }

    pub fn is_playing(&self) -> bool {
        self.shared.lock().unwrap().playing
    }

    pub fn position_secs(&self) -> f32 {
        let st = self.shared.lock().unwrap();
        (st.pos / st.src_rate.max(1) as f64) as f32
    }

    pub fn duration_secs(&self) -> f32 {
        let st = self.shared.lock().unwrap();
        (st.samples.len() as f64 / st.src_rate.max(1) as f64) as f32
    }

    fn build_stream(&mut self) -> Result<(), String> {
        let host = cpal::default_host();
        let device = host
            .default_output_device()
            .ok_or_else(|| "找不到預設輸出裝置（喇叭）".to_string())?;
        let config = device.default_output_config().map_err(|e| e.to_string())?;
        let dst_rate = config.sample_rate().0;
        let channels = config.channels() as usize;
        let stream_config: cpal::StreamConfig = config.clone().into();
        let shared = self.shared.clone();
        let stream = match config.sample_format() {
            SampleFormat::F32 => build_output::<f32>(&device, &stream_config, channels, dst_rate, shared)?,
            SampleFormat::I16 => build_output::<i16>(&device, &stream_config, channels, dst_rate, shared)?,
            SampleFormat::U16 => build_output::<u16>(&device, &stream_config, channels, dst_rate, shared)?,
            SampleFormat::I32 => build_output::<i32>(&device, &stream_config, channels, dst_rate, shared)?,
            SampleFormat::F64 => build_output::<f64>(&device, &stream_config, channels, dst_rate, shared)?,
            SampleFormat::I8 => build_output::<i8>(&device, &stream_config, channels, dst_rate, shared)?,
            SampleFormat::U8 => build_output::<u8>(&device, &stream_config, channels, dst_rate, shared)?,
            other => return Err(format!("不支援的喇叭取樣格式：{other}")),
        };
        self.stream = Some(stream);
        Ok(())
    }

    pub fn play_from(&mut self, secs: f32) -> Result<(), String> {
        {
            let mut st = self.shared.lock().unwrap();
            if st.samples.is_empty() {
                return Err("尚未載入錄音".to_string());
            }
            let max_pos = st.samples.len() as f64;
            st.pos = (secs.max(0.0) as f64 * st.src_rate as f64).min(max_pos);
            st.playing = true;
        }
        if self.stream.is_none() {
            self.build_stream()?;
        }
        if let Some(s) = &self.stream {
            s.play().map_err(|e| format!("播放失敗：{e}"))?;
        }
        Ok(())
    }

    pub fn pause(&mut self) {
        self.shared.lock().unwrap().playing = false;
    }

    /// 移動播放位置（不改變播放/暫停狀態）
    pub fn seek(&mut self, secs: f32) {
        let mut st = self.shared.lock().unwrap();
        let max_pos = st.samples.len() as f64;
        st.pos = (secs.max(0.0) as f64 * st.src_rate as f64).min(max_pos);
    }

    pub fn stop(&mut self) {
        let mut st = self.shared.lock().unwrap();
        st.playing = false;
        st.pos = 0.0;
    }
}

fn build_output<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    dst_rate: u32,
    shared: Arc<Mutex<Shared>>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + Sample,
    f32: FromSample<T>,
    T: FromSample<f32>,
{
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _: &cpal::OutputCallbackInfo| {
                let mut st = shared.lock().unwrap();
                let step = st.src_rate as f64 / dst_rate as f64;
                for frame in data.chunks_mut(channels) {
                    let sample = if st.playing && !st.samples.is_empty() {
                        let p = st.pos;
                        if p >= st.samples.len() as f64 {
                            st.playing = false;
                            0.0f32
                        } else {
                            let i = p.floor() as usize;
                            let frac = (p - i as f64) as f32;
                            let a = st.samples[i];
                            let b = st.samples.get(i + 1).copied().unwrap_or(a);
                            st.pos += step;
                            a * (1.0 - frac) + b * frac
                        }
                    } else {
                        0.0
                    };
                    let v = T::from_sample(sample);
                    for ch in frame.iter_mut() {
                        *ch = v;
                    }
                }
            },
            |err| eprintln!("播放串流錯誤：{err}"),
            None,
        )
        .map_err(|e| format!("建立播放串流失敗：{e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_plays_and_advances_position() {
        let path = std::env::temp_dir().join(format!("echodock-play-test-{}.wav", std::process::id()));
        let mut w = WavWriter::create(&path).unwrap();
        let samples: Vec<f32> = (0..16000)
            .map(|i| (i as f32 / 16000.0 * 440.0 * std::f32::consts::TAU).sin() * 0.2)
            .collect();
        w.write_samples(&samples).unwrap();
        w.finish().unwrap();

        let mut player = Player::new();
        player.load(&path).unwrap();
        assert!(player.is_loaded());
        assert!((player.duration_secs() - 1.0).abs() < 0.01);
        match player.play_from(0.2) {
            Ok(()) => {
                std::thread::sleep(std::time::Duration::from_millis(300));
                assert!(player.position_secs() > 0.25, "播放位置應前進");
                player.pause();
                let p = player.position_secs();
                std::thread::sleep(std::time::Duration::from_millis(150));
                assert!((player.position_secs() - p).abs() < 0.02, "暫停後位置不應變動");
                player.seek(0.5);
                assert!((player.position_secs() - 0.5).abs() < 0.02);
                player.stop();
                assert!(player.position_secs() < 0.01);
            }
            Err(e) => eprintln!("無輸出裝置，略過播放測試：{e}"),
        }
        let _ = std::fs::remove_file(&path);
    }

    #[test]
    fn wav_write_and_read_roundtrip() {
        let path = std::env::temp_dir().join(format!("echodock-wav-test-{}.wav", std::process::id()));
        let mut w = WavWriter::create(&path).unwrap();
        let samples: Vec<f32> = (0..1600).map(|i| (i as f32 / 1600.0 * std::f32::consts::TAU).sin() * 0.5).collect();
        w.write_samples(&samples).unwrap();
        w.finish().unwrap();
        let (read_back, rate) = read_wav(&path).unwrap();
        assert_eq!(rate, 16000);
        assert_eq!(read_back.len(), samples.len());
        for (a, b) in samples.iter().zip(read_back.iter()) {
            assert!((a - b).abs() < 1e-3, "樣本不一致：{a} vs {b}");
        }
        let _ = std::fs::remove_file(&path);
    }
}
