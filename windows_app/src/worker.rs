// 音訊執行緒：cpal 麥克風擷取 + EchoDock 串流轉錄
// 所有 ASR 狀態都在這條執行緒，避免跨執行緒借用生命週期問題。

use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, SizedSample};
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;
use tinyasr::{Models, Options, Session, DEFAULT_BEAM, SAMPLE_RATE};

use crate::{Cmd, Evt};

const CHUNK_MS: usize = 320; // 每 320 ms 推送一次音訊

/// 領域熱詞：提升專業術語、模型名稱、人名等的辨識率
pub fn domain_hotwords() -> Vec<&'static str> {
    vec![
        // AI/大模型相關
        "大语言模型", "大模型", "语言模型", "基础模型", "旗舰模型", "开源模型", "闭源模型",
        "预训练", "微调", "蒸馏", "强化学习", "RLHF", "RLAIF", "DPO", "PPO",
        "上下文窗口", "上下文长度", "长文本", "长上下文", "万字", "十万字", "百万字",
        "Transformer", "Attention", "Self-Attention", "多头注意力", "MoE", "专家混合",
        "推理", "推理能力", "复杂推理", "多步推理", "Chain of Thought", "思维链",
        "Agent", "智能体", "工具调用", "Function Calling", "插件",
        "评测", "基准测试", "榜单", "Leaderboard", "MMLU", "GPQA", "HumanEval",
        
        // 模型名稱
        "DeepSeek", "DeepSeek-R1", "DeepSeek-V2", "DeepSeek-V3", "DeepSeek-Coder",
        "GLM", "GLM-4", "GLM-3", "Zhipu", "智谱",
        "Kimi", "Moonshot", "月之暗面", "Kimi-K2", "Kimi-K1.5",
        "Qwen", "通义千问", "Qwen2", "Qwen2.5", "Qwen1.5",
        "Llama", "Llama-2", "Llama-3", "Llama-3.1", "Llama-3.2",
        "GPT", "GPT-4", "GPT-4o", "GPT-4 Turbo", "GPT-3.5",
        "Claude", "Claude-3", "Claude-3.5", "Claude-4", "Anthropic",
        "Gemini", "Gemini-1.5", "Gemini-2", "Google DeepMind",
        "Mistral", "Mixtral", "Mistral-7B", "Mistral-Large",
        "Yi", "零一万物", "Yi-34B", "Yi-6B",
        "Baichuan", "百川", "Baichuan-2", "Baichuan-3",
        "InternLM", "书生浦语", "浦语",
        "Xverse", "元象", "XVERSE",
        "SkyWork", "天工", "昆仑万维",
        "ChatGLM", "Minimax", "MiniMax", "Abab",
        "SenseNova", "商汤", "日日新",
        "PanGu", "盘古", "华为",
        "Ernie", "文心一言", "百度",
        "SparkDesk", "星火", "讯飞", "科大讯飞",
        "Ollama", "vLLM", "TGIF", "SGLang",
        
        // 公司/機構
        "OpenAI", "Anthropic", "Google", "Meta", "Microsoft", "Amazon", "NVIDIA",
        "阿里巴巴", "腾讯", "字节跳动", "百度", "华为", "商汤", "科大讯飞", "智谱", "月之暗面",
        "零一万物", "百川智能", "面壁智能", "MiniMax", "阶跃星辰", "暗月",
        
        // 技術術語
        "算力", "GPU", "H100", "H800", "A100", "A800", "显存", "显存带宽",
        "张量并行", "流水线并行", "数据并行", "专家并行", "序列并行",
        "FlashAttention", "PagedAttention", "KV Cache", "KV缓存",
        "量化", "INT4", "INT8", "FP8", "BF16", "FP16", "FP32",
        "LoRA", "QLoRA", "Adapter", "Prefix Tuning", "Prompt Tuning",
        "RAG", "检索增强生成", "向量数据库", "Embedding", "向量化",
        "多模态", "视觉语言模型", "VLM", "CLIP", "SigLIP",
        "语音识别", "ASR", "TTS", "语音合成", "声纹识别",
        
        // 評測指標
        "准确率", "召回率", "F1", "Bleu", "Rouge", "Perplexity", "困惑度",
        "吞吐量", "延迟", "首包延迟", "TPS", "并发",
        
        // 常見人名/專有名詞
        "Sam Altman", "Ilya Sutskever", "Andrej Karpathy", "Yann LeCun",
        "Geoffrey Hinton", "Yoshua Bengio", "Demis Hassabis",
        "梁文锋", "杨植麟", "张鹏", "李开复", "周伯文", "王小川",
    ]
}

fn gz_decompress(data: &[u8]) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut dec = flate2::read::GzDecoder::new(data);
    let mut out = Vec::new();
    dec.read_to_end(&mut out)?;
    Ok(out)
}

/// 語言對應的模型檔
fn model_file_for(lang: &str) -> &'static str {
    if lang.starts_with("en") || lang.starts_with("es") || lang.starts_with("it") || lang.starts_with("pt") {
        "en-es-it-pt.tzf.gz"
    } else {
        "zh.tzf.gz"
    }
}

/// 從 models/ 資料夾載入模型（.gz 壓縮，先解壓到記憶體）
fn load_models(models_dir: &std::path::Path, model_file: &str) -> Result<Models, String> {
    let read_gz = |name: &str| -> Result<Vec<u8>, String> {
        let p = models_dir.join(name);
        let raw = std::fs::read(&p).map_err(|e| format!("讀取 {name} 失敗：{e}"))?;
        gz_decompress(&raw).map_err(|e| format!("解壓 {name} 失敗：{e}"))
    };

    let asr = read_gz(model_file)?;
    let vad = read_gz("silero_vad.onnx.gz")?;

    let mut models = Models::load(tinyasr::Files {
        asr: &asr,
        vad: &vad,
    })
    .map_err(|e| format!("載入模型失敗：{e}"))?;

    // 可選：tinypar 段落切斷模型
    if let Ok(bytes) = read_gz("tinypar.tpar.gz") {
        if let Err(e) = models.set_para(Some(&bytes)) {
            eprintln!("tinypar 載入失敗（可忽略）：{e}");
        }
    }

    models.set_threads(4); // 桌面：效能核心數
    Ok(models)
}

/// 線性插值重採樣：把麥克風原生取樣率轉成 EchoDock 需要的 16 kHz
struct Resampler {
    step: f64, // 裝置取樣率 / 16000
    pos: f64,
    buf: Vec<f32>,
}

impl Resampler {
    fn new(device_rate: u32) -> Self {
        Self {
            step: device_rate as f64 / SAMPLE_RATE as f64,
            pos: 0.0,
            buf: Vec::new(),
        }
    }

    fn process(&mut self, input: &[f32], out: &mut Vec<f32>) {
        if (self.step - 1.0).abs() < 1e-9 {
            out.extend_from_slice(input);
            return;
        }
        self.buf.extend_from_slice(input);
        while self.pos + 1.0 < self.buf.len() as f64 {
            let i = self.pos.floor() as usize;
            let f = (self.pos - i as f64) as f32;
            out.push(self.buf[i] * (1.0 - f) + self.buf[i + 1] * f);
            self.pos += self.step;
        }
        let drop = self.pos.floor() as usize;
        if drop > 0 {
            self.buf.drain(..drop);
            self.pos -= drop as f64;
        }
    }
}

/// 以指定樣本型別建立麥克風串流，回傳統一的 f32 單聲道資料
fn build_stream<T>(
    device: &cpal::Device,
    config: &cpal::StreamConfig,
    channels: usize,
    audio_tx: mpsc::Sender<Vec<f32>>,
) -> Result<cpal::Stream, String>
where
    T: SizedSample + Sample,
    f32: FromSample<T>,
{
    device
        .build_input_stream(
            config,
            move |data: &[T], _: &cpal::InputCallbackInfo| {
                let mono: Vec<f32> = data
                    .chunks(channels)
                    .map(|ch| {
                        ch.iter()
                            .map(|s| s.to_sample::<f32>())
                            .sum::<f32>()
                            / channels as f32
                    })
                    .collect();
                let _ = audio_tx.send(mono);
            },
            |err| eprintln!("音訊串流錯誤：{err}"),
            None,
        )
        .map_err(|e| format!("建立音訊串流失敗：{e}"))
}

/// 依 Word.join 規則拼接單字：join=false 的單字前加空格（英文），join=true 不加（中文），
/// 換行 token 保留為換行。
pub fn join_words(words: &[tinyasr::Word]) -> String {
    let mut out = String::new();
    for w in words {
        if w.text == "\n" || w.text == "\n\n" {
            if !out.is_empty() && !out.ends_with('\n') {
                out.push('\n');
            }
            continue;
        }
        if !out.is_empty() && !out.ends_with('\n') && !w.join {
            out.push(' ');
        }
        out.push_str(&w.text);
    }
    out
}

/// 取出一組單字的起訖時間（忽略換行 token）
pub fn time_range(words: &[tinyasr::Word]) -> (f32, f32) {
    let mut start = f32::INFINITY;
    let mut end = 0.0f32;
    for w in words {
        if w.text == "\n" || w.text == "\n\n" {
            continue;
        }
        start = start.min(w.start);
        end = end.max(w.end);
    }
    if start.is_infinite() {
        (0.0, 0.0)
    } else {
        (start.max(0.0), end.max(start))
    }
}

/// 把 EchoDock 事件轉成 UI 事件
fn emit_events(events: Vec<tinyasr::Event>, evt_tx: &mpsc::Sender<Evt>) {
    for ev in events {
        match ev {
            tinyasr::Event::Commit(words) => {
                let text = join_words(&words);
                if !text.is_empty() {
                    let (start, end) = time_range(&words);
                    let _ = evt_tx.send(Evt::Commit { text, start, end, words });
                }
            }
            tinyasr::Event::Partial { open, tail } => {
                let mut text = join_words(&open);
                for w in &tail {
                    if w.text == "\n" || w.text == "\n\n" {
                        if !text.is_empty() && !text.ends_with('\n') {
                            text.push('\n');
                        }
                        continue;
                    }
                    if !text.is_empty() && !text.ends_with('\n') && !w.join {
                        text.push(' ');
                    }
                    text.push_str(&w.text);
                }
                let _ = evt_tx.send(Evt::Partial(text));
            }
            tinyasr::Event::Replace(words) => {
                let text = join_words(&words);
                let (start, end) = time_range(&words);
                let _ = evt_tx.send(Evt::Replace { start, end, text, words });
            }
            tinyasr::Event::Eou { .. } => {}
        }
    }
}

/// 執行一次串流轉錄，直到收到 Cmd::Stop 或 Cmd::Quit
fn run_session(
    models: &Models,
    lang: &str,
    cmd_rx: &mpsc::Receiver<Cmd>,
    evt_tx: &mpsc::Sender<Evt>,
) -> Result<(), String> {
    let mut opt = Options::default();
    // 增加 beam 寬度以提升長文本辨識準確率（預設 4，調大到 8）
    opt.beam = 8;
    opt.low_cpu = false;
    // 解碼實時因子：略微放寬，給全文重編碼更多時間
    opt.decode_rtf = 0.15;

    let mut session = Session::new(models, lang, opt)
        .map_err(|e| format!("建立 Session 失敗：{e}"))?;

    // 設定領域熱詞，提升專業術語、模型名稱等的辨識率
    let hotwords = domain_hotwords();
    session.set_context_phrases(&hotwords, 2.0);

    let (audio_tx, audio_rx) = mpsc::channel::<Vec<f32>>();

    let host = cpal::default_host();
    let device = host
        .default_input_device()
        .ok_or_else(|| "找不到預設輸入裝置（麥克風）".to_string())?;
    let config = device.default_input_config().map_err(|e| e.to_string())?;

    let sample_rate = config.sample_rate().0;
    let channels = config.channels() as usize;
    let stream_config: cpal::StreamConfig = config.clone().into();

    let stream = match config.sample_format() {
        SampleFormat::F32 => build_stream::<f32>(&device, &stream_config, channels, audio_tx.clone())?,
        SampleFormat::I16 => build_stream::<i16>(&device, &stream_config, channels, audio_tx.clone())?,
        SampleFormat::U16 => build_stream::<u16>(&device, &stream_config, channels, audio_tx.clone())?,
        SampleFormat::I32 => build_stream::<i32>(&device, &stream_config, channels, audio_tx.clone())?,
        SampleFormat::F64 => build_stream::<f64>(&device, &stream_config, channels, audio_tx.clone())?,
        SampleFormat::I8 => build_stream::<i8>(&device, &stream_config, channels, audio_tx.clone())?,
        SampleFormat::U8 => build_stream::<u8>(&device, &stream_config, channels, audio_tx.clone())?,
        other => return Err(format!("不支援的麥克風取樣格式：{other}")),
    };

    stream.play().map_err(|e| format!("啟動音訊串流失敗：{e}"))?;

    // 同步存一份 16 kHz 單聲道 WAV，供逐字稿回放對齊使用
    let rec_path = crate::recordings_dir().join(format!(
        "rec-{}.wav",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    ));
    let mut rec_writer = match crate::playback::WavWriter::create(&rec_path) {
        Ok(w) => Some(w),
        Err(e) => {
            eprintln!("錄音存檔停用：{e}");
            None
        }
    };

    let frames_per_chunk = (SAMPLE_RATE as usize * CHUNK_MS) / 1000;
    let mut resampler = Resampler::new(sample_rate);

    let mut pending: Vec<f32> = Vec::new();
    let mut resampled: Vec<f32> = Vec::new();

    'recv: loop {
        // 非阻塞檢查 UI 指令
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                Cmd::Stop | Cmd::Quit => break 'recv,
                Cmd::Start | Cmd::SetLang(_) => {}
            }
        }

        let chunk = match audio_rx.recv_timeout(Duration::from_millis(50)) {
            Ok(c) => c,
            Err(_) => continue,
        };

        resampled.clear();
        resampler.process(&chunk, &mut resampled);
        pending.extend_from_slice(&resampled);

        while pending.len() >= frames_per_chunk {
            let (push, rest) = pending.split_at(frames_per_chunk);
            let push = push.to_vec();
            pending = rest.to_vec();

            emit_events(session.push(&push), evt_tx);
            if let Some(w) = rec_writer.as_mut() {
                let _ = w.write_samples(&push);
            }
        }
    }

    // 結束會議：取剩餘事件（最後的 Commit，以及 tinypar 的 Replace）
    let _ = evt_tx.send(Evt::Partial(String::new()));
    emit_events(session.finish(), evt_tx);

    if let Some(w) = rec_writer {
        match w.finish() {
            Ok(()) => {
                let _ = evt_tx.send(Evt::AudioSaved(rec_path));
            }
            Err(e) => eprintln!("完成錄音檔失敗：{e}"),
        }
    }

    drop(stream);
    Ok(())
}


pub(crate) fn start_worker(
    cmd_rx: mpsc::Receiver<Cmd>,
    evt_tx: mpsc::Sender<Evt>,
    models_dir: PathBuf,
) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        let _ = evt_tx.send(Evt::Status("i18n:toolbar.status_loading_model".to_string()));

        let mut current_lang = "zh".to_string();
        // 依語言快取目前載入的模型，切換語言時才重新載入
        let mut loaded: Option<(String, Models)> = match load_models(&models_dir, model_file_for(&current_lang)) {
            Ok(m) => Some((current_lang.clone(), m)),
            Err(e) => {
                let _ = evt_tx.send(Evt::Error(e));
                None
            }
        };
        if loaded.is_some() {
            let _ = evt_tx.send(Evt::Status("i18n:toolbar.status_standby".to_string()));
        }

        loop {
            match cmd_rx.recv() {
                Ok(Cmd::Start) => {
                    let lang = current_lang.clone();
                    if loaded.as_ref().map(|(l, _)| l != &lang).unwrap_or(true) {
                        let _ = evt_tx.send(Evt::Status("i18n:toolbar.status_loading_model".to_string()));
                        match load_models(&models_dir, model_file_for(&lang)) {
                            Ok(m) => loaded = Some((lang.clone(), m)),
                            Err(e) => {
                                let _ = evt_tx.send(Evt::Error(e));
                                continue;
                            }
                        }
                    }
                    let Some((_, models)) = loaded.as_ref() else { continue };
                    let _ = evt_tx.send(Evt::Status("i18n:toolbar.status_listening".to_string()));
                    match run_session(models, &lang, &cmd_rx, &evt_tx) {
                        Ok(()) => {
                            let _ = evt_tx.send(Evt::Status("i18n:toolbar.status_stopped".to_string()));
                        }
                        Err(e) => {
                            let _ = evt_tx.send(Evt::Error(e));
                        }
                    }
                }
                Ok(Cmd::SetLang(lang)) => {
                    current_lang = lang;
                }
                Ok(Cmd::Stop) => {
                    // 沒在錄音時收到 Stop：回應 UI，避免卡在「停止中...」
                    let _ = evt_tx.send(Evt::Status("i18n:toolbar.status_standby".to_string()));
                }
                Ok(Cmd::Quit) => break,
                Err(_) => break,
            }
        }
    })
}
