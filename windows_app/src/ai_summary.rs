// AI 摘要模組：支援多雲端大模型提供商、流式響應、可配置提示詞

use reqwest::Client;
use serde::{Deserialize, Serialize};
use std::time::Duration;
use thiserror::Error;
use futures::StreamExt;

#[derive(Debug, Error)]
pub enum SummaryError {
    #[error("網路請求失敗: {0}")]
    Network(String),
    #[error("API 錯誤 (HTTP {status}): {body}")]
    ApiError { status: u16, body: String },
    #[error("解析回應失敗: {0}")]
    ParseError(String),
    #[error("配置錯誤: {0}")]
    ConfigError(String),
    #[error("逾時: {0}")]
    Timeout(String),
    #[error("取消操作")]
    Cancelled,
}

/// 支援的 AI 提供商類型
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProviderType {
    OpenAI,
    AzureOpenAI,
    Anthropic,
    Ollama,
    Custom, // OpenAI 相容 API
}

impl Default for ProviderType {
    fn default() -> Self {
        ProviderType::OpenAI
    }
}

impl ProviderType {
    pub fn display_name(&self) -> &'static str {
        match self {
            ProviderType::OpenAI => "OpenAI",
            ProviderType::AzureOpenAI => "Azure OpenAI",
            ProviderType::Anthropic => "Anthropic (Claude)",
            ProviderType::Ollama => "Ollama (本地)",
            ProviderType::Custom => "自定義 (OpenAI 相容)",
        }
    }

    pub fn default_base_url(&self) -> &'static str {
        match self {
            ProviderType::OpenAI => "https://api.openai.com/v1",
            ProviderType::AzureOpenAI => "", // 需用戶填寫 endpoint
            ProviderType::Anthropic => "https://api.anthropic.com",
            ProviderType::Ollama => "http://localhost:11434",
            ProviderType::Custom => "",
        }
    }

    pub fn default_models(&self) -> Vec<&'static str> {
        match self {
            ProviderType::OpenAI => vec!["gpt-4o", "gpt-4o-mini", "gpt-4-turbo", "gpt-3.5-turbo"],
            ProviderType::AzureOpenAI => vec!["gpt-4o", "gpt-4", "gpt-35-turbo"], // 部署名稱
            ProviderType::Anthropic => vec!["claude-3-5-sonnet-20241022", "claude-3-5-haiku-20241022", "claude-3-opus-20240229"],
            ProviderType::Ollama => vec!["llama3.1", "llama3.2", "qwen2.5", "gemma2"],
            ProviderType::Custom => vec![],
        }
    }

    pub fn requires_api_key(&self) -> bool {
        !matches!(self, ProviderType::Ollama)
    }

    pub fn supports_streaming(&self) -> bool {
        matches!(self, ProviderType::OpenAI | ProviderType::AzureOpenAI | ProviderType::Custom)
    }
}

/// 摘要設定
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SummarySettings {
    pub provider: ProviderType,
    pub base_url: String,
    pub api_key: String,
    pub model: String,
    pub temperature: f32,
    pub max_tokens: i32,
    pub system_prompt: String,
    pub user_prompt_template: String,
    pub timeout_secs: u64,
    pub max_retries: u32,
    /// 摘要語言："zh" 中文 / "en" 英文
    pub language: String,
}

impl Default for SummarySettings {
    fn default() -> Self {
        Self {
            provider: ProviderType::default(),
            base_url: String::new(),
            api_key: String::new(),
            model: String::new(),
            temperature: 0.3,
            max_tokens: 4096,
            system_prompt: DEFAULT_SYSTEM_PROMPT.to_string(),
            user_prompt_template: DEFAULT_USER_PROMPT_TEMPLATE.to_string(),
            timeout_secs: 120,
            max_retries: 2,
            language: "zh".to_string(),
        }
    }
}

pub const DEFAULT_SYSTEM_PROMPT: &str = r#"你是專業的會議記錄摘要助手。請根據提供的逐字稿內容，生成結構化、易讀的會議摘要。

輸出格式要求：
1. 使用繁體中文
2. 採用 Markdown 格式
3. 包含以下章節（視內容決定是否包含）：
   - **會議概覽**：會議主題、時間、參與者、會議類型
   - **關鍵決策**：會議中做出的重要決定
   - **行動項目**：具體任務、負責人、截止日期
   - **重點討論**：主要討論話題與觀點摘要
   - **後續追蹤**：需要後續跟進的事項
4. 保持客觀、精簡，避免冗長敘述
5. 重要資訊（數字、日期、人名、專有名詞）務必準確"#;

pub const DEFAULT_USER_PROMPT_TEMPLATE: &str = r#"請總結以下會議逐字稿：

---
{transcript}
---
"#;

/// 英文預設系統提示詞
pub const DEFAULT_SYSTEM_PROMPT_EN: &str = r#"You are a professional meeting summary assistant. Please generate a structured and readable meeting summary based on the provided transcript content.

Output format requirements:
1. Use English
2. Use Markdown format
3. Include the following sections (depending on content):
   - **Meeting Overview**: meeting topic, time, participants, meeting type
   - **Key Decisions**: important decisions made during the meeting
   - **Action Items**: specific tasks, assignees, deadlines
   - **Key Discussions**: main discussion topics and viewpoints summary
   - **Follow-ups**: items that need follow-up
4. Keep objective and concise, avoid verbose descriptions
5. Important information (numbers, dates, names, proper nouns) must be accurate"#;

/// 英文預設使用者提示詞模板
pub const DEFAULT_USER_PROMPT_TEMPLATE_EN: &str = r#"Please summarize the following meeting transcript:

---
{transcript}
---
"#;

/// 單次摘要請求的結果
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SummaryResult {
    pub content: String,
    pub model: String,
    pub usage: Option<TokenUsage>,
    pub latency_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TokenUsage {
    pub prompt_tokens: u32,
    pub completion_tokens: u32,
    pub total_tokens: u32,
}

/// 流式回調類型
pub type StreamCallback = Box<dyn FnMut(&str) -> bool + Send>;

/// 核心摘要客戶端
pub struct SummaryClient {
    client: Client,
    settings: SummarySettings,
}

impl SummaryClient {
    pub fn new(settings: SummarySettings) -> Result<Self, SummaryError> {
        let timeout = Duration::from_secs(settings.timeout_secs.max(10));
        let client = Client::builder()
            .timeout(timeout)
            .build()
            .map_err(|e| SummaryError::Network(format!("建立 HTTP Client 失敗：{e}")))?;

        Ok(Self { client, settings })
    }

    /// 非流式摘要（一次性返回完整結果）
    pub async fn summarize(&self, transcript: &str) -> Result<SummaryResult, SummaryError> {
        self.validate_settings()?;

        let mut last_error = None;
        for attempt in 0..=self.settings.max_retries {
            match self.do_summarize(transcript).await {
                Ok(result) => return Ok(result),
                Err(e) => {
                    last_error = Some(e);
                    if attempt < self.settings.max_retries {
                        // 指數退避：1s, 2s, 4s...
                        let delay = Duration::from_millis(1000 * (2_u64.pow(attempt)));
                        tokio::time::sleep(delay).await;
                    }
                }
            }
        }

        Err(last_error.unwrap_or_else(|| SummaryError::Network("未知錯誤".to_string())))
    }

    /// 流式摘要（逐字返回，支援即時顯示）
    pub async fn summarize_stream<F>(&self, transcript: &str, mut on_chunk: F) -> Result<SummaryResult, SummaryError>
    where
        F: FnMut(&str) -> bool + Send + 'static,
    {
        self.validate_settings()?;

        match self.settings.provider {
            ProviderType::OpenAI | ProviderType::AzureOpenAI | ProviderType::Custom => {
                self.summarize_openai_stream(transcript, &mut on_chunk).await
            }
            ProviderType::Anthropic => {
                self.summarize_anthropic_stream(transcript, &mut on_chunk).await
            }
            ProviderType::Ollama => {
                self.summarize_ollama_stream(transcript, &mut on_chunk).await
            }
        }
    }

    fn validate_settings(&self) -> Result<(), SummaryError> {
        if self.settings.model.is_empty() {
            return Err(SummaryError::ConfigError("未選擇模型".to_string()));
        }
        if self.settings.provider.requires_api_key() && self.settings.api_key.is_empty() {
            return Err(SummaryError::ConfigError("API Key 不能為空".to_string()));
        }
        if self.settings.provider == ProviderType::AzureOpenAI && self.settings.base_url.is_empty() {
            return Err(SummaryError::ConfigError("Azure OpenAI 需要填寫 Endpoint".to_string()));
        }
        if self.settings.provider == ProviderType::Custom && self.settings.base_url.is_empty() {
            return Err(SummaryError::ConfigError("自定義 API 需要填寫 Base URL".to_string()));
        }
        Ok(())
    }

    async fn do_summarize(&self, transcript: &str) -> Result<SummaryResult, SummaryError> {
        let start = std::time::Instant::now();
        
        match self.settings.provider {
            ProviderType::OpenAI | ProviderType::AzureOpenAI | ProviderType::Custom => {
                self.do_summarize_openai(transcript).await
            }
            ProviderType::Anthropic => {
                self.do_summarize_anthropic(transcript).await
            }
            ProviderType::Ollama => {
                self.do_summarize_ollama(transcript).await
            }
        }.map(|mut result| {
            result.latency_ms = start.elapsed().as_millis() as u64;
            result
        })
    }

    // ===== OpenAI / Azure OpenAI / Custom (OpenAI 相容) =====
    
    async fn do_summarize_openai(&self, transcript: &str) -> Result<SummaryResult, SummaryError> {
        let url = self.build_chat_completions_url();
        let body = self.build_openai_request(transcript, false);

        let resp = self.client
            .post(&url)
            .bearer_auth(&self.settings.api_key)
            .json(&body)
            .send()
            .await
            .map_err(|e| SummaryError::Network(format!("請求失敗：{e}")))?;

        let status = resp.status();
        let response_text = resp.text().await.unwrap_or_default();
        
        if !status.is_success() {
            return Err(SummaryError::ApiError { 
                status: status.as_u16(), 
                body: response_text 
            });
        }

        let json: OpenAIChatResponse = serde_json::from_str(&response_text)
            .map_err(|e| SummaryError::ParseError(format!("解析回應失敗：{}，原始回應：{}", e, response_text)))?;

        let content = json.choices
            .first()
            .and_then(|c| Some(c.message.content.clone()))
            .unwrap_or_else(|| "模型未回傳內容".to_string());

        Ok(SummaryResult {
            content,
            model: json.model,
            usage: json.usage.map(|u| TokenUsage {
                prompt_tokens: u.prompt_tokens,
                completion_tokens: u.completion_tokens,
                total_tokens: u.total_tokens,
            }),
            latency_ms: 0,
        })
    }

    async fn summarize_openai_stream<F>(&self, transcript: &str, on_chunk: &mut F) -> Result<SummaryResult, SummaryError>
    where
        F: FnMut(&str) -> bool + Send,
    {
        let url = self.build_chat_completions_url();
        let body = self.build_openai_request(transcript, true);

        let resp = self.client
            .post(&url)
            .bearer_auth(&self.settings.api_key)
            .json(&body)
            .send()
            .await
            .map_err(|e| SummaryError::Network(format!("請求失敗：{e}")))?;

        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(SummaryError::ApiError { status: status.as_u16(), body });
        }

        let mut full_content = String::new();
        let mut model = String::new();
        let mut usage = None;

        let mut stream = resp.bytes_stream();
        while let Some(chunk_result) = stream.next().await {
            let chunk = chunk_result.map_err(|e| SummaryError::Network(format!("流讀取失敗：{e}")))?;
            let text = String::from_utf8_lossy(&chunk);
            
            for line in text.lines() {
                if line.starts_with("data: ") {
                    let data = &line[6..];
                    if data == "[DONE]" {
                        break;
                    }
                    if let Ok(parsed) = serde_json::from_str::<OpenAIStreamChunk>(data) {
                        if model.is_empty() {
                            model = parsed.model.clone();
                        }
                        if let Some(choice) = parsed.choices.first() {
                            if let Some(delta_content) = &choice.delta.content {
                                full_content.push_str(delta_content);
                                // 回調返回 false 表示取消
                                if !on_chunk(delta_content) {
                                    return Err(SummaryError::Cancelled);
                                }
                            }
                        }
                        if let Some(u) = parsed.usage {
                            usage = Some(TokenUsage {
                                prompt_tokens: u.prompt_tokens,
                                completion_tokens: u.completion_tokens,
                                total_tokens: u.total_tokens,
                            });
                        }
                    }
                }
            }
        }

        Ok(SummaryResult {
            content: full_content,
            model,
            usage,
            latency_ms: 0,
        })
    }

    fn build_chat_completions_url(&self) -> String {
        let base = self.settings.base_url.trim_end_matches('/');
        if self.settings.provider == ProviderType::AzureOpenAI {
            // Azure OpenAI: {endpoint}/openai/deployments/{model}/chat/completions?api-version=2024-02-15-preview
            format!("{}/openai/deployments/{}/chat/completions?api-version=2024-02-15-preview", base, self.settings.model)
        } else {
            format!("{}/chat/completions", base)
        }
    }

    fn build_openai_request(&self, transcript: &str, stream: bool) -> OpenAIChatRequest {
        let user_content = self.settings.user_prompt_template
            .replace("{transcript}", transcript);

        OpenAIChatRequest {
            model: self.settings.model.clone(),
            messages: vec![
                OpenAIChatMessage {
                    role: "system".to_string(),
                    content: self.settings.system_prompt.clone(),
                },
                OpenAIChatMessage {
                    role: "user".to_string(),
                    content: user_content,
                },
            ],
            temperature: self.settings.temperature,
            max_tokens: if self.settings.max_tokens > 0 { Some(self.settings.max_tokens) } else { None },
            stream: Some(stream),
            stream_options: if stream { Some(StreamOptions { include_usage: true }) } else { None },
        }
    }

    // ===== Anthropic (Claude) =====

    async fn do_summarize_anthropic(&self, transcript: &str) -> Result<SummaryResult, SummaryError> {
        let url = format!("{}/v1/messages", self.settings.base_url.trim_end_matches('/'));
        let user_content = self.settings.user_prompt_template
            .replace("{transcript}", transcript);

        let body = AnthropicRequest {
            model: self.settings.model.clone(),
            max_tokens: self.settings.max_tokens.max(1024) as u32,
            temperature: self.settings.temperature,
            system: Some(self.settings.system_prompt.clone()),
            messages: vec![
                AnthropicMessage {
                    role: "user".to_string(),
                    content: vec![AnthropicContent::Text { text: user_content }],
                },
            ],
            stream: false,
        };

        let resp = self.client
            .post(&url)
            .header("x-api-key", &self.settings.api_key)
            .header("anthropic-version", "2023-06-01")
            .json(&body)
            .send()
            .await
            .map_err(|e| SummaryError::Network(format!("請求失敗：{e}")))?;

        let status = resp.status();
        let response_text = resp.text().await.unwrap_or_default();
        
        if !status.is_success() {
            return Err(SummaryError::ApiError { 
                status: status.as_u16(), 
                body: response_text 
            });
        }

        let json: AnthropicResponse = serde_json::from_str(&response_text)
            .map_err(|e| SummaryError::ParseError(format!("解析回應失敗：{}，原始回應：{}", e, response_text)))?;

        let content = json.content
            .iter()
            .filter_map(|c| match c {
                AnthropicContent::Text { text } => Some(text.clone()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join("");

        Ok(SummaryResult {
            content,
            model: json.model,
            usage: Some(TokenUsage {
                prompt_tokens: json.usage.input_tokens,
                completion_tokens: json.usage.output_tokens,
                total_tokens: json.usage.input_tokens + json.usage.output_tokens,
            }),
            latency_ms: 0,
        })
    }

    async fn summarize_anthropic_stream<F>(&self, transcript: &str, on_chunk: &mut F) -> Result<SummaryResult, SummaryError>
    where
        F: FnMut(&str) -> bool + Send,
    {
        let url = format!("{}/v1/messages", self.settings.base_url.trim_end_matches('/'));
        let user_content = self.settings.user_prompt_template
            .replace("{transcript}", transcript);

        let body = AnthropicRequest {
            model: self.settings.model.clone(),
            max_tokens: self.settings.max_tokens.max(1024) as u32,
            temperature: self.settings.temperature,
            system: Some(self.settings.system_prompt.clone()),
            messages: vec![
                AnthropicMessage {
                    role: "user".to_string(),
                    content: vec![AnthropicContent::Text { text: user_content }],
                },
            ],
            stream: true,
        };

        let resp = self.client
            .post(&url)
            .header("x-api-key", &self.settings.api_key)
            .header("anthropic-version", "2023-06-01")
            .json(&body)
            .send()
            .await
            .map_err(|e| SummaryError::Network(format!("請求失敗：{e}")))?;

        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(SummaryError::ApiError { status: status.as_u16(), body });
        }

        let mut full_content = String::new();
        let mut model = String::new();
        let mut usage = None;

        let mut stream = resp.bytes_stream();
        while let Some(chunk_result) = stream.next().await {
            let chunk = chunk_result.map_err(|e| SummaryError::Network(format!("流讀取失敗：{e}")))?;
            let text = String::from_utf8_lossy(&chunk);
            
            for line in text.lines() {
                if line.starts_with("data: ") {
                    let data = &line[6..];
                    if let Ok(parsed) = serde_json::from_str::<AnthropicStreamEvent>(data) {
                        match parsed.event_type.as_str() {
                            "message_start" => {
                                if let Some(msg) = parsed.message {
                                    model = msg.model;
                                    usage = Some(TokenUsage {
                                        prompt_tokens: msg.usage.input_tokens,
                                        completion_tokens: 0,
                                        total_tokens: msg.usage.input_tokens,
                                    });
                                }
                            }
                            "content_block_delta" => {
                                if let Some(delta) = parsed.delta {
                                    if let AnthropicContentDelta::Text { text } = delta {
                                        full_content.push_str(&text);
                                        if !on_chunk(&text) {
                                            return Err(SummaryError::Cancelled);
                                        }
                                    }
                                }
                            }
                            "message_delta" => {
                                if let Some(u) = parsed.usage {
                                    usage = Some(TokenUsage {
                                        prompt_tokens: usage.as_ref().map(|x| x.prompt_tokens).unwrap_or(0),
                                        completion_tokens: u.output_tokens,
                                        total_tokens: usage.as_ref().map(|x| x.prompt_tokens).unwrap_or(0) + u.output_tokens,
                                    });
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
        }

        Ok(SummaryResult {
            content: full_content,
            model,
            usage,
            latency_ms: 0,
        })
    }

    // ===== Ollama =====

    async fn do_summarize_ollama(&self, transcript: &str) -> Result<SummaryResult, SummaryError> {
        let url = format!("{}/api/chat", self.settings.base_url.trim_end_matches('/'));
        let user_content = self.settings.user_prompt_template
            .replace("{transcript}", transcript);

        let body = OllamaChatRequest {
            model: self.settings.model.clone(),
            messages: vec![
                OllamaMessage { role: "system".to_string(), content: self.settings.system_prompt.clone() },
                OllamaMessage { role: "user".to_string(), content: user_content },
            ],
            stream: false,
            options: Some(OllamaOptions {
                temperature: Some(self.settings.temperature),
                num_predict: if self.settings.max_tokens > 0 { Some(self.settings.max_tokens) } else { None },
            }),
        };

        let resp = self.client
            .post(&url)
            .json(&body)
            .send()
            .await
            .map_err(|e| SummaryError::Network(format!("請求失敗：{e}")))?;

        let status = resp.status();
        let response_text = resp.text().await.unwrap_or_default();
        
        if !status.is_success() {
            return Err(SummaryError::ApiError { 
                status: status.as_u16(), 
                body: response_text 
            });
        }

        let json: OllamaChatResponse = serde_json::from_str(&response_text)
            .map_err(|e| SummaryError::ParseError(format!("解析回應失敗：{}，原始回應：{}", e, response_text)))?;

        Ok(SummaryResult {
            content: json.message.content,
            model: json.model,
            usage: None,
            latency_ms: 0,
        })
    }

    async fn summarize_ollama_stream<F>(&self, transcript: &str, on_chunk: &mut F) -> Result<SummaryResult, SummaryError>
    where
        F: FnMut(&str) -> bool + Send,
    {
        let url = format!("{}/api/chat", self.settings.base_url.trim_end_matches('/'));
        let user_content = self.settings.user_prompt_template
            .replace("{transcript}", transcript);

        let body = OllamaChatRequest {
            model: self.settings.model.clone(),
            messages: vec![
                OllamaMessage { role: "system".to_string(), content: self.settings.system_prompt.clone() },
                OllamaMessage { role: "user".to_string(), content: user_content },
            ],
            stream: true,
            options: Some(OllamaOptions {
                temperature: Some(self.settings.temperature),
                num_predict: if self.settings.max_tokens > 0 { Some(self.settings.max_tokens) } else { None },
            }),
        };

        let resp = self.client
            .post(&url)
            .json(&body)
            .send()
            .await
            .map_err(|e| SummaryError::Network(format!("請求失敗：{e}")))?;

        let status = resp.status();
        if !status.is_success() {
            let body = resp.text().await.unwrap_or_default();
            return Err(SummaryError::ApiError { status: status.as_u16(), body });
        }

        let mut full_content = String::new();
        let mut model = String::new();

        let mut stream = resp.bytes_stream();
        while let Some(chunk_result) = stream.next().await {
            let chunk = chunk_result.map_err(|e| SummaryError::Network(format!("流讀取失敗：{e}")))?;
            let text = String::from_utf8_lossy(&chunk);
            
            for line in text.lines() {
                if let Ok(parsed) = serde_json::from_str::<OllamaStreamChunk>(line) {
                    if model.is_empty() {
                        model = parsed.model.clone();
                    }
                    let content = parsed.message.content;
                    if !content.is_empty() {
                        full_content.push_str(&content);
                        if !on_chunk(&content) {
                            return Err(SummaryError::Cancelled);
                        }
                    }
                    if parsed.done {
                        break;
                    }
                }
            }
        }

        Ok(SummaryResult {
            content: full_content,
            model,
            usage: None,
            latency_ms: 0,
        })
    }
}

/// 獲取可用模型列表
pub async fn fetch_available_models(
    provider: &ProviderType,
    base_url: &str,
    api_key: &str,
) -> Result<Vec<String>, String> {
    let client = Client::builder()
        .timeout(Duration::from_secs(15))
        .build()
        .map_err(|e| format!("建立 HTTP Client 失敗：{e}"))?;

    match provider {
        ProviderType::OpenAI | ProviderType::Custom => {
            let url = format!("{}/models", base_url.trim_end_matches('/'));
            let mut req = client.get(&url);
            if !api_key.is_empty() {
                req = req.bearer_auth(api_key);
            }
            let resp = req.send().await.map_err(|e| format!("請求失敗：{e}"))?;
            if !resp.status().is_success() {
                return Err(format!("HTTP {}", resp.status()));
            }
            let json: OpenAIModelsResponse = resp.json().await.map_err(|e| format!("解析失敗：{e}"))?;
            Ok(json.data.into_iter().map(|m| m.id).collect())
        }
        ProviderType::AzureOpenAI => {
            // Azure 不提供 models 端點，返回部署名稱建議
            Ok(vec!["gpt-4o".to_string(), "gpt-4".to_string(), "gpt-35-turbo".to_string()])
        }
        ProviderType::Anthropic => {
            // Anthropic 不提供 models 端點
            Ok(vec!["claude-3-5-sonnet-20241022".to_string(), "claude-3-5-haiku-20241022".to_string(), "claude-3-opus-20240229".to_string()])
        }
        ProviderType::Ollama => {
            let url = format!("{}/api/tags", base_url.trim_end_matches('/'));
            let resp = client.get(&url).send().await.map_err(|e| format!("請求失敗：{e}"))?;
            if !resp.status().is_success() {
                return Err(format!("HTTP {}", resp.status()));
            }
            let json: OllamaModelsResponse = resp.json().await.map_err(|e| format!("解析失敗：{e}"))?;
            Ok(json.models.into_iter().map(|m| m.name).collect())
        }
    }
}

// ===== Request/Response 結構 =====

#[derive(Serialize)]
struct OpenAIChatRequest {
    model: String,
    messages: Vec<OpenAIChatMessage>,
    temperature: f32,
    max_tokens: Option<i32>,
    stream: Option<bool>,
    stream_options: Option<StreamOptions>,
}

#[derive(Serialize)]
struct StreamOptions {
    include_usage: bool,
}

#[derive(Serialize, Deserialize, Clone)]
struct OpenAIChatMessage {
    role: String,
    content: String,
}

#[derive(Deserialize)]
struct OpenAIChatResponse {
    model: String,
    choices: Vec<OpenAIChoice>,
    usage: Option<OpenAIUsage>,
}

#[derive(Deserialize)]
struct OpenAIChoice {
    message: OpenAIChatMessage,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct OpenAIUsage {
    prompt_tokens: u32,
    completion_tokens: u32,
    total_tokens: u32,
}

#[derive(Deserialize)]
struct OpenAIStreamChunk {
    model: String,
    choices: Vec<OpenAIStreamChoice>,
    usage: Option<OpenAIUsage>,
}

#[derive(Deserialize)]
struct OpenAIStreamChoice {
    delta: OpenAIStreamDelta,
    finish_reason: Option<String>,
}

#[derive(Deserialize)]
struct OpenAIStreamDelta {
    content: Option<String>,
}

#[derive(Deserialize)]
struct OpenAIModelsResponse {
    data: Vec<OpenAIModel>,
}

#[derive(Deserialize)]
struct OpenAIModel {
    id: String,
}

// ===== Anthropic =====

#[derive(Serialize)]
struct AnthropicRequest {
    model: String,
    max_tokens: u32,
    temperature: f32,
    system: Option<String>,
    messages: Vec<AnthropicMessage>,
    stream: bool,
}

#[derive(Serialize)]
struct AnthropicMessage {
    role: String,
    content: Vec<AnthropicContent>,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "type")]
enum AnthropicContent {
    #[serde(rename = "text")]
    Text { text: String },
}

#[derive(Deserialize)]
struct AnthropicResponse {
    model: String,
    content: Vec<AnthropicContent>,
    usage: AnthropicUsage,
}

#[derive(Deserialize)]
struct AnthropicUsage {
    input_tokens: u32,
    output_tokens: u32,
}

#[derive(Deserialize)]
struct AnthropicStreamEvent {
    #[serde(rename = "type")]
    event_type: String,
    message: Option<AnthropicStreamMessage>,
    delta: Option<AnthropicContentDelta>,
    usage: Option<AnthropicStreamUsage>,
}

#[derive(Deserialize)]
struct AnthropicStreamMessage {
    model: String,
    usage: AnthropicUsage,
}

#[derive(Deserialize)]
#[serde(tag = "type")]
enum AnthropicContentDelta {
    #[serde(rename = "text_delta")]
    Text { text: String },
}

#[derive(Deserialize)]
struct AnthropicStreamUsage {
    output_tokens: u32,
}

// ===== Ollama =====

#[derive(Serialize)]
struct OllamaChatRequest {
    model: String,
    messages: Vec<OllamaMessage>,
    stream: bool,
    options: Option<OllamaOptions>,
}

#[derive(Serialize)]
struct OllamaOptions {
    temperature: Option<f32>,
    num_predict: Option<i32>,
}

#[derive(Serialize, Deserialize, Clone)]
struct OllamaMessage {
    role: String,
    content: String,
}

#[derive(Deserialize)]
struct OllamaChatResponse {
    model: String,
    message: OllamaMessage,
    done: bool,
}

#[derive(Deserialize)]
struct OllamaStreamChunk {
    model: String,
    message: OllamaMessage,
    done: bool,
}

#[derive(Deserialize)]
struct OllamaModelsResponse {
    models: Vec<OllamaModel>,
}

#[derive(Deserialize)]
struct OllamaModel {
    name: String,
}

// ===== 便利函數 =====

/// 建立預設設定（用於 UI 初始化）
pub fn default_settings_for_provider(provider: ProviderType) -> SummarySettings {
    let mut settings = SummarySettings::default();
    settings.provider = provider.clone();
    settings.base_url = provider.default_base_url().to_string();
    
    // 設定第一個預設模型
    if let Some(first_model) = provider.default_models().first() {
        settings.model = first_model.to_string();
    }
    
    settings
}

/// 簡單的一次性摘要函數（向後相容）
pub async fn summarize_text(settings: &SummarySettings, transcript: &str) -> Result<String, String> {
    let client = SummaryClient::new(settings.clone())
        .map_err(|e| e.to_string())?;
    let result = client.summarize(transcript).await
        .map_err(|e| e.to_string())?;
    Ok(result.content)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_provider_defaults() {
        assert_eq!(ProviderType::OpenAI.default_base_url(), "https://api.openai.com/v1");
        assert_eq!(ProviderType::Ollama.default_base_url(), "http://localhost:11434");
        assert!(ProviderType::Ollama.default_models().contains(&"llama3.1"));
    }

    #[test]
    fn test_prompt_template_replacement() {
        let template = "摘要：{transcript}";
        let result = template.replace("{transcript}", "測試內容");
        assert_eq!(result, "摘要：測試內容");
    }

    #[test]
    fn test_default_settings() {
        let settings = SummarySettings::default();
        assert_eq!(settings.temperature, 0.3);
        assert_eq!(settings.max_tokens, 4096);
        assert!(settings.system_prompt.contains("會議"));
    }
}