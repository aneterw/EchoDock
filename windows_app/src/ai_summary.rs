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
}

#[derive(Debug, Deserialize)]
struct ModelItem {
    id: String,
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
    let models = json
        .data
        .unwrap_or_default()
        .into_iter()
        .map(|m| m.id)
        .collect();
    Ok(models)
}

/// 將逐字稿送給 AI 模型產生摘要（呼叫 POST /v1/chat/completions）
pub async fn summarize_text(settings: &SummarySettings, transcript: &str) -> Result<String, String> {
    let client = Client::builder()
        .timeout(Duration::from_secs(300))
        .build()
        .map_err(|e| format!("建立 HTTP Client 失敗：{e}"))?;

    let url = format!("{}/chat/completions", settings.base_url.trim_end_matches('/'));
    let mut req = client.post(&url);
    if !settings.api_key.is_empty() {
        req = req.bearer_auth(&settings.api_key);
    }

    let system_prompt = "你是一個專業的會議記錄助手。請將以下逐字稿進行中文總結，請包含：\n1. 一段 200~400 字的總結\n2. 3~5 個重點要點\n3. 關鍵行動項目（若有）\n請使用繁體中文回答。";

    let user_content = format!("逐字稿內容如下：\n\n{transcript}");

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

    let resp = req
        .json(&body)
        .send()
        .await
        .map_err(|e| format!("發送摘要請求失敗：{e}"))?;
    if !resp.status().is_success() {
        let status = resp.status();
        let text = resp.text().await.unwrap_or_default();
        return Err(format!("摘要請求失敗（HTTP {status}）：{text}"));
    }

    let json: ChatResponse = resp.json().await.map_err(|e| format!("解析摘要回應失敗：{e}"))?;
    let content = json
        .choices
        .and_then(|c| c.into_iter().next())
        .and_then(|c| c.message.content)
        .unwrap_or_else(|| "模型未回傳摘要內容".to_string());

    Ok(content)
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
