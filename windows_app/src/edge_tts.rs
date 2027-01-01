// Pure-Rust Edge TTS WAV exporter with Sec-MS-GEC v2 DRM, safe chunking,
// WordBoundary slicing, pitch-preserving WSOLA time-alignment, and WAV output.
// Ported from srt-edge-tts to work directly inside EchoDock without external CLIs.

use std::path::Path;

pub use audio::AlignStats;
pub use client::TtsConfig;

/// A subtitle / transcript cue passed into the Edge TTS pipeline.
#[derive(Debug, Clone)]
pub struct InputCue {
    pub index: usize,
    pub start_ms: u64,
    pub end_ms: u64,
    pub text: String,
}

/// Options controlling Edge TTS WAV export.
#[derive(Debug, Clone)]
pub struct ExportOptions {
    pub voice: String,
    pub rate: String,
    pub pitch: String,
    pub volume: String,
    /// Maximum Unicode characters per WebSocket request (default 950).
    pub max_chars: usize,
    /// Merge adjacent cues when gap <= this value and previous cue is incomplete (default 150ms).
    pub merge_gap_ms: u64,
    /// Maximum pitch-preserving WSOLA speed-up ratio when a cue exceeds its time window (default 1.5).
    pub max_speed: f32,
    /// Remove all punctuation instead of keeping natural pause punctuation.
    pub strip_all_punct: bool,
    /// Align synthesized audio to cue timestamps when valid timestamps exist.
    pub align: bool,
    /// Optional minimum target end time in milliseconds (e.g. loaded recording duration).
    pub target_end_ms: Option<u64>,
    /// Maximum retries per chunk on transient errors (default 3).
    pub retries: usize,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            voice: "zh-CN-YunxiNeural".to_string(),
            rate: "+0%".to_string(),
            pitch: "+0Hz".to_string(),
            volume: "+0%".to_string(),
            max_chars: 950,
            merge_gap_ms: 150,
            max_speed: 1.5,
            strip_all_punct: false,
            align: true,
            target_end_ms: None,
            retries: 3,
        }
    }
}

/// Progress update emitted during export.
#[derive(Debug, Clone)]
pub enum ExportProgress {
    Chunk {
        current: usize,
        total: usize,
        chars: usize,
    },
    Assembling,
}

/// Summary returned after successful WAV export.
#[derive(Debug, Clone)]
pub struct ExportReport {
    pub sample_rate: u32,
    pub chunk_count: usize,
    pub cue_count: usize,
    pub aligned: bool,
    pub stats: AlignStats,
}

/// Map EchoDock's SAPI voice choice (id/name) and UI language to an Edge TTS Neural voice shortname.
pub fn resolve_edge_voice(
    voice_id: Option<&str>,
    voice_name: Option<&str>,
    app_lang: &str,
) -> String {
    // 1. Direct match if an explicit Edge/Azure neural voice shortname appears in id or name.
    static NEURAL_RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
        regex::Regex::new(r"(?i)\b([a-z]{2}-[a-z]{2}-[a-z0-9]+neural)\b").unwrap()
    });
    for candidate in [voice_id, voice_name].into_iter().flatten() {
        if let Some(cap) = NEURAL_RE.captures(candidate) {
            return normalize_neural_case(&cap[1]);
        }
    }

    // 2. Match known NaturalVoiceSAPIAdapter / SAPI voice names & locales.
    let combined = format!(
        "{} {}",
        voice_id.unwrap_or(""),
        voice_name.unwrap_or("")
    );
    let lower = combined.to_ascii_lowercase();

    // Known Chinese voices (common in EchoDock / NaturalVoiceSAPIAdapter)
    const KNOWN_VOICES: &[(&str, &str)] = &[
        ("hsiaochen", "zh-TW-HsiaoChenNeural"),
        ("hsiaoyu", "zh-TW-HsiaoYuNeural"),
        ("yunjhe", "zh-TW-YunJheNeural"),
        ("hiugaai", "zh-HK-HiuGaaiNeural"),
        ("hiumaan", "zh-HK-HiuMaanNeural"),
        ("wanlung", "zh-HK-WanLungNeural"),
        ("xiaoxiao", "zh-CN-XiaoxiaoNeural"),
        ("xiaoyi", "zh-CN-XiaoyiNeural"),
        ("yunjian", "zh-CN-YunjianNeural"),
        ("yunxi", "zh-CN-YunxiNeural"),
        ("yunxia", "zh-CN-YunxiaNeural"),
        ("yunyang", "zh-CN-YunyangNeural"),
        ("xiaobei", "zh-CN-liaoning-XiaobeiNeural"),
        ("xiaoni", "zh-CN-shaanxi-XiaoniNeural"),
        ("nanami", "ja-JP-NanamiNeural"),
        ("keita", "ja-JP-KeitaNeural"),
        ("sunhi", "ko-KR-SunHiNeural"),
        ("injoon", "ko-KR-InJoonNeural"),
        ("aria", "en-US-AriaNeural"),
        ("jenny", "en-US-JennyNeural"),
        ("guy", "en-US-GuyNeural"),
        ("andrew", "en-US-AndrewNeural"),
        ("ava", "en-US-AvaNeural"),
        ("brian", "en-US-BrianNeural"),
        ("emma", "en-US-EmmaNeural"),
        ("sonia", "en-GB-SoniaNeural"),
        ("ryan", "en-GB-RyanNeural"),
    ];
    for &(needle, edge_voice) in KNOWN_VOICES {
        if lower.contains(needle) {
            return edge_voice.to_string();
        }
    }

    // 3. Fallback by selected voice locale hint.
    if lower.contains("taiwan") || lower.contains("zh-tw") || lower.contains("zhtw") {
        return "zh-TW-HsiaoChenNeural".to_string();
    }
    if lower.contains("hong kong") || lower.contains("zh-hk") || lower.contains("zhhk") {
        return "zh-HK-HiuMaanNeural".to_string();
    }
    if lower.contains("simplified") || lower.contains("zh-cn") || lower.contains("zhcn") {
        return "zh-CN-YunxiNeural".to_string();
    }
    if lower.contains("japanese") || lower.contains("ja-jp") || lower.contains("jajp") {
        return "ja-JP-NanamiNeural".to_string();
    }
    if lower.contains("korean") || lower.contains("ko-kr") || lower.contains("kokr") {
        return "ko-KR-SunHiNeural".to_string();
    }
    if lower.contains("en-gb") || lower.contains("united kingdom") {
        return "en-GB-SoniaNeural".to_string();
    }
    if lower.contains("en-us") || lower.contains("united states") {
        return "en-US-AriaNeural".to_string();
    }

    // 4. Fallback by EchoDock UI language.
    match app_lang {
        "zh-Hant" => "zh-TW-HsiaoChenNeural".to_string(),
        "zh-Hans" => "zh-CN-YunxiNeural".to_string(),
        "ja" => "ja-JP-NanamiNeural".to_string(),
        "ko" => "ko-KR-SunHiNeural".to_string(),
        "en" => "en-US-AriaNeural".to_string(),
        _ => "zh-CN-YunxiNeural".to_string(),
    }
}

fn normalize_neural_case(s: &str) -> String {
    let parts: Vec<&str> = s.split('-').collect();
    if parts.len() == 3 {
        let name = parts[2];
        let trimmed = name
            .strip_suffix("neural")
            .or_else(|| name.strip_suffix("Neural"))
            .or_else(|| name.strip_suffix("NEURAL"))
            .unwrap_or(name);
        let mut chars = trimmed.chars();
        let cap_name = match chars.next() {
            Some(c) => format!("{}{}", c.to_ascii_uppercase(), chars.as_str()),
            None => String::new(),
        };
        format!(
            "{}-{}-{}Neural",
            parts[0].to_ascii_lowercase(),
            parts[1].to_ascii_uppercase(),
            cap_name
        )
    } else {
        s.to_string()
    }
}

/// Blocking entrypoint: synthesize cues into a WAV file using an internal Tokio runtime.
pub fn export_cues_to_wav_blocking(
    raw_cues: &[InputCue],
    output_path: &Path,
    options: &ExportOptions,
    mut on_progress: impl FnMut(ExportProgress),
) -> Result<ExportReport, String> {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("建立非同步執行環境失敗：{e}"))?;
    rt.block_on(export_cues_to_wav_async(
        raw_cues,
        output_path,
        options,
        &mut on_progress,
    ))
}

async fn export_cues_to_wav_async(
    raw_cues: &[InputCue],
    output_path: &Path,
    options: &ExportOptions,
    on_progress: &mut impl FnMut(ExportProgress),
) -> Result<ExportReport, String> {
    let cues = segment::clean_and_normalize_cues(raw_cues, options.strip_all_punct);
    if cues.is_empty() {
        return Err("清理後沒有可供合成的有效文字".to_string());
    }

    let has_valid_timing = cues
        .iter()
        .any(|c| c.end_ms > c.start_ms + 50 && c.end_ms > 0)
        && (cues.len() > 1 || cues[0].start_ms > 0 || cues[0].end_ms > 100);
    let do_align = options.align && has_valid_timing;

    let cue_end_ms = cues.last().map(|c| c.end_ms).unwrap_or(0);
    let target_end_ms = options.target_end_ms.unwrap_or(0).max(cue_end_ms);

    let segments = segment::group_cues_into_segments(&cues, options.merge_gap_ms);
    let chunks = segment::chunk_segments(&segments, options.max_chars);
    if chunks.is_empty() {
        return Err("分段後沒有可合成的內容".to_string());
    }

    let config = TtsConfig {
        voice: options.voice.clone(),
        rate: options.rate.clone(),
        pitch: options.pitch.clone(),
        volume: options.volume.clone(),
    };

    let mut all_clips = Vec::new();
    let mut seq_chunks = Vec::new();
    let mut actual_sr = audio::SAMPLE_RATE;
    let total_chunks = chunks.len();

    for ch in &chunks {
        on_progress(ExportProgress::Chunk {
            current: ch.chunk_index,
            total: total_chunks,
            chars: ch.char_count,
        });

        let res = client::synthesize_with_retry(&ch.text, &config, options.retries)
            .await
            .map_err(|e| format!("第 {}/{} 批合成失敗：{e}", ch.chunk_index, total_chunks))?;

        let (pcm, sr) = audio::decode_mp3_to_f32(&res.mp3_bytes)
            .map_err(|e| format!("第 {}/{} 批 MP3 解碼失敗：{e}", ch.chunk_index, total_chunks))?;
        actual_sr = sr;

        if do_align {
            let clips = audio::slice_chunk_by_boundaries(&pcm, sr, &res.boundaries, &ch.segments);
            all_clips.extend(clips);
        } else {
            seq_chunks.push(pcm);
        }
    }

    on_progress(ExportProgress::Assembling);

    let (final_pcm, stats) = if do_align {
        audio::assemble_timeline(&all_clips, actual_sr, options.max_speed, target_end_ms)
    } else {
        audio::assemble_sequential(&seq_chunks, actual_sr)
    };

    audio::write_wav_i16(output_path, &final_pcm, actual_sr)?;

    Ok(ExportReport {
        sample_rate: actual_sr,
        chunk_count: total_chunks,
        cue_count: cues.len(),
        aligned: do_align,
        stats,
    })
}

// ============================================================================
// DRM token generation (Sec-MS-GEC v2) & HTTP Date clock-skew adjustment
// ============================================================================
mod drm {
    use std::sync::atomic::{AtomicI64, Ordering};
    use std::time::{SystemTime, UNIX_EPOCH};

    pub const TRUSTED_CLIENT_TOKEN: &str = "6A5AA1D4EAFF4E9FB37E23D68491D6F4";
    pub const CHROMIUM_MAJOR_VERSION: &str = "143";
    pub const SEC_MS_GEC_VERSION: &str = "2-143.0.3650.75";

    const WIN_EPOCH: f64 = 11_644_473_600.0;
    const S_TO_100NS: f64 = 10_000_000.0;

    static CLOCK_SKEW_MS: AtomicI64 = AtomicI64::new(0);

    const SHA256_INITIAL: [u32; 8] = [
        0x6A09E667, 0xBB67AE85, 0x3C6EF372, 0xA54FF53A, 0x510E527F, 0x9B05688C, 0x1F83D9AB,
        0x5BE0CD19,
    ];

    const SHA256_STATE: [u32; 8] = [
        0xFD9FBEA2, 0x91243CE7, 0xBE499094, 0xCD2E1E0A, 0x6C006F49, 0x04BD35AB, 0xFEB0A7E4,
        0x03EFFBD2,
    ];

    const SHA256_SCHEDULE: [u32; 14] = [
        0xEB24BF9E, 0x1558691F, 0xA0C09EE2, 0x0CFA32BA, 0xA622EE8C, 0xD1DD9491, 0xC0DD25A0,
        0xF9E70AB6, 0xF0C31573, 0x7058CE4E, 0x7188E606, 0x00E5AB33, 0xD258B060, 0x72766564,
    ];

    const SHA256_ROUND_CONSTANTS: [u32; 64] = [
        0x428A2F98, 0x71374491, 0xB5C0FBCF, 0xE9B5DBA5, 0x3956C25B, 0x59F111F1, 0x923F82A4,
        0xAB1C5ED5, 0xD807AA98, 0x12835B01, 0x243185BE, 0x550C7DC3, 0x72BE5D74, 0x80DEB1FE,
        0x9BDC06A7, 0xC19BF174, 0xE49B69C1, 0xEFBE4786, 0x0FC19DC6, 0x240CA1CC, 0x2DE92C6F,
        0x4A7484AA, 0x5CB0A9DC, 0x76F988DA, 0x983E5152, 0xA831C66D, 0xB00327C8, 0xBF597FC7,
        0xC6E00BF3, 0xD5A79147, 0x06CA6351, 0x14292967, 0x27B70A85, 0x2E1B2138, 0x4D2C6DFC,
        0x53380D13, 0x650A7354, 0x766A0ABB, 0x81C2C92E, 0x92722C85, 0xA2BFE8A1, 0xA81A664B,
        0xC24B8B70, 0xC76C51A3, 0xD192E819, 0xD6990624, 0xF40E3585, 0x106AA070, 0x19A4C116,
        0x1E376C08, 0x2748774C, 0x34B0BCB5, 0x391C0CB3, 0x4ED8AA4A, 0x5B9CCA4F, 0x682E6FF3,
        0x748F82EE, 0x78A5636F, 0x84C87814, 0x8CC70208, 0x90BEFFFA, 0xA4506CEB, 0xBEF9A3F7,
        0xC67178F2,
    ];

    const SHA256_ADJUSTMENT: u32 = 0xC9DC06A7;
    const SHA256_SIGMA0_ADJUSTMENT: u32 = 0x059C0B80;
    const SHA256_SIGMA1_ADJUSTMENT: u32 = 0x000B92C0;

    const CS64_COEFFICIENTS: [(u32, u32); 14] = [
        (0xE82E91B1, 0xB32700D0),
        (0x44DE24C6, 0x88DFF51D),
        (0x3BEB65BC, 0x29514038),
        (0xC89C5933, 0xB328CBDF),
        (0x8D1EC211, 0xD405B4D5),
        (0x314EF5D5, 0x26E55F3C),
        (0xE92491B1, 0x607801C6),
        (0xF0A5B9D5, 0x82B2C1FB),
        (0x06064CF3, 0xFA51A3DA),
        (0xDA79FA60, 0x207CC464),
        (0xBED20560, 0x3C3C74F3),
        (0x89F9C9F8, 0xD2D14B61),
        (0x35FA38C6, 0xBB04A2C1),
        (0xCB49E3C6, 0xC5626167),
    ];

    const CS64_FACTOR: u32 = 0x82893933;
    const CS64_ADJUSTMENT0: u32 = 0xF2F90B1A;
    const CS64_ADJUSTMENT1: u32 = 0x0B1A0000;

    #[inline]
    fn rol16(v: u32) -> u32 {
        v.rotate_left(16)
    }

    #[inline]
    fn sigma0(v: u32) -> u32 {
        v.rotate_right(7) ^ v.rotate_right(18) ^ (v >> 3)
    }

    #[inline]
    fn sigma1(v: u32) -> u32 {
        v.rotate_right(17) ^ v.rotate_right(19) ^ (v >> 10)
    }

    fn words_le4_even(data: &[u8]) -> Vec<u32> {
        let pad = (4 - (data.len() % 4)) % 4;
        let mut padded = Vec::with_capacity(data.len() + pad + 4);
        padded.extend_from_slice(data);
        padded.resize(data.len() + pad, 0);
        let mut words: Vec<u32> = padded
            .chunks_exact(4)
            .map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]]))
            .collect();
        if words.len() % 2 == 1 {
            words.push(0);
        }
        words
    }

    fn expand_sha256_schedule(words: &mut Vec<u32>, first_word: usize) {
        for i in first_word..64 {
            let s1 = sigma1(words[i - 2]);
            let s0 = sigma0(words[i - 15]);
            let w = s1
                .wrapping_add(words[i - 7])
                .wrapping_add(s0)
                .wrapping_add(words[i - 16]);
            words.push(w);
        }
    }

    fn sha256_rounds(state: [u32; 8], words: &[u32], first_round: usize) -> [u32; 8] {
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = state;
        for i in first_round..64 {
            let k = if first_round == 14 && i == 14 {
                SHA256_ADJUSTMENT
            } else {
                SHA256_ROUND_CONSTANTS[i]
            };
            let big_s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = h
                .wrapping_add(big_s1)
                .wrapping_add(ch)
                .wrapping_add(k)
                .wrapping_add(words[i]);
            let big_s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = big_s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        [a, b, c, d, e, f, g, h]
    }

    fn sha256_init(prefix7: &[u8]) -> [u32; 8] {
        let mut words = vec![0u32; 14];
        words.push(u32::from_be_bytes([0, prefix7[0], prefix7[1], prefix7[2]]));
        words.push(u32::from_be_bytes([
            prefix7[3], prefix7[4], prefix7[5], prefix7[6],
        ]));

        for i in 16..30 {
            let mut v = SHA256_SCHEDULE[i - 16];
            if i - 2 >= 14 {
                let s1 = if i == 16 {
                    sigma1(words[i - 2]) ^ SHA256_SIGMA1_ADJUSTMENT
                } else {
                    sigma1(words[i - 2])
                };
                v = v.wrapping_add(s1);
            }
            if i - 7 >= 14 {
                v = v.wrapping_add(words[i - 7]);
            }
            if i - 15 >= 14 {
                let s0 = if i == 29 {
                    sigma0(words[i - 15]) ^ SHA256_SIGMA0_ADJUSTMENT
                } else {
                    sigma0(words[i - 15])
                };
                v = v.wrapping_add(s0);
            }
            words.push(v);
        }

        let w30 = sigma1(words[28])
            .wrapping_add(words[23])
            .wrapping_add(sigma0(words[15]))
            .wrapping_add(words[14])
            .wrapping_add(SHA256_ADJUSTMENT)
            .wrapping_sub(SHA256_ROUND_CONSTANTS[14]);
        words.push(w30);

        expand_sha256_schedule(&mut words, 31);
        let working = sha256_rounds(SHA256_STATE, &words, 14);
        let mut out = [0u32; 8];
        for i in 0..8 {
            out[i] = SHA256_INITIAL[i].wrapping_add(working[i]);
        }
        out
    }

    fn sha256_digest(data: &[u8]) -> [u8; 32] {
        assert!(data.len() >= 7, "Token salt must contain at least 7 bytes");
        let length = 57 + data.len();
        let mut padded = Vec::with_capacity(data.len() + 72);
        padded.extend_from_slice(&data[7..]);
        padded.push(0x80);
        let zero_pad = (55usize.wrapping_sub(length)) % 64;
        padded.resize(padded.len() + zero_pad, 0);
        padded.extend_from_slice(&((length as u64) * 8).to_be_bytes());

        let mut state = sha256_init(&data[..7]);
        for block in padded.chunks_exact(64) {
            let mut words: Vec<u32> = block
                .chunks_exact(4)
                .map(|c| u32::from_be_bytes([c[0], c[1], c[2], c[3]]))
                .collect();
            expand_sha256_schedule(&mut words, 16);
            let working = sha256_rounds(state, &words, 0);
            for i in 0..8 {
                state[i] = state[i].wrapping_add(working[i]);
            }
        }

        let mut out = [0u8; 32];
        for (i, w) in state.iter().enumerate() {
            out[i * 4..(i + 1) * 4].copy_from_slice(&w.to_be_bytes());
        }
        out
    }

    fn cs64_digest(data: &[u8], digest: &[u8; 32]) -> (u32, u32) {
        let key_a = u32::from_le_bytes([digest[0], digest[1], digest[2], digest[3]]) | 1;
        let key_b = u32::from_le_bytes([digest[4], digest[5], digest[6], digest[7]]) | 1;
        let factors = [key_a.wrapping_mul(CS64_FACTOR), key_b.wrapping_mul(CS64_FACTOR)];

        let mut terms = Vec::with_capacity(14 + data.len() / 4 + 4);
        let mut offsets = Vec::with_capacity(14 + data.len() / 4 + 4);
        for (i, &(coeff, off)) in CS64_COEFFICIENTS.iter().enumerate() {
            terms.push(coeff.wrapping_mul(factors[i % 2]));
            offsets.push(off);
        }

        let mut prefixed = Vec::with_capacity(1 + data.len());
        prefixed.push(0);
        prefixed.extend_from_slice(data);
        for (i, word) in words_le4_even(&prefixed).into_iter().enumerate() {
            let mut term = word.wrapping_mul(if i % 2 == 0 { key_a } else { key_b });
            let mut offset =
                rol16(word).wrapping_mul(if i % 2 == 0 { 0xEF0569FB } else { 0xC31713DB });
            if i == 0 {
                term = term.wrapping_add(CS64_ADJUSTMENT0.wrapping_mul(factors[0]));
                offset = offset.wrapping_add(CS64_ADJUSTMENT1);
            }
            terms.push(term);
            offsets.push(offset);
        }

        let mut swap_acc: u32 = 0;
        let mut swap_last: u32 = 0;
        let mut state: u32 = 0;
        let mut acc: u32 = 0;

        for i in (0..terms.len()).step_by(2) {
            let x = terms[i];
            let y = terms[i + 1];

            let t = rol16(offsets[i].wrapping_add(x));
            let q = t.wrapping_mul(0x76F50F34);
            swap_acc = swap_acc.wrapping_add(rol16(q).wrapping_mul(0xC3EFEA97).wrapping_add(q));

            let t = rol16(offsets[i + 1].wrapping_add(y));
            let q = t.wrapping_mul(0x1881CE3C);
            swap_last = rol16(q).wrapping_mul(0x35BD1EC9).wrapping_add(q);
            swap_acc = swap_acc.wrapping_add(swap_last);

            state = state.wrapping_mul(key_a).wrapping_add(x);
            state = rol16(state).wrapping_mul(0xCF98B111);
            state = rol16(state).wrapping_mul(0x87085B9F);
            state = rol16(state).wrapping_mul(0x12CEB96D);
            state = rol16(state).wrapping_mul(0x257E1D83);
            acc = acc.wrapping_add(state);

            let t = state.wrapping_mul(key_b).wrapping_add(y);
            let t = rol16(t).wrapping_mul(0xA27416F5);
            let t = rol16(t).wrapping_mul(0xD38396FF);
            state = rol16(rol16(t).wrapping_mul(0x7C932B89)).wrapping_mul(0xBFA49F69);
            acc = acc.wrapping_add(state);
        }

        (swap_last ^ state, swap_acc ^ acc)
    }

    fn to_hex_upper(bytes: &[u8]) -> String {
        const HEX: &[u8; 16] = b"0123456789ABCDEF";
        let mut s = String::with_capacity(bytes.len() * 2);
        for &b in bytes {
            s.push(HEX[(b >> 4) as usize] as char);
            s.push(HEX[(b & 0x0F) as usize] as char);
        }
        s
    }

    pub fn current_unix_timestamp() -> f64 {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs_f64();
        now + (CLOCK_SKEW_MS.load(Ordering::Relaxed) as f64 / 1000.0)
    }

    pub fn generate_sec_ms_gec_v2_at(unix_timestamp: f64) -> String {
        let mut ticks = unix_timestamp + WIN_EPOCH;
        ticks -= ticks % 300.0;
        ticks *= S_TO_100NS;
        let payload = format!("{ticks:.0}{TRUSTED_CLIENT_TOKEN}");
        let digest = sha256_digest(payload.as_bytes());
        let (w0, w1) = cs64_digest(payload.as_bytes(), &digest);
        let mut cs_bytes = [0u8; 8];
        cs_bytes[0..4].copy_from_slice(&w0.to_le_bytes());
        cs_bytes[4..8].copy_from_slice(&w1.to_le_bytes());
        format!("{}-{}", to_hex_upper(&cs_bytes), to_hex_upper(&digest))
    }

    pub fn generate_sec_ms_gec() -> String {
        generate_sec_ms_gec_v2_at(current_unix_timestamp())
    }

    pub fn generate_muid() -> String {
        uuid::Uuid::new_v4().simple().to_string().to_ascii_uppercase()
    }

    pub fn adjust_clock_skew_from_http_date(date_header: &str) -> bool {
        if let Some(server_ts) = parse_rfc2822_gmt(date_header) {
            let local_ts = current_unix_timestamp();
            let diff_ms = ((server_ts - local_ts) * 1000.0).round() as i64;
            CLOCK_SKEW_MS.fetch_add(diff_ms, Ordering::Relaxed);
            return true;
        }
        false
    }

    pub fn js_date_string() -> String {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs() as i64;
        let days = secs.div_euclid(86_400);
        let sod = secs.rem_euclid(86_400);
        let hour = sod / 3600;
        let minute = (sod % 3600) / 60;
        let second = sod % 60;
        let (year, month, day) = civil_from_days(days);
        let wday = (days + 4).rem_euclid(7) as usize;
        const WDAYS: [&str; 7] = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
        const MONTHS: [&str; 12] = [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ];
        format!(
            "{} {} {:02} {:04} {:02}:{:02}:{:02} GMT+0000 (Coordinated Universal Time)",
            WDAYS[wday],
            MONTHS[(month - 1) as usize],
            day,
            year,
            hour,
            minute,
            second
        )
    }

    fn civil_from_days(z: i64) -> (i64, u32, u32) {
        let z = z + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z.rem_euclid(146_097) as u64;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
        let y = yoe as i64 + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let y = if m <= 2 { y + 1 } else { y };
        (y, m as u32, d as u32)
    }

    fn days_from_civil(y: i64, m: u32, d: u32) -> i64 {
        let y = if m <= 2 { y - 1 } else { y };
        let era = y.div_euclid(400);
        let yoe = y.rem_euclid(400) as u64;
        let m = m as u64;
        let d = d as u64;
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe as i64 - 719_468
    }

    fn parse_rfc2822_gmt(s: &str) -> Option<f64> {
        let parts: Vec<&str> = s.split_whitespace().collect();
        if parts.len() < 5 {
            return None;
        }
        let idx = if parts[0].ends_with(',') { 1 } else { 0 };
        if parts.len() < idx + 4 {
            return None;
        }
        let day: u32 = parts[idx].parse().ok()?;
        let month: u32 = match parts[idx + 1].to_ascii_lowercase().as_str() {
            "jan" => 1,
            "feb" => 2,
            "mar" => 3,
            "apr" => 4,
            "may" => 5,
            "jun" => 6,
            "jul" => 7,
            "aug" => 8,
            "sep" => 9,
            "oct" => 10,
            "nov" => 11,
            "dec" => 12,
            _ => return None,
        };
        let year: i64 = parts[idx + 2].parse().ok()?;
        let hms: Vec<&str> = parts[idx + 3].split(':').collect();
        if hms.len() != 3 {
            return None;
        }
        let hour: i64 = hms[0].parse().ok()?;
        let minute: i64 = hms[1].parse().ok()?;
        let second: i64 = hms[2].parse().ok()?;
        let days = days_from_civil(year, month, day);
        Some((days * 86_400 + hour * 3600 + minute * 60 + second) as f64)
    }
}

// ============================================================================
// WebSocket Edge TTS client with WordBoundary metadata & retry
// ============================================================================
mod client {
    use super::drm::{
        adjust_clock_skew_from_http_date, generate_muid, generate_sec_ms_gec, js_date_string,
        CHROMIUM_MAJOR_VERSION, SEC_MS_GEC_VERSION, TRUSTED_CLIENT_TOKEN,
    };
    use futures::{SinkExt, StreamExt};
    use serde::Deserialize;
    use std::time::Duration;
    use tokio_tungstenite::connect_async;
    use tokio_tungstenite::tungstenite::client::IntoClientRequest;
    use tokio_tungstenite::tungstenite::http::HeaderValue;
    use tokio_tungstenite::tungstenite::{Error as WsError, Message};
    use uuid::Uuid;

    pub const TICKS_PER_SECOND: f64 = 10_000_000.0;

    #[derive(Debug, Clone)]
    pub struct TtsConfig {
        pub voice: String,
        pub rate: String,
        pub pitch: String,
        pub volume: String,
    }

    #[derive(Debug, Clone)]
    pub struct WordBoundary {
        pub offset_ticks: u64,
        pub duration_ticks: u64,
        pub text: String,
    }

    #[derive(Debug, Clone)]
    pub struct TtsResult {
        pub mp3_bytes: Vec<u8>,
        pub boundaries: Vec<WordBoundary>,
    }

    #[derive(Debug, Deserialize)]
    struct MetadataEnvelope {
        #[serde(rename = "Metadata")]
        metadata: Vec<MetadataItem>,
    }

    #[derive(Debug, Deserialize)]
    struct MetadataItem {
        #[serde(rename = "Type")]
        kind: String,
        #[serde(rename = "Data")]
        data: Option<MetadataData>,
    }

    #[derive(Debug, Deserialize)]
    struct MetadataData {
        #[serde(rename = "Offset")]
        offset: Option<u64>,
        #[serde(rename = "Duration")]
        duration: Option<u64>,
        text: Option<MetadataText>,
    }

    #[derive(Debug, Deserialize)]
    struct MetadataText {
        #[serde(rename = "Text")]
        text: String,
    }

    pub async fn synthesize_with_retry(
        text: &str,
        config: &TtsConfig,
        max_retries: usize,
    ) -> Result<TtsResult, String> {
        let mut last_err = None;
        for attempt in 0..=max_retries {
            match synthesize_once(text, config).await {
                Ok(res) => return Ok(res),
                Err(err) => {
                    last_err = Some(err);
                    if attempt < max_retries {
                        let backoff_ms = 700 * (1u64 << attempt.min(4));
                        tokio::time::sleep(Duration::from_millis(backoff_ms)).await;
                    }
                }
            }
        }
        Err(last_err.unwrap_or_else(|| "Edge TTS 合成失敗".to_string()))
    }

    async fn synthesize_once(text: &str, config: &TtsConfig) -> Result<TtsResult, String> {
        let conn_id = Uuid::new_v4().simple().to_string();
        let gec = generate_sec_ms_gec();
        let url = format!(
            "wss://speech.platform.bing.com/consumer/speech/synthesize/readaloud/edge/v1\
             ?TrustedClientToken={TRUSTED_CLIENT_TOKEN}&ConnectionId={conn_id}\
             &Sec-MS-GEC={gec}&Sec-MS-GEC-Version={SEC_MS_GEC_VERSION}"
        );

        let mut request = url
            .into_client_request()
            .map_err(|e| format!("建立 WebSocket 請求失敗：{e}"))?;
        let ua = format!(
            "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 \
             (KHTML, like Gecko) Chrome/{CHROMIUM_MAJOR_VERSION}.0.0.0 Safari/537.36 \
             Edg/{CHROMIUM_MAJOR_VERSION}.0.0.0"
        );
        let muid_cookie = format!("muid={};", generate_muid());
        let headers = request.headers_mut();
        headers.insert("Pragma", HeaderValue::from_static("no-cache"));
        headers.insert("Cache-Control", HeaderValue::from_static("no-cache"));
        headers.insert(
            "Origin",
            HeaderValue::from_static("chrome-extension://jdiccldimpdaibmpdkjnbmckianbfold"),
        );
        headers.insert(
            "User-Agent",
            HeaderValue::from_str(&ua).map_err(|e| format!("無效的 User-Agent：{e}"))?,
        );
        headers.insert("Accept-Language", HeaderValue::from_static("en-US,en;q=0.9"));
        headers.insert(
            "Accept-Encoding",
            HeaderValue::from_static("gzip, deflate, br"),
        );
        headers.insert(
            "Cookie",
            HeaderValue::from_str(&muid_cookie).map_err(|e| format!("無效的 Cookie：{e}"))?,
        );

        let (mut ws, _) = match tokio::time::timeout(Duration::from_secs(20), connect_async(request))
            .await
            .map_err(|_| "連線 Edge TTS 逾時".to_string())?
        {
            Ok(pair) => pair,
            Err(WsError::Http(resp)) => {
                if let Some(date) = resp.headers().get("Date").and_then(|v| v.to_str().ok()) {
                    adjust_clock_skew_from_http_date(date);
                }
                return Err(format!("Edge TTS HTTP 握手失敗：status {}", resp.status()));
            }
            Err(e) => return Err(format!("無法連線至 Edge TTS WebSocket：{e}")),
        };

        // 1. speech.config requesting 24kHz 48kbps mono MP3 + WordBoundary metadata
        let speech_config = format!(
            "X-Timestamp:{}\r\n\
             Content-Type:application/json; charset=utf-8\r\n\
             Path:speech.config\r\n\r\n\
             {{\"context\":{{\"synthesis\":{{\"audio\":{{\"metadataoptions\":{{\"sentenceBoundaryEnabled\":\"false\",\"wordBoundaryEnabled\":\"true\"}},\"outputFormat\":\"audio-24khz-48kbitrate-mono-mp3\"}}}}}}}}\r\n",
            js_date_string()
        );
        ws.send(Message::Text(speech_config))
            .await
            .map_err(|e| format!("傳送 speech.config 失敗：{e}"))?;

        // 2. SSML payload
        let request_id = Uuid::new_v4().simple().to_string();
        let ssml = format!(
            "<speak version='1.0' xmlns='http://www.w3.org/2001/10/synthesis' xml:lang='en-US'>\
             <voice name='{}'>\
             <prosody pitch='{}' rate='{}' volume='{}'>{}</prosody>\
             </voice></speak>",
            xml_escape(&config.voice),
            xml_escape(&config.pitch),
            xml_escape(&config.rate),
            xml_escape(&config.volume),
            xml_escape(text)
        );
        let ssml_msg = format!(
            "X-RequestId:{request_id}\r\n\
             Content-Type:application/ssml+xml\r\n\
             X-Timestamp:{}Z\r\n\
             Path:ssml\r\n\r\n\
             {ssml}",
            js_date_string()
        );
        ws.send(Message::Text(ssml_msg))
            .await
            .map_err(|e| format!("傳送 SSML 失敗：{e}"))?;

        let mut mp3_bytes = Vec::new();
        let mut boundaries = Vec::new();

        // 3. Receive audio chunks and WordBoundary events until turn.end
        loop {
            let next = tokio::time::timeout(Duration::from_secs(60), ws.next())
                .await
                .map_err(|_| "等待 Edge TTS 回應逾時".to_string())?;
            let Some(msg) = next else {
                break;
            };
            match msg.map_err(|e| format!("讀取 WebSocket 訊息失敗：{e}"))? {
                Message::Text(txt) => {
                    let Some((hdr, body)) = txt.split_once("\r\n\r\n") else {
                        continue;
                    };
                    let path = find_header(hdr, "Path").unwrap_or("");
                    match path {
                        "audio.metadata" => {
                            if let Ok(env) = serde_json::from_str::<MetadataEnvelope>(body) {
                                for item in env.metadata {
                                    if item.kind == "WordBoundary" {
                                        if let Some(d) = item.data {
                                            if let (Some(offset), Some(duration), Some(t)) =
                                                (d.offset, d.duration, d.text)
                                            {
                                                boundaries.push(WordBoundary {
                                                    offset_ticks: offset,
                                                    duration_ticks: duration,
                                                    text: xml_unescape(&t.text),
                                                });
                                            }
                                        }
                                    }
                                }
                            }
                        }
                        "turn.end" => break,
                        _ => {}
                    }
                }
                Message::Binary(bin) => {
                    if bin.len() < 2 {
                        continue;
                    }
                    let header_len = u16::from_be_bytes([bin[0], bin[1]]) as usize;
                    if 2 + header_len > bin.len() {
                        continue;
                    }
                    let hdr = std::str::from_utf8(&bin[2..2 + header_len]).unwrap_or("");
                    let data = &bin[2 + header_len..];
                    if find_header(hdr, "Path") == Some("audio") && !data.is_empty() {
                        mp3_bytes.extend_from_slice(data);
                    }
                }
                Message::Close(_) => break,
                Message::Ping(p) => {
                    let _ = ws.send(Message::Pong(p)).await;
                }
                _ => {}
            }
        }

        let _ = ws.close(None).await;

        if mp3_bytes.is_empty() {
            return Err("未收到音訊資料（請確認 voice 名稱與網路連線）".to_string());
        }

        Ok(TtsResult {
            mp3_bytes,
            boundaries,
        })
    }

    fn find_header<'a>(headers: &'a str, key: &str) -> Option<&'a str> {
        for line in headers.split("\r\n") {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case(key) {
                    return Some(v.trim());
                }
            }
        }
        None
    }

    fn xml_escape(s: &str) -> String {
        let mut out = String::with_capacity(s.len());
        for ch in s.chars() {
            match ch {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '\'' => out.push_str("&apos;"),
                '"' => out.push_str("&quot;"),
                c if (c as u32) < 32 && c != '\n' && c != '\r' && c != '\t' => out.push(' '),
                c => out.push(c),
            }
        }
        out
    }

    fn xml_unescape(s: &str) -> String {
        s.replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&")
    }
}

// ============================================================================
// Cue cleaning, semantic grouping, and <= 950-char chunking
// ============================================================================
mod segment {
    use super::InputCue;

    #[derive(Debug, Clone)]
    pub struct Segment {
        pub start_ms: u64,
        pub end_ms: u64,
        pub first_cue_index: usize,
        pub last_cue_index: usize,
        pub text: String,
        pub match_key: String,
    }

    #[derive(Debug, Clone)]
    pub struct TtsChunk {
        pub chunk_index: usize,
        pub text: String,
        pub char_count: usize,
        pub segments: Vec<Segment>,
    }

    pub fn clean_and_normalize_cues(raw: &[InputCue], strip_all_punct: bool) -> Vec<InputCue> {
        let mut out = Vec::new();
        for cue in raw {
            let cleaned = clean_subtitle_text(&cue.text, strip_all_punct);
            if cleaned.is_empty() || normalize_for_match(&cleaned).is_empty() {
                continue;
            }
            out.push(InputCue {
                index: cue.index,
                start_ms: cue.start_ms,
                end_ms: cue.end_ms.max(cue.start_ms + 50),
                text: cleaned,
            });
        }
        out.sort_by_key(|c| (c.start_ms, c.index));
        out
    }

    pub fn clean_subtitle_text(input: &str, strip_all_punct: bool) -> String {
        let no_tags = strip_markup_tags(input);
        let no_ts = strip_embedded_timestamps(&no_tags);
        let mut out = String::with_capacity(no_ts.len());
        let mut last_was_space = true;

        for ch in no_ts.chars() {
            let code = ch as u32;
            if code < 32
                || (0x7F..=0x9F).contains(&code)
                || matches!(
                    ch,
                    '\u{200B}'..='\u{200F}'
                        | '\u{202A}'..='\u{202E}'
                        | '\u{2060}'..='\u{206F}'
                        | '\u{FEFF}'
                        | '\u{FFFD}'
                )
            {
                if !last_was_space {
                    out.push(' ');
                    last_was_space = true;
                }
                continue;
            }

            if ch.is_whitespace() {
                if !last_was_space {
                    out.push(' ');
                    last_was_space = true;
                }
                continue;
            }

            if is_natural_speech_punct(ch) {
                if !strip_all_punct {
                    if let Some(prev) = out.chars().last() {
                        if prev != ' ' && !is_natural_speech_punct(prev) {
                            out.push(ch);
                            last_was_space = false;
                        }
                    }
                } else if !last_was_space {
                    out.push(' ');
                    last_was_space = true;
                }
                continue;
            }

            if is_spoken_char(ch) {
                out.push(ch);
                last_was_space = false;
            }
        }

        collapse_cjk_spaces(out.trim())
    }

    fn strip_markup_tags(input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        let mut in_angle = false;
        let mut in_brace = false;
        for ch in input.chars() {
            match ch {
                '<' if !in_brace => in_angle = true,
                '>' if in_angle => {
                    in_angle = false;
                    out.push(' ');
                }
                '{' if !in_angle => in_brace = true,
                '}' if in_brace => {
                    in_brace = false;
                    out.push(' ');
                }
                _ if !in_angle && !in_brace => out.push(ch),
                _ => {}
            }
        }
        out
    }

    fn strip_embedded_timestamps(input: &str) -> String {
        static BRACKET_RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
            regex::Regex::new(r"\[\s*\d+(?:\.\d+)?\s*->\s*\d+(?:\.\d+)?\s*\]").unwrap()
        });
        static ARROW_RE: once_cell::sync::Lazy<regex::Regex> = once_cell::sync::Lazy::new(|| {
            regex::Regex::new(r"\d{2}:\d{2}:\d{2}[,.]\d{3}\s*-->\s*\d{2}:\d{2}:\d{2}[,.]\d{3}")
                .unwrap()
        });
        let tmp = BRACKET_RE.replace_all(input, " ");
        ARROW_RE.replace_all(&tmp, " ").replace("WEBVTT", " ")
    }

    fn is_natural_speech_punct(ch: char) -> bool {
        matches!(
            ch,
            '，' | '。' | '？' | '！' | '、' | '；' | '：' | ',' | '.' | '?' | '!' | ';' | ':'
        )
    }

    fn is_spoken_char(ch: char) -> bool {
        ch.is_alphanumeric() || is_cjk(ch) || matches!(ch, '%' | '％')
    }

    pub fn is_cjk(ch: char) -> bool {
        matches!(
            ch as u32,
            0x3400..=0x4DBF
                | 0x4E00..=0x9FFF
                | 0xF900..=0xFAFF
                | 0x3040..=0x30FF
                | 0xAC00..=0xD7AF
        )
    }

    fn collapse_cjk_spaces(s: &str) -> String {
        let chars: Vec<char> = s.chars().collect();
        let mut out = String::with_capacity(s.len());
        for i in 0..chars.len() {
            if chars[i] == ' ' && i > 0 && i + 1 < chars.len() {
                let prev = chars[i - 1];
                let next = chars[i + 1];
                if (is_cjk(prev) && is_cjk(next))
                    || (is_natural_speech_punct(prev) && is_cjk(next))
                    || (is_cjk(prev) && is_natural_speech_punct(next))
                {
                    continue;
                }
            }
            out.push(chars[i]);
        }
        out
    }

    pub fn normalize_for_match(s: &str) -> String {
        s.chars()
            .filter(|c| c.is_alphanumeric() || is_cjk(*c))
            .flat_map(|c| c.to_lowercase())
            .collect()
    }

    pub fn group_cues_into_segments(cues: &[InputCue], merge_gap_ms: u64) -> Vec<Segment> {
        let mut segments: Vec<Segment> = Vec::new();
        for cue in cues {
            let should_merge = if let Some(prev) = segments.last() {
                let gap = cue.start_ms.saturating_sub(prev.end_ms);
                let prev_ends_sentence = prev
                    .text
                    .chars()
                    .last()
                    .map(|c| matches!(c, '。' | '？' | '！' | '.' | '?' | '!'))
                    .unwrap_or(false);
                let combined_chars = prev.text.chars().count() + cue.text.chars().count();
                !prev_ends_sentence && gap <= merge_gap_ms && combined_chars <= 120
            } else {
                false
            };

            if should_merge {
                let prev = segments.last_mut().unwrap();
                let needs_space = match (prev.text.chars().last(), cue.text.chars().next()) {
                    (Some(a), Some(b)) => a.is_ascii_alphanumeric() && b.is_ascii_alphanumeric(),
                    _ => false,
                };
                if needs_space {
                    prev.text.push(' ');
                }
                prev.text.push_str(&cue.text);
                prev.end_ms = prev.end_ms.max(cue.end_ms);
                prev.last_cue_index = cue.index;
                prev.match_key = normalize_for_match(&prev.text);
            } else {
                segments.push(Segment {
                    start_ms: cue.start_ms,
                    end_ms: cue.end_ms,
                    first_cue_index: cue.index,
                    last_cue_index: cue.index,
                    text: cue.text.clone(),
                    match_key: normalize_for_match(&cue.text),
                });
            }
        }
        segments
    }

    pub fn chunk_segments(segments: &[Segment], max_chars: usize) -> Vec<TtsChunk> {
        let limit = max_chars.max(50);
        let mut chunks = Vec::new();
        let mut current: Vec<Segment> = Vec::new();
        let mut current_len = 0usize;

        for seg in segments {
            let seg_len = seg.text.chars().count();
            let sep = if current.is_empty() { 0 } else { 1 };

            if seg_len > limit {
                if !current.is_empty() {
                    chunks.push(build_chunk(chunks.len() + 1, std::mem::take(&mut current)));
                    current_len = 0;
                }
                for piece in split_long_segment(seg, limit) {
                    chunks.push(build_chunk(chunks.len() + 1, vec![piece]));
                }
                continue;
            }

            if !current.is_empty() && current_len + sep + seg_len > limit {
                chunks.push(build_chunk(chunks.len() + 1, std::mem::take(&mut current)));
                current_len = 0;
            }

            current_len += if current.is_empty() { 0 } else { 1 } + seg_len;
            current.push(seg.clone());
        }

        if !current.is_empty() {
            chunks.push(build_chunk(chunks.len() + 1, current));
        }

        chunks
    }

    fn split_long_segment(seg: &Segment, limit: usize) -> Vec<Segment> {
        let chars: Vec<char> = seg.text.chars().collect();
        let total = chars.len();
        let duration = seg.end_ms.saturating_sub(seg.start_ms);
        let mut out = Vec::new();
        let mut start = 0usize;

        while start < total {
            let mut end = (start + limit).min(total);
            if end < total {
                if let Some(rel) = chars[start..end]
                    .iter()
                    .rposition(|&c| is_natural_speech_punct(c) || c == ' ')
                {
                    if rel > limit / 2 {
                        end = start + rel + 1;
                    }
                }
            }
            let text: String = chars[start..end]
                .iter()
                .collect::<String>()
                .trim()
                .to_string();
            if !text.is_empty() {
                let s_ms = seg.start_ms + (duration * start as u64) / total as u64;
                let e_ms = seg.start_ms + (duration * end as u64) / total as u64;
                out.push(Segment {
                    start_ms: s_ms,
                    end_ms: e_ms.max(s_ms + 50),
                    first_cue_index: seg.first_cue_index,
                    last_cue_index: seg.last_cue_index,
                    match_key: normalize_for_match(&text),
                    text,
                });
            }
            start = end;
        }
        out
    }

    fn build_chunk(chunk_index: usize, segments: Vec<Segment>) -> TtsChunk {
        let text = segments
            .iter()
            .map(|s| s.text.as_str())
            .collect::<Vec<_>>()
            .join("\n");
        let char_count = text.chars().count();
        TtsChunk {
            chunk_index,
            text,
            char_count,
            segments,
        }
    }
}

// ============================================================================
// MP3 decoding (symphonia), WordBoundary slicing, WSOLA alignment, WAV output
// ============================================================================
mod audio {
    use super::client::{WordBoundary, TICKS_PER_SECOND};
    use super::segment::{normalize_for_match, Segment};
    use hound::{SampleFormat, WavSpec, WavWriter};
    use std::io::Cursor;
    use std::path::Path;
    use symphonia::core::audio::{AudioBufferRef, Signal};
    use symphonia::core::codecs::{DecoderOptions, CODEC_TYPE_NULL};
    use symphonia::core::errors::Error as SymphoniaError;
    use symphonia::core::formats::FormatOptions;
    use symphonia::core::io::MediaSourceStream;
    use symphonia::core::meta::MetadataOptions;
    use symphonia::core::probe::Hint;

    pub const SAMPLE_RATE: u32 = 24_000;

    pub fn decode_mp3_to_f32(mp3_bytes: &[u8]) -> Result<(Vec<f32>, u32), String> {
        let cursor = Cursor::new(mp3_bytes.to_vec());
        let mss = MediaSourceStream::new(Box::new(cursor), Default::default());
        let mut hint = Hint::new();
        hint.with_extension("mp3");

        let probed = symphonia::default::get_probe()
            .format(
                &hint,
                mss,
                &FormatOptions::default(),
                &MetadataOptions::default(),
            )
            .map_err(|e| format!("無法解析 MP3 串流：{e}"))?;
        let mut format = probed.format;

        let track = format
            .tracks()
            .iter()
            .find(|t| t.codec_params.codec != CODEC_TYPE_NULL)
            .ok_or_else(|| "MP3 內找不到音訊軌".to_string())?;
        let track_id = track.id;
        let sample_rate = track.codec_params.sample_rate.unwrap_or(SAMPLE_RATE);

        let mut decoder = symphonia::default::get_codecs()
            .make(&track.codec_params, &DecoderOptions::default())
            .map_err(|e| format!("建立 MP3 解碼器失敗：{e}"))?;

        let mut samples = Vec::new();
        loop {
            let packet = match format.next_packet() {
                Ok(p) => p,
                Err(SymphoniaError::ResetRequired) => break,
                Err(SymphoniaError::IoError(e))
                    if e.kind() == std::io::ErrorKind::UnexpectedEof =>
                {
                    break;
                }
                Err(_) => break,
            };
            if packet.track_id() != track_id {
                continue;
            }
            let decoded = match decoder.decode(&packet) {
                Ok(d) => d,
                Err(SymphoniaError::DecodeError(_)) => continue,
                Err(_) => break,
            };
            push_mono_f32(&decoded, &mut samples);
        }

        if samples.is_empty() {
            return Err("MP3 解碼後沒有任何音訊取樣".to_string());
        }

        Ok((samples, sample_rate))
    }

    fn push_mono_f32(buf: &AudioBufferRef<'_>, out: &mut Vec<f32>) {
        match buf {
            AudioBufferRef::F32(b) => {
                let ch = b.spec().channels.count();
                let frames = b.frames();
                for i in 0..frames {
                    let mut sum = 0.0f32;
                    for c in 0..ch {
                        sum += b.chan(c)[i];
                    }
                    out.push(sum / ch as f32);
                }
            }
            AudioBufferRef::S16(b) => {
                let ch = b.spec().channels.count();
                let frames = b.frames();
                for i in 0..frames {
                    let mut sum = 0.0f32;
                    for c in 0..ch {
                        sum += b.chan(c)[i] as f32 / i16::MAX as f32;
                    }
                    out.push(sum / ch as f32);
                }
            }
            AudioBufferRef::S32(b) => {
                let ch = b.spec().channels.count();
                let frames = b.frames();
                for i in 0..frames {
                    let mut sum = 0.0f32;
                    for c in 0..ch {
                        sum += b.chan(c)[i] as f32 / i32::MAX as f32;
                    }
                    out.push(sum / ch as f32);
                }
            }
            AudioBufferRef::U8(b) => {
                let ch = b.spec().channels.count();
                let frames = b.frames();
                for i in 0..frames {
                    let mut sum = 0.0f32;
                    for c in 0..ch {
                        sum += (b.chan(c)[i] as f32 - 128.0) / 128.0;
                    }
                    out.push(sum / ch as f32);
                }
            }
            AudioBufferRef::S24(b) => {
                let ch = b.spec().channels.count();
                let frames = b.frames();
                for i in 0..frames {
                    let mut sum = 0.0f32;
                    for c in 0..ch {
                        sum += b.chan(c)[i].inner() as f32 / 8_388_607.0;
                    }
                    out.push(sum / ch as f32);
                }
            }
            _ => {}
        }
    }

    #[derive(Debug, Clone)]
    pub struct AlignedClip {
        pub start_ms: u64,
        pub end_ms: u64,
        pub first_cue_index: usize,
        pub last_cue_index: usize,
        pub samples: Vec<f32>,
    }

    pub fn slice_chunk_by_boundaries(
        pcm: &[f32],
        sample_rate: u32,
        boundaries: &[WordBoundary],
        segments: &[Segment],
    ) -> Vec<AlignedClip> {
        if segments.is_empty() {
            return Vec::new();
        }
        if segments.len() == 1 {
            return vec![AlignedClip {
                start_ms: segments[0].start_ms,
                end_ms: segments[0].end_ms,
                first_cue_index: segments[0].first_cue_index,
                last_cue_index: segments[0].last_cue_index,
                samples: trim_silence(pcm, 0.004, sample_rate),
            }];
        }

        let mut char_times: Vec<(char, usize, usize)> = Vec::new();
        for wb in boundaries {
            let norm: Vec<char> = normalize_for_match(&wb.text).chars().collect();
            if norm.is_empty() {
                continue;
            }
            let s = ticks_to_sample(wb.offset_ticks, sample_rate).min(pcm.len());
            let e = ticks_to_sample(wb.offset_ticks + wb.duration_ticks, sample_rate)
                .min(pcm.len())
                .max(s);
            let span = e.saturating_sub(s);
            let n = norm.len();
            for (i, ch) in norm.into_iter().enumerate() {
                let cs = s + (span * i) / n;
                let ce = s + (span * (i + 1)) / n;
                char_times.push((ch, cs, ce));
            }
        }

        if char_times.is_empty() {
            let total_chars: usize = segments
                .iter()
                .map(|s| s.match_key.chars().count().max(1))
                .sum();
            let mut cursor = 0usize;
            return segments
                .iter()
                .enumerate()
                .map(|(i, seg)| {
                    let len = seg.match_key.chars().count().max(1);
                    let end = if i + 1 == segments.len() {
                        pcm.len()
                    } else {
                        (cursor + (pcm.len() * len) / total_chars).min(pcm.len())
                    };
                    let slice = trim_silence(&pcm[cursor..end], 0.004, sample_rate);
                    cursor = end;
                    AlignedClip {
                        start_ms: seg.start_ms,
                        end_ms: seg.end_ms,
                        first_cue_index: seg.first_cue_index,
                        last_cue_index: seg.last_cue_index,
                        samples: slice,
                    }
                })
                .collect();
        }

        let mut wb_idx = 0usize;
        let total_wb = char_times.len();
        let mut spans: Vec<(usize, usize)> = Vec::with_capacity(segments.len());

        let seg_lens: Vec<usize> = segments.iter().map(|s| s.match_key.chars().count()).collect();
        let total_expected: usize = seg_lens.iter().sum::<usize>().max(1);
        let mut seen_expected = 0usize;

        for (si, seg) in segments.iter().enumerate() {
            let key_chars: Vec<char> = seg.match_key.chars().collect();
            let expected_start = (seen_expected * total_wb) / total_expected;
            let expected_end = ((seen_expected + seg_lens[si]) * total_wb) / total_expected;
            seen_expected += seg_lens[si];

            let search_lo = wb_idx;
            let search_hi = (wb_idx.max(expected_start) + 28).min(total_wb);
            let first_match = if !key_chars.is_empty() {
                find_anchor(&char_times, search_lo, search_hi, &key_chars, true)
            } else {
                None
            };

            let start_wb = first_match.unwrap_or_else(|| wb_idx.min(total_wb.saturating_sub(1)));

            let end_lo = (start_wb + 1).min(total_wb);
            let end_hi = (start_wb + key_chars.len() + 28)
                .max(expected_end + 16)
                .min(total_wb);
            let last_match = if !key_chars.is_empty() && end_lo < total_wb {
                find_anchor(&char_times, end_lo, end_hi, &key_chars, false)
            } else {
                None
            };

            let end_wb = last_match.unwrap_or_else(|| expected_end.max(start_wb + 1).min(total_wb));
            let start_sample = char_times[start_wb].1;
            let end_sample = char_times[end_wb.saturating_sub(1).max(start_wb)].2;

            spans.push((start_sample, end_sample.max(start_sample)));
            wb_idx = end_wb.min(total_wb);
        }

        let pad = (sample_rate as usize) / 50; // 20ms soft guard
        let mut clips = Vec::with_capacity(segments.len());
        for i in 0..segments.len() {
            let (s, e) = spans[i];
            let cut_start = if i == 0 {
                s.saturating_sub(pad)
            } else {
                let prev_e = spans[i - 1].1;
                let mid = prev_e + s.saturating_sub(prev_e) / 2;
                mid.max(s.saturating_sub(pad * 2)).min(s)
            };
            let cut_end = if i + 1 == segments.len() {
                (e + pad * 2).min(pcm.len())
            } else {
                let next_s = spans[i + 1].0;
                let mid = e + next_s.saturating_sub(e) / 2;
                mid.min(e + pad * 3).max(e).min(pcm.len())
            };
            let seg = &segments[i];
            let raw_slice = if cut_end > cut_start {
                &pcm[cut_start..cut_end]
            } else {
                &[]
            };
            clips.push(AlignedClip {
                start_ms: seg.start_ms,
                end_ms: seg.end_ms,
                first_cue_index: seg.first_cue_index,
                last_cue_index: seg.last_cue_index,
                samples: trim_silence(raw_slice, 0.004, sample_rate),
            });
        }

        clips
    }

    fn find_anchor(
        char_times: &[(char, usize, usize)],
        lo: usize,
        hi: usize,
        key: &[char],
        is_start: bool,
    ) -> Option<usize> {
        if lo >= hi || key.is_empty() {
            return None;
        }
        let anchor_len = key.len().min(3);
        let needle: &[char] = if is_start {
            &key[..anchor_len]
        } else {
            &key[key.len() - anchor_len..]
        };

        if anchor_len >= 2 && hi - lo >= anchor_len {
            let mut best = None;
            for i in lo..=(hi - anchor_len) {
                let matched = needle
                    .iter()
                    .enumerate()
                    .all(|(k, &ch)| char_times[i + k].0 == ch);
                if matched {
                    let pos = if is_start { i } else { i + anchor_len };
                    if is_start {
                        return Some(pos);
                    }
                    best = Some(pos);
                }
            }
            if best.is_some() {
                return best;
            }
        }

        let target = needle[if is_start { 0 } else { needle.len() - 1 }];
        if is_start {
            for i in lo..hi {
                if char_times[i].0 == target {
                    return Some(i);
                }
            }
        } else {
            for i in (lo..hi).rev() {
                if char_times[i].0 == target {
                    return Some(i + 1);
                }
            }
        }
        None
    }

    fn ticks_to_sample(ticks: u64, sample_rate: u32) -> usize {
        ((ticks as f64 / TICKS_PER_SECOND) * sample_rate as f64).round() as usize
    }

    pub fn trim_silence(samples: &[f32], threshold: f32, sample_rate: u32) -> Vec<f32> {
        if samples.is_empty() {
            return Vec::new();
        }
        let first = samples.iter().position(|s| s.abs() > threshold);
        let last = samples.iter().rposition(|s| s.abs() > threshold);
        let (Some(mut start), Some(mut end)) = (first, last) else {
            return Vec::new();
        };
        let pad = (sample_rate as usize) / 100; // 10ms padding
        start = start.saturating_sub(pad);
        end = (end + 1 + pad).min(samples.len());
        samples[start..end].to_vec()
    }

    #[derive(Debug, Clone, Default)]
    pub struct AlignStats {
        pub total_clips: usize,
        pub sped_up_clips: usize,
        pub max_applied_speed: f32,
        pub overlapped_clips: usize,
        pub final_duration_ms: u64,
    }

    pub fn assemble_timeline(
        clips: &[AlignedClip],
        sample_rate: u32,
        max_speed: f32,
        target_end_ms: u64,
    ) -> (Vec<f32>, AlignStats) {
        let mut stats = AlignStats {
            total_clips: clips.len(),
            max_applied_speed: 1.0,
            ..Default::default()
        };

        let min_gap_samples = ((sample_rate as usize) * 35) / 1000; // 35ms safety gap
        let max_end_from_clips = clips.last().map(|c| c.end_ms).unwrap_or(0);
        let init_ms = target_end_ms.max(max_end_from_clips) + 1000;
        let mut master = vec![0.0f32; ms_to_samples(init_ms, sample_rate)];
        let mut prev_end_sample = 0usize;

        for (i, clip) in clips.iter().enumerate() {
            if clip.samples.is_empty() {
                continue;
            }
            let target_start = ms_to_samples(clip.start_ms, sample_rate);
            let place_at = target_start.max(prev_end_sample);

            let allowed_samples = if i + 1 < clips.len() {
                let next_start = ms_to_samples(clips[i + 1].start_ms, sample_rate);
                next_start.saturating_sub(place_at + min_gap_samples)
            } else {
                let end_hint = ms_to_samples(clip.end_ms, sample_rate);
                end_hint.saturating_sub(place_at).max(clip.samples.len())
            };

            let mut audio = if allowed_samples > 0
                && clip.samples.len() > allowed_samples
                && max_speed > 1.01
            {
                let needed_speed = clip.samples.len() as f32 / allowed_samples as f32;
                let applied = needed_speed.min(max_speed);
                stats.sped_up_clips += 1;
                if applied > stats.max_applied_speed {
                    stats.max_applied_speed = applied;
                }
                if needed_speed > max_speed + 0.01 {
                    stats.overlapped_clips += 1;
                    eprintln!(
                        "Edge TTS 對齊提醒：字幕 #{}~#{} 語音略長（需要 {:.2}x，已上限 {:.2}x）",
                        clip.first_cue_index, clip.last_cue_index, needed_speed, max_speed
                    );
                }
                let target_len = ((clip.samples.len() as f32) / applied).round() as usize;
                time_stretch_wsola(&clip.samples, target_len.max(1), sample_rate)
            } else {
                if i + 1 < clips.len()
                    && clip.samples.len() > allowed_samples
                    && allowed_samples > 0
                {
                    stats.overlapped_clips += 1;
                }
                clip.samples.clone()
            };

            apply_fade(&mut audio, (sample_rate as usize / 120).max(16));

            let needed_len = place_at + audio.len();
            if needed_len > master.len() {
                master.resize(needed_len, 0.0);
            }
            for (k, &s) in audio.iter().enumerate() {
                master[place_at + k] = (master[place_at + k] + s).clamp(-1.0, 1.0);
            }
            prev_end_sample = place_at + audio.len();
        }

        let final_len = ms_to_samples(target_end_ms, sample_rate).max(prev_end_sample);
        master.resize(final_len, 0.0);
        stats.final_duration_ms = (final_len as u64 * 1000) / sample_rate as u64;
        (master, stats)
    }

    pub fn assemble_sequential(
        chunks_pcm: &[Vec<f32>],
        sample_rate: u32,
    ) -> (Vec<f32>, AlignStats) {
        let pause = (sample_rate as usize) / 5; // 200ms gap between chunks
        let total: usize = chunks_pcm.iter().map(|c| c.len() + pause).sum();
        let mut out = Vec::with_capacity(total);
        for (i, c) in chunks_pcm.iter().enumerate() {
            let mut trimmed = trim_silence(c, 0.004, sample_rate);
            apply_fade(&mut trimmed, (sample_rate as usize / 120).max(16));
            out.extend_from_slice(&trimmed);
            if i + 1 < chunks_pcm.len() {
                out.resize(out.len() + pause, 0.0);
            }
        }
        let dur = (out.len() as u64 * 1000) / sample_rate as u64;
        let stats = AlignStats {
            total_clips: chunks_pcm.len(),
            max_applied_speed: 1.0,
            final_duration_ms: dur,
            ..Default::default()
        };
        (out, stats)
    }

    fn ms_to_samples(ms: u64, sample_rate: u32) -> usize {
        ((ms * sample_rate as u64) / 1000) as usize
    }

    fn apply_fade(samples: &mut [f32], fade_len: usize) {
        let n = samples.len();
        let f = fade_len.min(n / 2);
        for i in 0..f {
            let g = i as f32 / f as f32;
            samples[i] *= g;
            samples[n - 1 - i] *= g;
        }
    }

    fn time_stretch_wsola(input: &[f32], target_len: usize, sample_rate: u32) -> Vec<f32> {
        if input.len() < 256 || target_len == 0 || target_len == input.len() {
            return input.to_vec();
        }
        let rate = input.len() as f64 / target_len as f64;
        let win_len = ((sample_rate as usize) * 30 / 1000).max(256);
        let hop_syn = win_len / 2;
        let search_rad = ((sample_rate as usize) * 12 / 1000).max(64);

        let window: Vec<f32> = (0..win_len)
            .map(|i| {
                0.5 * (1.0 - (2.0 * std::f32::consts::PI * i as f32 / win_len as f32).cos())
            })
            .collect();

        let mut out = vec![0.0f32; target_len + win_len];
        let mut norm = vec![0.0f32; target_len + win_len];

        let first_copy = win_len.min(input.len());
        for i in 0..first_copy {
            out[i] += input[i] * window[i];
            norm[i] += window[i];
        }

        let mut syn_pos = hop_syn;
        let mut prev_ana_pos = 0usize;

        while syn_pos < target_len {
            let ideal_ana = ((syn_pos as f64) * rate).round() as usize;
            if ideal_ana >= input.len() {
                break;
            }
            let ref_pos = (prev_ana_pos + hop_syn).min(input.len().saturating_sub(win_len));
            let lo = ideal_ana.saturating_sub(search_rad);
            let hi = (ideal_ana + search_rad).min(input.len().saturating_sub(win_len));

            let best_pos = if lo < hi && ref_pos + win_len <= input.len() {
                let mut best = ideal_ana.min(hi);
                let mut best_score = f32::NEG_INFINITY;
                let corr_len = hop_syn.min(win_len);
                let mut cand = lo;
                while cand <= hi {
                    let mut dot = 0.0f32;
                    let mut energy = 1e-6f32;
                    let mut j = 0;
                    while j < corr_len {
                        let a = input[ref_pos + j];
                        let b = input[cand + j];
                        dot += a * b;
                        energy += b * b;
                        j += 2;
                    }
                    let score = dot / energy.sqrt();
                    if score > best_score {
                        best_score = score;
                        best = cand;
                    }
                    cand += 4;
                }
                best
            } else {
                ideal_ana.min(input.len().saturating_sub(1))
            };

            let avail = win_len.min(input.len() - best_pos);
            for i in 0..avail {
                out[syn_pos + i] += input[best_pos + i] * window[i];
                norm[syn_pos + i] += window[i];
            }

            prev_ana_pos = best_pos;
            syn_pos += hop_syn;
        }

        let mut result = Vec::with_capacity(target_len);
        for i in 0..target_len {
            let s = if norm[i] > 1e-4 {
                out[i] / norm[i]
            } else {
                out[i]
            };
            result.push(s.clamp(-1.0, 1.0));
        }
        result
    }

    pub fn write_wav_i16(path: &Path, samples: &[f32], sample_rate: u32) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("無法建立輸出資料夾 {}：{e}", parent.display()))?;
            }
        }
        let spec = WavSpec {
            channels: 1,
            sample_rate,
            bits_per_sample: 16,
            sample_format: SampleFormat::Int,
        };
        let mut writer = WavWriter::create(path, spec)
            .map_err(|e| format!("無法建立 WAV 檔 {}：{e}", path.display()))?;
        for &s in samples {
            let v = (s.clamp(-1.0, 1.0) * i16::MAX as f32).round() as i16;
            writer
                .write_sample(v)
                .map_err(|e| format!("寫入 WAV 取樣失敗：{e}"))?;
        }
        writer
            .finalize()
            .map_err(|e| format!("寫入 WAV 檔尾失敗：{e}"))?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sec_ms_gec_v2_matches_reference() {
        let token = drm::generate_sec_ms_gec_v2_at(1_767_261_600.0);
        assert_eq!(
            token,
            "FB53AC6A9825A456-D1DBB3563D10E43003C1BB33FB85134AEA903F35AB5864DB3D306716F83D461D"
        );
    }

    #[test]
    fn clean_subtitle_text_removes_markup_and_timestamps() {
        let raw = "[0.00->5.12] <i>《警惕》</i>所謂的“經濟寒冬”！";
        let cleaned = segment::clean_subtitle_text(raw, false);
        assert_eq!(cleaned, "警惕所謂的經濟寒冬！");
    }

    #[test]
    fn chunk_limit_950_enforced() {
        let mut cues = Vec::new();
        for i in 0..40 {
            cues.push(InputCue {
                index: i + 1,
                start_ms: (i as u64) * 3000,
                end_ms: (i as u64) * 3000 + 2500,
                text: "這是一段用來測試字數分批上限的中文台詞，長度剛好六十個字元左右，確認不會超過上限。".repeat(2),
            });
        }
        let segs = segment::group_cues_into_segments(&cues, 150);
        let chunks = segment::chunk_segments(&segs, 950);
        assert!(chunks.len() >= 3);
        for c in &chunks {
            assert!(c.char_count <= 950, "chunk exceeded 950 chars: {}", c.char_count);
        }
    }

    #[test]
    fn resolve_edge_voice_maps_sapi_names() {
        assert_eq!(
            resolve_edge_voice(
                None,
                Some("Microsoft Xiaoxiao (Natural HD) - Chinese (Simplified, China)"),
                "zh-Hant"
            ),
            "zh-CN-XiaoxiaoNeural"
        );
        assert_eq!(
            resolve_edge_voice(
                Some("HKEY_LOCAL_MACHINE\\...\\zh-TW-HsiaoChenNeural"),
                None,
                "zh-Hans"
            ),
            "zh-TW-HsiaoChenNeural"
        );
        assert_eq!(
            resolve_edge_voice(None, None, "zh-Hant"),
            "zh-TW-HsiaoChenNeural"
        );
    }
}
