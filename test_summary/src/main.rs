// 獨立測試 AI 摘要功能
// 使用方式：
// 1. 複製到獨立資料夾: mkdir test_summary && cd test_summary
// 2. 建立 Cargo.toml (見下方)
// 3. 建立 src/main.rs 貼上此代碼
// 4. 設定環境變數 OPENAI_API_KEY
// 5. cargo run

use std::fs;
use std::time::Duration;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Serialize, Deserialize)]
struct SummarySettings {
    provider: String,
    base_url: String,
    api_key: String,
    model: String,
    temperature: f32,
    max_tokens: i32,
}

#[derive(Debug, Serialize)]
struct ChatRequest {
    model: String,
    messages: Vec<ChatMessage>,
    temperature: f32,
    max_tokens: Option<i32>,
    stream: bool,
}

#[derive(Debug, Serialize)]
struct ChatMessage {
    role: String,
    content: String,
}

#[derive(Debug, Deserialize)]
struct ChatResponse {
    choices: Vec<ChatChoice>,
    model: String,
    usage: Option<Usage>,
}

#[derive(Debug, Deserialize)]
struct ChatChoice {
    message: ChatMessageResp,
}

#[derive(Debug, Deserialize)]
struct ChatMessageResp {
    content: Option<String>,
}

#[derive(Debug, Deserialize)]
struct Usage {
    prompt_tokens: u32,
    completion_tokens: u32,
    total_tokens: u32,
}

async fn test_summarize() -> Result<(), Box<dyn std::error::Error>> {
    // ========== 請修改這裡的設定 ==========
    let settings = SummarySettings {
        provider: "openai".to_string(),
        base_url: "https://api.openai.com/v1".to_string(),
        api_key: std::env::var("OPENAI_API_KEY").unwrap_or_else(|_| "YOUR_API_KEY_HERE".to_string()),
        model: "gpt-4o-mini".to_string(),
        temperature: 0.3,
        max_tokens: 4096,
    };
    // ======================================

    // 讀取 SRT 檔案
    let srt_path = r"L:\Temp12\00002.srt";
    println!("讀取檔案：{}", srt_path);
    let transcript = fs::read_to_string(srt_path)?;
    println!("原始大小：{} 字元", transcript.len());

    // 清理 SRT 格式
    let cleaned = clean_srt(&transcript);
    println!("清理後：{} 字元", cleaned.len());
    println!("預覽前 300 字：\n{}", &cleaned[..300.min(cleaned.len())]);

    // 建立請求
    let user_content = format!(
        "請總結以下會議逐字稿（繁體中文），包含：會議概覽、關鍵決策、行動項目、重點討論、後續追蹤：\n\n{}",
        cleaned
    );

    let request = ChatRequest {
        model: settings.model.clone(),
        messages: vec![
            ChatMessage {
                role: "system".to_string(),
                content: "你是專業的會議記錄摘要助手。請根據提供的逐字稿內容，生成結構化、易讀的會議摘要。使用繁體中文，採用 Markdown 格式。".to_string(),
            },
            ChatMessage {
                role: "user".to_string(),
                content: user_content,
            },
        ],
        temperature: settings.temperature,
        max_tokens: if settings.max_tokens > 0 { Some(settings.max_tokens) } else { None },
        stream: false,
    };

    // 發送請求
    let client = Client::builder()
        .timeout(Duration::from_secs(120))
        .build()?;

    let url = format!("{}/chat/completions", settings.base_url.trim_end_matches('/'));
    
    println!("\n發送請求到：{}", url);
    println!("模型：{}", settings.model);

    let response = client
        .post(&url)
        .bearer_auth(&settings.api_key)
        .json(&request)
        .send()
        .await?;

    let status = response.status();
    let response_text = response.text().await?;

    if !status.is_success() {
        eprintln!("API 錯誤 (HTTP {})：{}", status, response_text);
        return Err("API request failed".into());
    }

    // 解析回應
    let chat_response: ChatResponse = serde_json::from_str(&response_text)?;
    
    let content = chat_response
        .choices
        .first()
        .and_then(|c| c.message.content.clone())
        .unwrap_or_else(|| "模型未回傳內容".to_string());

    println!("\n=== 摘要結果 ===");
    println!("{}", content);
    println!("\n=== Token 使用 ===");
    if let Some(usage) = chat_response.usage {
        println!("Prompt: {} | Completion: {} | Total: {}", 
            usage.prompt_tokens, usage.completion_tokens, usage.total_tokens);
    }
    println!("模型：{}", chat_response.model);

    // 儲存結果
    fs::write("test_summary_output.md", &content)?;
    println!("\n已儲存至 test_summary_output.md");

    Ok(())
}

fn clean_srt(srt: &str) -> String {
    let mut result = String::new();
    for line in srt.lines() {
        let line = line.trim();
        // 跳過空行、序號、時間戳
        if line.is_empty() 
            || line.chars().all(|c| c.is_ascii_digit())
            || line.contains("-->") 
        {
            continue;
        }
        // 移除常見特殊符號和格式標記
        let cleaned = line
            .replace("\\n", " ")
            .replace("\\r", " ")
            .replace("\\t", " ")
            .replace("<i>", "").replace("</i>", "")
            .replace("<b>", "").replace("</b>", "")
            .replace("<u>", "").replace("</u>", "")
            .replace("&nbsp;", " ")
            .replace("&amp;", "&")
            .replace("&lt;", "<").replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&#39;", "'")
            .chars()
            .filter(|c| !c.is_control() || *c == '\n' || *c == '\t')
            .collect::<String>();
        result.push_str(&cleaned);
        result.push('\n');
    }
    // 合併多餘空白行
    let mut final_result = String::new();
    let mut prev_empty = false;
    for line in result.lines() {
        let trimmed = line.trim();
        let is_empty = trimmed.is_empty();
        if is_empty && prev_empty {
            continue;
        }
        final_result.push_str(trimmed);
        final_result.push('\n');
        prev_empty = is_empty;
    }
    final_result
}

fn main() {
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    
    if let Err(e) = rt.block_on(test_summarize()) {
        eprintln!("錯誤：{}", e);
        std::process::exit(1);
    }
}