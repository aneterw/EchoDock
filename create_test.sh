#!/usr/bin/env bash
# Create a simple test binary in the examples directory
cd L:\Projects\EchoDock\windows_app

# Create examples directory if not exists
mkdir -p examples

# Create test file
cat > examples/test_ai_summary.rs << 'TESTEOF'
//! Test AI Summary with existing SRT file
//! Run: cargo run --example test_ai_summary

use std::fs;
use std::time::Duration;
use echodock_windows::ai_summary::{SummaryClient, SummarySettings, ProviderType};

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    // ========== 請修改這裡的設定 ==========
    let settings = SummarySettings {
        provider: ProviderType::OpenAI,  // 或 ProviderType::Anthropic, ProviderType::Ollama, ProviderType::Custom
        base_url: "https://api.openai.com/v1".to_string(),
        api_key: std::env::var("OPENAI_API_KEY").unwrap_or_else(|_| "YOUR_API_KEY_HERE".to_string()),
        model: "gpt-4o-mini".to_string(),
        temperature: 0.3,
        max_tokens: 4096,
        system_prompt: "你是專業的會議記錄摘要助手。請根據提供的逐字稿內容，生成結構化、易讀的會議摘要。\n\n輸出格式要求：\n1. 使用繁體中文\n2. 採用 Markdown 格式\n3. 包含以下章節（視內容決定是否包含）：\n   - **會議概覽**：會議主題、時間、參與者、會議類型\n   - **關鍵決策**：會議中做出的重要決定\n   - **行動項目**：具體任務、負責人、截止日期\n   - **重點討論**：主要討論話題與觀點摘要\n   - **後續追蹤**：需要後續跟進的事項\n4. 保持客觀、精簡，避免冗長敘述\n5. 重要資訊（數字、日期、人名、專有名詞）務必準確".to_string(),
        user_prompt_template: "請總結以下會議逐字稿：\n\n---\n{transcript}\n---\n".to_string(),
        timeout_secs: 120,
        max_retries: 2,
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

    // 建立客戶端
    let client = SummaryClient::new(settings)?;
    println!("\n正在呼叫 AI API...");

    // 呼叫摘要
    match client.summarize(&cleaned).await {
        Ok(result) => {
            println!("\n========== 摘要結果 ==========");
            println!("{}", result.content);
            println!("\n========== 統計 ==========");
            println!("模型：{}", result.model);
            println!("延遲：{} ms", result.latency_ms);
            if let Some(usage) = result.usage {
                println!("Token - Prompt: {} | Completion: {} | Total: {}", 
                    usage.prompt_tokens, usage.completion_tokens, usage.total_tokens);
            }
            
            // 儲存結果
            fs::write("test_summary_output.md", &result.content)?;
            println!("\n已儲存至 test_summary_output.md");
        }
        Err(e) => {
            eprintln!("\n錯誤：{}", e);
            std::process::exit(1);
        }
    }

    Ok(())
}

fn clean_srt(srt: &str) -> String {
    let mut result = String::new();
    for line in srt.lines() {
        let line = line.trim();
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
TESTEOF

echo "Created examples/test_ai_summary.rs"
echo "Now you can run: cargo run --example test_ai_summary"
echo "Make sure to set OPENAI_API_KEY environment variable first!"
TESTEOF