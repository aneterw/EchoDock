# 測試雲端 AI 摘要功能

## 快速測試腳本

建立一個獨立的測試程式來驗證 AI 摘要功能。

```rust
// test_ai_summary.rs
// 使用 cargo run --example test_ai_summary 執行
// 或建立獨立專案：cargo new test_summary && cd test_summary

use std::fs;
use std::time::Duration;
use reqwest::Client;
use serde::{Deserialize, Serialize};
use serde_json::json;

#[derive(Debug, Serialize, Deserialize)]
struct SummarySettings {
    provider: String,      // "openai", "anthropic", "ollama", "custom"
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
    // ========== 修改這裡的設定 ==========
    let settings = SummarySettings {
        provider: "openai".to_string(),  // 或 "anthropic", "ollama", "custom"
        base_url: "https://api.openai.com/v1".to_string(),  // OpenAI
        // base_url: "https://api.anthropic.com".to_string(),  // Anthropic
        // base_url: "http://localhost:11434".to_string(),  // Ollama
        api_key: "YOUR_API_KEY_HERE".to_string(),  // 請填入您的 API Key
        model: "gpt-4o-mini".to_string(),  // 或 "claude-3-5-sonnet-20241022", "llama3.1" 等
        temperature: 0.3,
        max_tokens: 4096,
    };
    // ======================================

    // 讀取 SRT 檔案
    let srt_path = r"L:\Temp12\00002.srt";
    let transcript = fs::read_to_string(srt_path)?;
    println!("讀取逐字稿：{} 字元", transcript.len());
    println!("前 200 字：{}", &transcript[..200.min(transcript.len())]);

    // 清理 SRT 格式（移除時間戳、序號）
    let cleaned = clean_srt(&transcript);
    println!("\n清理後：{} 字元", cleaned.len());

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
    fs::write("summary_output.md", &content)?;
    println!("\n已儲存至 summary_output.md");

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
        result.push_str(line);
        result.push('\n');
    }
    result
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
```

---

## Cargo.toml 依賴

```toml
[dependencies]
reqwest = { version = "0.12", features = ["json"] }
serde = { version = "1.0", features = ["derive"] }
serde_json = "1.0"
tokio = { version = "1.40", features = ["full"] }
```

---

## 快速執行方式

### 方法 1：在現有專案中執行（最快）

```bash
cd L:\Projects\EchoDock\windows_app

# 建立測試檔
cat > test_summary.rs << 'EOF'
// 將上面的測試代碼貼上
EOF

# 使用 cargo 執行
cargo run --example test_summary 2>/dev/null || {
    # 若無 example，直接用 rustc 編譯單檔（需手動處理依賴）
    echo "請加入 Cargo.toml 的 [[example]] 或建立獨立專案"
}
```

### 方法 2：建立獨立測試專案（推薦）

```bash
cd L:\Temp12
cargo new test_ai_summary --bin
cd test_ai_summary

# 編輯 Cargo.toml 加入依賴
# 編輯 src/main.rs 貼上測試代碼

# 修改 main.rs 中的 API Key 和設定
# cargo run
```

### 方法 3：使用 curl 直接測試（無需 Rust）

```bash
# OpenAI 測試
curl -X POST https://api.openai.com/v1/chat/completions \
  -H "Authorization: Bearer YOUR_API_KEY" \
  -H "Content-Type: application/json" \
  -d '{
    "model": "gpt-4o-mini",
    "messages": [
      {"role": "system", "content": "你是會議摘要助手，用繁體中文輸出 Markdown"},
      {"role": "user", "content": "請總結：\n\n'$(cat L:/Temp12/00002.srt | head -c 8000 | sed "s/\"/\\\\\"/g")'"}
    ],
    "temperature": 0.3,
    "max_tokens": 4096
  }'

# Anthropic 測試
curl -X POST https://api.anthropic.com/v1/messages \
  -H "x-api-key: YOUR_API_KEY" \
  -H "anthropic-version: 2023-06-01" \
  -H "Content-Type: application/json" \
  -d '{
    "model": "claude-3-5-sonnet-20241022",
    "max_tokens": 4096,
    "system": "你是會議摘要助手，用繁體中文輸出 Markdown",
    "messages": [{"role": "user", "content": "請總結：\n\n..."}]
  }'

# Ollama 測試（本地）
curl -X POST http://localhost:11434/api/chat \
  -H "Content-Type: application/json" \
  -d '{
    "model": "llama3.1",
    "messages": [
      {"role": "system", "content": "你是會議摘要助手"},
      {"role": "user", "content": "請總結：\n\n..."}
    ],
    "stream": false
  }'
```

---

## 預期結果

成功時會看到：

```
=== 摘要結果 ===
# 會議摘要

## 會議概覽
- 主題：專案規劃會議
- 時間：2024-01-15 10:00-11:30
- 參與者：張三、李四、王五

## 關鍵決策
1. 採用 Rust 重寫核心模組
2. Q1 完成 MVP

## 行動項目
- [ ] 張三：建立專案架構（1/20 前）
- [ ] 李四：設計資料庫 schema（1/25 前）

## 重點討論
...

## 後續追蹤
- 下次會議：1/22 確認進度
```

---

## 偵錯提示

| 錯誤 | 解決方法 |
|------|----------|
| `401 Unauthorized` | 檢查 API Key 是否正確、有效 |
| `429 Rate Limited` | 降低頻率、換模型或升級方案 |
| `解析回應失敗` | 檢查 `response_text` 印出原始回應 |
| `連線逾時` | 增加 timeout、檢查網路/代理 |
| `模型不存在` | 確認 model 名稱正確（如 `gpt-4o-mini` vs `gpt-4o`） |