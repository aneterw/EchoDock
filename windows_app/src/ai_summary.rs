// AI 摘要模組：支援本地 Ollama 與 NVIDIA NIM / OpenAI 相容 API
// 透過 OpenAI 相容介面呼叫 /v1/models 與 /v1/chat/completions

use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::Duration;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct SummarySettings {
    /// "ollama" | "openai_compatible"
    pub provider: String,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub temperature: f32,
    pub max_tokens: i32,
}

#[derive(Debug, Deserialize)]
struct ModelsResponse {
    data: Option<Vec<ModelItem>>,
    models: Option<Vec<OllamaModel>>,
}

#[derive(Debug, Deserialize)]
struct ModelItem {
    id: String,
}

#[derive(Debug, Deserialize)]
struct OllamaModel {
    name: String,
}

#[derive(Debug, Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: Vec<ChatMessage<'a>>,
    temperature: f32,
    max_tokens: Option<i32>,
    stream: bool,
}

#[derive(Debug, Serialize)]
struct ChatMessage<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Debug, Deserialize)]
struct ChatResponse {
    choices: Option<Vec<ChatChoice>>,
}

#[derive(Debug, Deserialize)]
struct ChatChoice {
    message: ChatMessageResp,
}

#[derive(Debug, Deserialize)]
struct ChatMessageResp {
    content: Option<String>,
}

/// 取得可用模型列表
pub async fn fetch_available_models(
    provider: &str,
    base_url: &str,
    api_key: &str,
) -> Result<Vec<String>, String> {
    let client = Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("建立 HTTP Client 失敗：{e}"))?;

    let url = if provider == "ollama" {
        format!("{}/api/tags", base_url.trim_end_matches('/'))
    } else {
        format!("{}/models", base_url.trim_end_matches('/'))
    };
    let mut req = client.get(&url);
    if !api_key.is_empty() {
        req = req.bearer_auth(api_key);
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("請求模型列表失敗：{e}"))?;
    if !resp.status().is_success() {
        let status = resp.status();
        return Err(format!("模型列表請求失敗（HTTP {status}）"));
    }

    let json: ModelsResponse = resp.json().await.map_err(|e| format!("解析模型列表失敗：{e}"))?;
    
    let mut models = Vec::new();
    
    // OpenAI 格式：data.id
    if let Some(data) = json.data {
        models.extend(data.into_iter().map(|m| m.id));
    }
    
    // Ollama 格式：models.name
    if let Some(ollama_models) = json.models {
        models.extend(ollama_models.into_iter().map(|m| m.name));
    }
    
    Ok(models)
}

/// 將逐字稿送給 AI 模型產生摘要（呼叫 POST /v1/chat/completions）
pub async fn summarize_text(settings: &SummarySettings, transcript: &str) -> Result<String, String> {
    // 限制逐字稿長度，避免超過模型上下文窗口
    const MAX_TRANSCRIPT_CHARS: usize = 50000; // 約 5 萬字符
    let transcript = if transcript.chars().count() > MAX_TRANSCRIPT_CHARS {
        let truncated: String = transcript.chars().take(MAX_TRANSCRIPT_CHARS).collect();
        format!("{}...\n[逐字稿過長，已截取前 {} 字符]", truncated, MAX_TRANSCRIPT_CHARS)
    } else {
        transcript.to_string()
    };

    let client = Client::builder()
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|e| format!("建立 HTTP Client 失敗：{e}"))?;

    let url = format!("{}/chat/completions", settings.base_url.trim_end_matches('/'));
    eprintln!("[DEBUG] Summary request URL: {}", url);
    eprintln!("[DEBUG] Summary model: {}", settings.model);
    eprintln!("[DEBUG] Summary transcript length: {}", transcript.len());
    
    let mut req = client.post(&url);
    if !settings.api_key.is_empty() {
        req = req.bearer_auth(&settings.api_key);
    }

    let system_prompt = "你是一個專業的會議記錄助手。請將以下逐字稿進行中文總結，請包含：\n1. 一段 200~400 字的總結\n2. 3~5 個重點要點\n3. 關鍵行動項目（若有）\n請使用繁體中文回答。";

    let user_content = format!("逐字稿內容如下：\n\n{}", transcript);

    let body = ChatRequest {
        model: &settings.model,
        messages: vec![
            ChatMessage {
                role: "system",
                content: system_prompt,
            },
            ChatMessage {
                role: "user",
                content: &user_content,
            },
        ],
        temperature: settings.temperature,
        max_tokens: if settings.max_tokens > 0 {
            Some(settings.max_tokens)
        } else {
            None
        },
        stream: false,
    };

    let resp = match req
        .json(&body)
        .send()
        .await
    {
        Ok(r) => r,
        Err(e) => {
            eprintln!("[ERROR] Summary request send failed: {}", e);
            return Err(format!("發送摘要請求失敗：{e}"));
        }
    };
    
    eprintln!("[DEBUG] Summary response status: {}", resp.status());
    
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        eprintln!("[ERROR] Summary request failed: HTTP {} - {}", status, text);
        return Err(format!("摘要請求失敗（HTTP {status}）：{text}"));
    }

    let json: ChatResponse = match resp.json().await {
        Ok(j) => j,
        Err(e) => {
            eprintln!("[ERROR] Summary response parse failed: {}", e);
            return Err(format!("解析摘要回應失敗：{e}"));
        }
    };
    
    let content = json
        .choices
        .and_then(|c| c.into_iter().next())
        .and_then(|c| c.message.content)
        .unwrap_or_else(|| "模型未回傳摘要內容".to_string());
    
    eprintln!("[DEBUG] Summary generated successfully, length: {}", content.len());

    Ok(content)
}

// 包裝函數，確保任何 panic 都被捕獲並轉為 Err
pub fn summarize_text_safe(settings: &SummarySettings, transcript: &str) -> Result<String, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build();
        match rt {
            Ok(rt) => rt.block_on(summarize_text(settings, transcript)),
            Err(e) => Err(format!("建立 Tokio runtime 失敗：{e}")),
        }
    })).unwrap_or_else(|_| Err("摘要生成發生 panic".to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_settings_sanity() {
        let s = SummarySettings::default();
        assert_eq!(s.provider, "");
        assert_eq!(s.base_url, "");
        assert_eq!(s.temperature, 0.0);
        assert_eq!(s.max_tokens, 0);
    }
}
