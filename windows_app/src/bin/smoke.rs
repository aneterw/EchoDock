// 冒煙測試：把一個 WAV 檔餵給 EchoDock，印出串流與最終逐字稿
// 用法：smoke <wav 檔> [models 資料夾] [語言，預設 zh]

use std::path::PathBuf;
use tinyasr::{Models, Options, Session, DEFAULT_BEAM, SAMPLE_RATE};

fn gz_decompress(data: &[u8]) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut dec = flate2::read::GzDecoder::new(data);
    let mut out = Vec::new();
    dec.read_to_end(&mut out)?;
    Ok(out)
}

fn read_gz(dir: &std::path::Path, name: &str) -> Result<Vec<u8>, String> {
    let raw = std::fs::read(dir.join(name)).map_err(|e| format!("讀取 {name} 失敗：{e}"))?;
    gz_decompress(&raw).map_err(|e| format!("解壓 {name} 失敗：{e}"))
}

/// 極簡 WAV 解析：支援 16-bit PCM，單/多聲道 → 16 kHz 單聲道 f32
fn load_wav(path: &std::path::Path) -> Result<Vec<f32>, String> {
    let bytes = std::fs::read(path).map_err(|e| format!("讀取 WAV 失敗：{e}"))?;
    if bytes.len() < 12 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WAVE" {
        return Err("不是 RIFF/WAVE 檔".to_string());
    }
    let mut pos = 12;
    let mut channels = 0u16;
    let mut sample_rate = 0u32;
    let mut bits = 0u16;
    let mut format = 0u16;
    let mut data: Option<&[u8]> = None;
    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let body = &bytes[pos + 8..bytes.len().min(pos + 8 + size)];
        if id == b"fmt " && body.len() >= 16 {
            format = u16::from_le_bytes(body[0..2].try_into().unwrap());
            channels = u16::from_le_bytes(body[2..4].try_into().unwrap());
            sample_rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
            bits = u16::from_le_bytes(body[14..16].try_into().unwrap());
        } else if id == b"data" {
            data = Some(body);
        }
        pos += 8 + size + (size & 1);
    }
    if format != 1 || bits != 16 {
        return Err(format!("只支援 16-bit PCM（format={format}, bits={bits}）"));
    }
    if sample_rate != SAMPLE_RATE {
        return Err(format!("取樣率需為 {SAMPLE_RATE} Hz，實際為 {sample_rate} Hz"));
    }
    let channels = channels.max(1) as usize;
    let data = data.ok_or("找不到 data 區塊")?;
    let samples: Vec<i16> = data
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect();
    let mono: Vec<f32> = samples
        .chunks_exact(channels)
        .map(|ch| ch.iter().map(|&s| s as f32 / 32768.0).sum::<f32>() / channels as f32)
        .collect();
    Ok(mono)
}

fn join_words(words: &[tinyasr::Word]) -> String {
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

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let wav_path = PathBuf::from(args.get(1).expect("用法：smoke <wav 檔> [models 資料夾] [語言]"));
    let models_dir = args
        .get(2)
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|p| p.parent().map(|d| d.to_path_buf()))
                .unwrap_or_else(|| PathBuf::from("."))
                .join("models")
        });
    let lang = args.get(3).cloned().unwrap_or_else(|| "zh".to_string());

    eprintln!("[1/4] 載入模型：{}", models_dir.display());
    let model_file = if lang.starts_with("en") || lang.starts_with("es") || lang.starts_with("it") || lang.starts_with("pt") {
        "en-es-it-pt.tzf.gz"
    } else {
        "zh.tzf.gz"
    };
    let asr = read_gz(&models_dir, model_file).unwrap_or_else(|e| panic!("{e}"));
    let vad = read_gz(&models_dir, "silero_vad.onnx.gz").unwrap_or_else(|e| panic!("{e}"));
    let mut models = Models::load(tinyasr::Files { asr: &asr, vad: &vad })
        .unwrap_or_else(|e| panic!("載入模型失敗：{e}"));
    if std::env::var("SMOKE_NOPARA").is_err() {
        if let Ok(bytes) = read_gz(&models_dir, "tinypar.tpar.gz") {
            let _ = models.set_para(Some(&bytes));
        }
    }
    models.set_threads(4);
    eprintln!("[2/4] 模型載入成功，語言清單：{:?}，含 {lang}：{}", models.langs(), models.langs().iter().any(|l| l == &lang));

    let pcm = load_wav(&wav_path).unwrap_or_else(|e| panic!("{e}"));
    let secs = pcm.len() as f32 / SAMPLE_RATE as f32;
    eprintln!("[3/4] WAV 載入：{} 個樣本（{secs:.1} 秒）", pcm.len());

    if std::env::var("SMOKE_FULL").is_ok() {
        let beam = std::env::var("SMOKE_BEAM").ok().and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_BEAM);
        let mut t = tinyasr::Transcription::new(&models, &lang, beam)
            .unwrap_or_else(|e| panic!("建立 Transcription 失敗：{e}"));
        for c in pcm.chunks(SAMPLE_RATE as usize * 320 / 1000) {
            t.push(c);
        }
        t.finish();
        let mut all = String::new();
        for piece in t {
            let text: String = piece.iter().map(|w| {
                if w.join { w.text.clone() } else { format!(" {}", w.text) }
            }).collect();
            println!("PIECE: {}", text.trim());
            all.push_str(text.trim());
            all.push(' ');
        }
        println!("FULL: {}", all.trim());
        return;
    }

    let mut opt = Options::default();
    opt.beam = std::env::var("SMOKE_BEAM").ok().and_then(|v| v.parse().ok()).unwrap_or(DEFAULT_BEAM);
    let mut session = Session::new(&models, &lang, opt)
        .unwrap_or_else(|e| panic!("建立 Session 失敗：{e}"));

    eprintln!("[4/4] 開始辨識…");
    let mut commits: Vec<String> = Vec::new();
    let mut final_text = String::new();
    let mut handle = |ev: tinyasr::Event| match ev {
        tinyasr::Event::Commit(words) => {
            let t = join_words(&words);
            if !t.is_empty() {
                println!("COMMIT: {t}");
                commits.push(t);
            }
        }
        tinyasr::Event::Partial { open, tail } => {
            let mut t = join_words(&open);
            for w in &tail {
                if !t.is_empty() && !t.ends_with('\n') && !w.join {
                    t.push(' ');
                }
                t.push_str(&w.text);
            }
            if !t.is_empty() {
                if std::env::var("SMOKE_SPLIT").is_ok() {
                    println!("PARTIAL: open={:?} tail={:?}", join_words(&open), tail.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "));
                } else {
                    println!("PARTIAL: {t}");
                }
            }
        }
        tinyasr::Event::Replace(words) => {
            let t = join_words(&words);
            println!("REPLACE: {t}");
            final_text = t;
        }
        tinyasr::Event::Eou { .. } => {}
    };

    let chunk = SAMPLE_RATE as usize * 320 / 1000;
    for c in pcm.chunks(chunk) {
        for ev in session.push(c) {
            handle(ev);
        }
    }
    for ev in session.finish() {
        handle(ev);
    }

    if final_text.is_empty() {
        final_text = commits.join("");
    }
    println!("FINAL: {final_text}");
    if final_text.trim().is_empty() {
        eprintln!("結果：沒有任何文字（辨識失敗）");
        std::process::exit(1);
    }
    eprintln!("結果：辨識成功");
}
