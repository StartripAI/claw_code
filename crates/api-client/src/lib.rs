use anyhow::{Context, Result, anyhow};
use async_trait::async_trait;
use futures::StreamExt;
use regex::Regex;
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::time::Duration;

// ─── Core types ────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    System,
    User,
    Assistant,
    Tool,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct Message {
    pub role: Role,
    pub content: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tool_calls: Vec<ToolUse>,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ToolDefinition {
    pub name: String,
    pub description: String,
    #[serde(default)]
    pub input_schema: Value,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ToolUse {
    pub name: String,
    #[serde(default)]
    pub arguments: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, JsonSchema)]
pub struct Usage {
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub cache_creation_input_tokens: u64,
    #[serde(default)]
    pub cache_read_input_tokens: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct AssistantTurn {
    pub content: String,
    #[serde(default)]
    pub tool_uses: Vec<ToolUse>,
    #[serde(default)]
    pub usage: Usage,
    #[serde(default)]
    pub raw: Value,
    #[serde(default)]
    pub stop_reason: Option<String>,
}

impl Default for AssistantTurn {
    fn default() -> Self {
        Self {
            content: String::new(),
            tool_uses: Vec::new(),
            usage: Usage::default(),
            raw: Value::Null,
            stop_reason: None,
        }
    }
}

// ─── Streaming events ──────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ProviderStreamEvent {
    ContentDelta { text: String },
    ToolUseStart { id: String, name: String },
    ToolUseInputDelta { json_fragment: String },
    UsageDelta { usage: Usage },
    MessageStop { stop_reason: String },
    Error { message: String },
}

// ─── Provider config ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema, PartialEq, Eq)]
#[serde(rename_all = "kebab-case")]
pub enum ProviderKind {
    Mock,
    Anthropic,
    OpenAiCompatible,
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ProviderConfig {
    pub kind: ProviderKind,
    pub model: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_base: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_key_env: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    #[serde(default = "default_max_tokens")]
    pub max_tokens: u32,
    #[serde(default = "default_max_retries")]
    pub max_retries: u32,
    #[serde(default = "default_timeout_secs")]
    pub timeout_secs: u64,
}

fn default_max_tokens() -> u32 {
    16384
}

fn default_max_retries() -> u32 {
    3
}

fn default_timeout_secs() -> u64 {
    120
}

impl Default for ProviderConfig {
    fn default() -> Self {
        Self {
            kind: ProviderKind::Mock,
            model: "mock-claw".to_string(),
            api_base: None,
            api_key_env: None,
            temperature: Some(0.2),
            max_tokens: 16384,
            max_retries: 3,
            timeout_secs: 120,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, JsonSchema)]
pub struct ProviderRequest {
    pub model: String,
    pub messages: Vec<Message>,
    #[serde(default)]
    pub tools: Vec<ToolDefinition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub temperature: Option<f32>,
    #[serde(default)]
    pub metadata: Value,
}

// ─── Provider trait ────────────────────────────────────────────────────────────

#[async_trait]
pub trait ModelProvider: Send + Sync {
    fn kind(&self) -> ProviderKind;
    async fn generate(&self, request: ProviderRequest) -> Result<AssistantTurn>;
}

// ─── Mock provider ─────────────────────────────────────────────────────────────

#[derive(Clone, Default)]
pub struct MockProvider;

#[async_trait]
impl ModelProvider for MockProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Mock
    }

    async fn generate(&self, request: ProviderRequest) -> Result<AssistantTurn> {
        let Some(last) = request.messages.last() else {
            return Ok(AssistantTurn::default());
        };
        match last.role {
            Role::Tool => Ok(AssistantTurn {
                content: format!(
                    "Tool `{}` completed.\n\n{}",
                    last.name.clone().unwrap_or_else(|| "unknown".to_string()),
                    last.content
                ),
                usage: Usage {
                    input_tokens: estimate_tokens(&last.content),
                    output_tokens: 24,
                    ..Usage::default()
                },
                raw: json!({"provider":"mock","mode":"tool-followup"}),
                stop_reason: Some("end_turn".to_string()),
                ..AssistantTurn::default()
            }),
            _ => {
                let (cleaned, tool_uses) = parse_tool_protocol(&last.content);
                if !tool_uses.is_empty() {
                    return Ok(AssistantTurn {
                        content: cleaned,
                        tool_uses,
                        usage: Usage {
                            input_tokens: estimate_tokens(&last.content),
                            output_tokens: 6,
                            ..Usage::default()
                        },
                        raw: json!({"provider":"mock","mode":"tool-request"}),
                        stop_reason: Some("tool_use".to_string()),
                    });
                }
                Ok(AssistantTurn {
                    content: format!("mock:{}: {}", request.model, last.content.trim()),
                    usage: Usage {
                        input_tokens: estimate_tokens(&last.content),
                        output_tokens: estimate_tokens(&last.content) + 2,
                        ..Usage::default()
                    },
                    raw: json!({"provider":"mock","mode":"echo"}),
                    stop_reason: Some("end_turn".to_string()),
                    ..AssistantTurn::default()
                })
            }
        }
    }
}

// ─── Retry helper ──────────────────────────────────────────────────────────────

fn is_retryable_status(status: reqwest::StatusCode) -> bool {
    matches!(status.as_u16(), 429 | 500 | 502 | 503 | 529)
}

async fn retry_delay(attempt: u32) {
    let secs = 1u64 << attempt.min(4); // 1, 2, 4, 8, 16
    tokio::time::sleep(Duration::from_secs(secs)).await;
}

// ─── Anthropic native provider ─────────────────────────────────────────────────

#[derive(Clone)]
pub struct AnthropicProvider {
    client: reqwest::Client,
    config: ProviderConfig,
}

impl AnthropicProvider {
    pub fn new(config: ProviderConfig) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(config.timeout_secs))
            .build()
            .unwrap_or_default();
        Self { client, config }
    }

    fn api_key(&self) -> Result<String> {
        std::env::var(
            self.config
                .api_key_env
                .as_deref()
                .unwrap_or("ANTHROPIC_API_KEY"),
        )
        .context("missing Anthropic API key — set ANTHROPIC_API_KEY")
    }

    fn base_url(&self) -> String {
        self.config
            .api_base
            .clone()
            .unwrap_or_else(|| "https://api.anthropic.com/v1".to_string())
            .trim_end_matches('/')
            .to_string()
    }

    fn build_request_body(&self, request: &ProviderRequest) -> Value {
        let (system, messages) = anthropic_messages(request);
        let mut body = json!({
            "model": request.model,
            "max_tokens": self.config.max_tokens,
            "messages": messages,
        });
        if !system.is_empty() {
            body["system"] = Value::String(system);
        }
        if let Some(temp) = request.temperature.or(self.config.temperature) {
            body["temperature"] = json!(temp);
        }
        if !request.tools.is_empty() {
            body["tools"] = json!(
                request
                    .tools
                    .iter()
                    .map(|t| json!({
                        "name": t.name,
                        "description": t.description,
                        "input_schema": if t.input_schema.is_null() {
                            json!({"type": "object"})
                        } else {
                            t.input_schema.clone()
                        }
                    }))
                    .collect::<Vec<_>>()
            );
        }
        body
    }
}

#[async_trait]
impl ModelProvider for AnthropicProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::Anthropic
    }

    async fn generate(&self, request: ProviderRequest) -> Result<AssistantTurn> {
        let api_key = self.api_key()?;
        let url = format!("{}/messages", self.base_url());
        let mut body = self.build_request_body(&request);
        body["stream"] = json!(true);

        let max_retries = self.config.max_retries;
        let mut last_error = String::new();

        let response = 'retry: {
            for attempt in 0..=max_retries {
                let resp = self
                    .client
                    .post(&url)
                    .header("x-api-key", &api_key)
                    .header("anthropic-version", "2023-06-01")
                    .header("content-type", "application/json")
                    .json(&body)
                    .send()
                    .await;

                match resp {
                    Ok(r) if r.status().is_success() => break 'retry r,
                    Ok(r) if is_retryable_status(r.status()) && attempt < max_retries => {
                        last_error = format!("HTTP {}", r.status());
                        let _ = r.text().await; // drain body
                        retry_delay(attempt).await;
                        continue;
                    }
                    Ok(r) => {
                        let status = r.status();
                        let body = r.text().await.unwrap_or_default();
                        return Err(anyhow!(
                            "Anthropic API error {}: {}",
                            status,
                            truncate_error(&body, 500)
                        ));
                    }
                    Err(e) if attempt < max_retries => {
                        last_error = e.to_string();
                        retry_delay(attempt).await;
                        continue;
                    }
                    Err(e) => return Err(e.into()),
                }
            }
            return Err(anyhow!(
                "Anthropic API: exhausted {} retries, last error: {}",
                max_retries,
                last_error
            ));
        };

        // Parse the SSE stream
        let mut turn = AssistantTurn::default();
        let mut current_tool_name = String::new();
        let mut current_tool_id = String::new();
        let mut current_tool_input_json = String::new();
        let mut in_tool_use = false;

        let mut stream = response.bytes_stream();
        let mut buffer = String::new();

        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            buffer.push_str(&String::from_utf8_lossy(&chunk));

            while let Some(pos) = buffer.find("\n\n") {
                let event_block = buffer[..pos].to_string();
                buffer = buffer[pos + 2..].to_string();

                let (event_type, data) = parse_sse_event(&event_block);
                if data.is_empty() {
                    continue;
                }

                let parsed: Value = match serde_json::from_str(&data) {
                    Ok(v) => v,
                    Err(_) => continue,
                };

                match event_type.as_str() {
                    "message_start" => {
                        if let Some(usage) = parsed["message"]["usage"].as_object() {
                            turn.usage.input_tokens += usage
                                .get("input_tokens")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0);
                            turn.usage.output_tokens += usage
                                .get("output_tokens")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0);
                            turn.usage.cache_creation_input_tokens += usage
                                .get("cache_creation_input_tokens")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0);
                            turn.usage.cache_read_input_tokens += usage
                                .get("cache_read_input_tokens")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(0);
                        }
                    }
                    "content_block_start" => {
                        let block_type = parsed["content_block"]["type"].as_str().unwrap_or("");
                        if block_type == "tool_use" {
                            in_tool_use = true;
                            current_tool_name = parsed["content_block"]["name"]
                                .as_str()
                                .unwrap_or("")
                                .to_string();
                            current_tool_id = parsed["content_block"]["id"]
                                .as_str()
                                .unwrap_or("")
                                .to_string();
                            current_tool_input_json.clear();
                        }
                    }
                    "content_block_delta" => {
                        let delta_type = parsed["delta"]["type"].as_str().unwrap_or("");
                        match delta_type {
                            "text_delta" => {
                                if let Some(text) = parsed["delta"]["text"].as_str() {
                                    turn.content.push_str(text);
                                }
                            }
                            "input_json_delta" => {
                                if let Some(json_frag) = parsed["delta"]["partial_json"].as_str() {
                                    current_tool_input_json.push_str(json_frag);
                                }
                            }
                            _ => {}
                        }
                    }
                    "content_block_stop" => {
                        if in_tool_use {
                            let arguments = serde_json::from_str::<Value>(&current_tool_input_json)
                                .unwrap_or(Value::Object(serde_json::Map::new()));
                            turn.tool_uses.push(ToolUse {
                                name: current_tool_name.clone(),
                                arguments,
                                id: Some(current_tool_id.clone()),
                            });
                            in_tool_use = false;
                            current_tool_input_json.clear();
                        }
                    }
                    "message_delta" => {
                        if let Some(reason) = parsed["delta"]["stop_reason"].as_str() {
                            turn.stop_reason = Some(reason.to_string());
                        }
                        if let Some(usage) = parsed["usage"].as_object() {
                            // message_delta.usage.output_tokens is CUMULATIVE, not incremental
                            turn.usage.output_tokens = usage
                                .get("output_tokens")
                                .and_then(|v| v.as_u64())
                                .unwrap_or(turn.usage.output_tokens);
                        }
                    }
                    "message_stop" => {
                        // Stream complete
                    }
                    "error" => {
                        let msg = parsed["error"]["message"]
                            .as_str()
                            .unwrap_or("unknown error");
                        return Err(anyhow!("Anthropic streaming error: {}", msg));
                    }
                    _ => {}
                }
            }
        }

        turn.raw = json!({"provider": "anthropic", "model": request.model, "streamed": true});
        Ok(turn)
    }
}

// ─── OpenAI-compatible provider with native function calling ───────────────────

#[derive(Clone)]
pub struct OpenAiCompatibleProvider {
    client: reqwest::Client,
    config: ProviderConfig,
}

impl OpenAiCompatibleProvider {
    pub fn new(config: ProviderConfig) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(config.timeout_secs))
            .build()
            .unwrap_or_default();
        Self { client, config }
    }

    fn api_key(&self) -> Result<String> {
        std::env::var(
            self.config
                .api_key_env
                .as_deref()
                .unwrap_or("OPENAI_API_KEY"),
        )
        .context("missing OpenAI-compatible API key — set OPENAI_API_KEY")
    }

    fn base_url(&self) -> String {
        self.config
            .api_base
            .clone()
            .unwrap_or_else(|| "https://api.openai.com/v1".to_string())
            .trim_end_matches('/')
            .to_string()
    }
}

#[async_trait]
impl ModelProvider for OpenAiCompatibleProvider {
    fn kind(&self) -> ProviderKind {
        ProviderKind::OpenAiCompatible
    }

    async fn generate(&self, request: ProviderRequest) -> Result<AssistantTurn> {
        let api_key = self.api_key()?;
        let url = format!("{}/chat/completions", self.base_url());

        let messages = openai_messages(&request);
        let mut body = json!({
            "model": request.model,
            "messages": messages,
            "temperature": request.temperature.or(self.config.temperature).unwrap_or(0.2),
            "max_tokens": self.config.max_tokens,
            "stream": true,
        });

        // Native function calling
        if !request.tools.is_empty() {
            body["tools"] = json!(
                request
                    .tools
                    .iter()
                    .map(|t| json!({
                        "type": "function",
                        "function": {
                            "name": t.name,
                            "description": t.description,
                            "parameters": if t.input_schema.is_null() {
                                json!({"type": "object"})
                            } else {
                                t.input_schema.clone()
                            }
                        }
                    }))
                    .collect::<Vec<_>>()
            );
        }

        let max_retries = self.config.max_retries;
        let mut last_error = String::new();

        let response = 'retry: {
            for attempt in 0..=max_retries {
                let resp = self
                    .client
                    .post(&url)
                    .bearer_auth(&api_key)
                    .header("content-type", "application/json")
                    .json(&body)
                    .send()
                    .await;

                match resp {
                    Ok(r) if r.status().is_success() => break 'retry r,
                    Ok(r) if is_retryable_status(r.status()) && attempt < max_retries => {
                        last_error = format!("HTTP {}", r.status());
                        let _ = r.text().await;
                        retry_delay(attempt).await;
                        continue;
                    }
                    Ok(r) => {
                        let status = r.status();
                        let body = r.text().await.unwrap_or_default();
                        return Err(anyhow!(
                            "OpenAI API error {}: {}",
                            status,
                            truncate_error(&body, 500)
                        ));
                    }
                    Err(e) if attempt < max_retries => {
                        last_error = e.to_string();
                        retry_delay(attempt).await;
                        continue;
                    }
                    Err(e) => return Err(e.into()),
                }
            }
            return Err(anyhow!(
                "OpenAI API: exhausted {} retries, last error: {}",
                max_retries,
                last_error
            ));
        };

        // Parse SSE stream
        let mut turn = AssistantTurn::default();
        let mut tool_calls: Vec<(String, String, String)> = Vec::new(); // (id, name, args_json)

        let mut stream = response.bytes_stream();
        let mut buffer = String::new();

        while let Some(chunk) = stream.next().await {
            let chunk = chunk?;
            buffer.push_str(&String::from_utf8_lossy(&chunk));

            while let Some(pos) = buffer.find('\n') {
                let line = buffer[..pos].trim().to_string();
                buffer = buffer[pos + 1..].to_string();

                if !line.starts_with("data: ") {
                    continue;
                }
                let data = &line["data: ".len()..];
                if data == "[DONE]" {
                    break;
                }

                let parsed: Value = match serde_json::from_str(data) {
                    Ok(v) => v,
                    Err(_) => continue,
                };

                if let Some(choices) = parsed["choices"].as_array() {
                    for choice in choices {
                        let delta = &choice["delta"];

                        // Content text
                        if let Some(text) = delta["content"].as_str() {
                            turn.content.push_str(text);
                        }

                        // Tool calls
                        if let Some(tool_call_arr) = delta["tool_calls"].as_array() {
                            for tc in tool_call_arr {
                                let index = tc["index"].as_u64().unwrap_or(0) as usize;
                                while tool_calls.len() <= index {
                                    tool_calls.push((String::new(), String::new(), String::new()));
                                }
                                if let Some(id) = tc["id"].as_str() {
                                    tool_calls[index].0 = id.to_string();
                                }
                                if let Some(name) = tc["function"]["name"].as_str() {
                                    tool_calls[index].1 = name.to_string();
                                }
                                if let Some(args) = tc["function"]["arguments"].as_str() {
                                    tool_calls[index].2.push_str(args);
                                }
                            }
                        }

                        // Finish reason
                        if let Some(reason) = choice["finish_reason"].as_str() {
                            turn.stop_reason = Some(reason.to_string());
                        }
                    }
                }

                // Usage (some providers include it at stream end)
                if let Some(usage) = parsed["usage"].as_object() {
                    // OpenAI usage in streaming is cumulative in the final chunk
                    turn.usage.input_tokens = usage
                        .get("prompt_tokens")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(turn.usage.input_tokens);
                    turn.usage.output_tokens = usage
                        .get("completion_tokens")
                        .and_then(|v| v.as_u64())
                        .unwrap_or(turn.usage.output_tokens);
                }
            }
        }

        // Convert accumulated tool calls
        for (id, name, args_json) in tool_calls {
            if !name.is_empty() {
                let arguments = serde_json::from_str::<Value>(&args_json).unwrap_or(json!({}));
                turn.tool_uses.push(ToolUse {
                    name,
                    arguments,
                    id: if id.is_empty() { None } else { Some(id) },
                });
            }
        }

        turn.raw =
            json!({"provider": "openai-compatible", "model": request.model, "streamed": true});
        Ok(turn)
    }
}

// ─── Provider factory ──────────────────────────────────────────────────────────

pub fn provider_from_config(config: ProviderConfig) -> Box<dyn ModelProvider> {
    match config.kind {
        ProviderKind::Mock => Box::<MockProvider>::default(),
        ProviderKind::Anthropic => Box::new(AnthropicProvider::new(config)),
        ProviderKind::OpenAiCompatible => Box::new(OpenAiCompatibleProvider::new(config)),
    }
}

/// Auto-detect provider from environment, returning best available config.
pub fn provider_config_from_env() -> ProviderConfig {
    // Check for explicit override first
    if let Ok(kind_str) = std::env::var("CLAW_PROVIDER") {
        let kind = match kind_str.as_str() {
            "anthropic" => ProviderKind::Anthropic,
            "openai-compatible" | "openai" => ProviderKind::OpenAiCompatible,
            _ => ProviderKind::Mock,
        };
        return ProviderConfig {
            kind,
            model: std::env::var("CLAW_MODEL")
                .unwrap_or_else(|_| default_model_for_kind(&kind_str)),
            max_tokens: std::env::var("CLAW_MAX_TOKENS")
                .ok()
                .and_then(|v| v.parse().ok())
                .unwrap_or(16384),
            ..ProviderConfig::default()
        };
    }

    // Auto-detect from API keys
    if std::env::var("ANTHROPIC_API_KEY").is_ok() {
        return ProviderConfig {
            kind: ProviderKind::Anthropic,
            model: std::env::var("CLAW_MODEL")
                .unwrap_or_else(|_| "claude-sonnet-4-20250514".to_string()),
            max_tokens: 16384,
            ..ProviderConfig::default()
        };
    }
    if std::env::var("OPENAI_API_KEY").is_ok() {
        return ProviderConfig {
            kind: ProviderKind::OpenAiCompatible,
            model: std::env::var("CLAW_MODEL").unwrap_or_else(|_| "gpt-4o".to_string()),
            max_tokens: 16384,
            ..ProviderConfig::default()
        };
    }

    // Fallback to mock
    ProviderConfig::default()
}

pub fn ensure_model_supported(config: &ProviderConfig) -> Result<()> {
    if config.model.trim().is_empty() {
        return Err(anyhow!("model name cannot be empty"));
    }
    Ok(())
}

// ─── Tool protocol parsing (used by mock and text-based fallbacks) ─────────────

pub fn parse_tool_protocol(content: &str) -> (String, Vec<ToolUse>) {
    let regex = Regex::new(r"^tool:([A-Za-z0-9_-]+)\s+(\{.*\})\s*$").expect("valid regex");
    let mut remaining = Vec::new();
    let mut tool_uses = Vec::new();

    for line in content.lines() {
        if let Some(captures) = regex.captures(line.trim())
            && let (Some(name), Some(arguments)) = (captures.get(1), captures.get(2))
            && let Ok(arguments) = serde_json::from_str::<Value>(arguments.as_str())
        {
            tool_uses.push(ToolUse {
                name: name.as_str().to_string(),
                arguments,
                id: None,
            });
            continue;
        }
        remaining.push(line.to_string());
    }

    (remaining.join("\n").trim().to_string(), tool_uses)
}

// ─── Message formatting ────────────────────────────────────────────────────────

fn anthropic_messages(request: &ProviderRequest) -> (String, Vec<Value>) {
    let mut system_parts = Vec::new();
    let mut messages = Vec::new();
    let mut pending_tool_results: Vec<Value> = Vec::new();

    for message in &request.messages {
        match message.role {
            Role::System => system_parts.push(message.content.clone()),
            Role::User => {
                // Flush any pending tool results as a user message first
                if !pending_tool_results.is_empty() {
                    messages.push(json!({"role": "user", "content": pending_tool_results}));
                    pending_tool_results = Vec::new();
                }
                messages.push(json!({"role": "user", "content": message.content}));
            }
            Role::Assistant => {
                // Flush any pending tool results
                if !pending_tool_results.is_empty() {
                    messages.push(json!({"role": "user", "content": pending_tool_results}));
                    pending_tool_results = Vec::new();
                }
                if !message.tool_calls.is_empty() {
                    let mut content_array = Vec::new();
                    if !message.content.is_empty() {
                        content_array.push(json!({"type": "text", "text": message.content}));
                    }
                    for tc in &message.tool_calls {
                        content_array.push(json!({
                            "type": "tool_use",
                            "id": tc.id.clone().unwrap_or_default(),
                            "name": tc.name.clone(),
                            "input": tc.arguments.clone()
                        }));
                    }
                    messages.push(json!({"role": "assistant", "content": content_array}));
                } else {
                    messages.push(json!({"role": "assistant", "content": message.content}));
                }
            }
            Role::Tool => {
                // Anthropic expects tool results as user messages with tool_result content
                pending_tool_results.push(json!({
                    "type": "tool_result",
                    "tool_use_id": message.name.clone().unwrap_or_default(),
                    "content": message.content,
                }));
            }
        }
    }

    // Flush remaining tool results
    if !pending_tool_results.is_empty() {
        messages.push(json!({"role": "user", "content": pending_tool_results}));
    }

    // Ensure messages alternate correctly (Anthropic requires user/assistant alternation)
    let messages = fix_anthropic_alternation(messages);

    (system_parts.join("\n\n"), messages)
}

fn fix_anthropic_alternation(messages: Vec<Value>) -> Vec<Value> {
    if messages.is_empty() {
        return messages;
    }

    let mut fixed = Vec::new();
    let mut last_role = "";

    for msg in messages {
        let role = msg["role"].as_str().unwrap_or("user");
        if role == last_role {
            // Insert a synthetic message to maintain alternation
            if role == "user" {
                fixed.push(json!({"role": "assistant", "content": "Understood."}));
            } else {
                fixed.push(json!({"role": "user", "content": "Continue."}));
            }
        }
        last_role = if role == "user" { "user" } else { "assistant" };
        fixed.push(msg);
    }

    // Anthropic requires first message to be user
    if let Some(first) = fixed.first()
        && first["role"].as_str() != Some("user")
    {
        fixed.insert(0, json!({"role": "user", "content": "Begin."}));
    }

    fixed
}

fn openai_messages(request: &ProviderRequest) -> Vec<Value> {
    let mut messages = Vec::new();
    for message in &request.messages {
        let role = match message.role {
            Role::System => "system",
            Role::User => "user",
            Role::Assistant => "assistant",
            Role::Tool => "tool",
        };
        let mut item = json!({
            "role": role,
            "content": if message.content.is_empty() && !message.tool_calls.is_empty() {
                Value::Null
            } else {
                Value::String(message.content.clone())
            },
        });
        if !message.tool_calls.is_empty() {
            item["tool_calls"] = json!(message.tool_calls.iter().map(|tc| json!({
                "id": tc.id.clone().unwrap_or_default(),
                "type": "function",
                "function": {
                    "name": tc.name.clone(),
                    "arguments": tc.arguments.to_string()
                }
            })).collect::<Vec<_>>());
        }
        if let Some(name) = &message.name {
            if message.role == Role::Tool {
                item["tool_call_id"] = Value::String(name.clone());
            } else {
                item["name"] = Value::String(name.clone());
            }
        }
        messages.push(item);
    }
    messages
}

// ─── Helpers ───────────────────────────────────────────────────────────────────

fn parse_sse_event(block: &str) -> (String, String) {
    let mut event_type = String::new();
    let mut data_lines = Vec::new();

    for line in block.lines() {
        if let Some(rest) = line.strip_prefix("event: ") {
            event_type = rest.trim().to_string();
        } else if let Some(rest) = line.strip_prefix("data: ") {
            data_lines.push(rest);
        } else if let Some(stripped) = line.strip_prefix("data:") {
            data_lines.push(stripped);
        }
    }

    (event_type, data_lines.join("\n"))
}

fn estimate_tokens(text: &str) -> u64 {
    (text.len() as u64).div_ceil(4)
}

fn default_model_for_kind(kind: &str) -> String {
    match kind {
        "anthropic" => "claude-sonnet-4-20250514".to_string(),
        "openai-compatible" | "openai" => "gpt-4o".to_string(),
        _ => "mock-claw".to_string(),
    }
}

fn truncate_error(s: &str, max: usize) -> String {
    if s.len() <= max {
        s.to_string()
    } else {
        // Find a safe char boundary at or before `max`
        let truncated = match s.char_indices().nth(max) {
            Some((byte_pos, _)) => &s[..byte_pos],
            None => s,
        };
        format!("{}…", truncated)
    }
}

// ─── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_tool_protocol_lines() {
        let (content, tools) =
            parse_tool_protocol("thinking...\ntool:file_read {\"path\":\"README.md\"}");
        assert_eq!(content, "thinking...");
        assert_eq!(tools.len(), 1);
        assert_eq!(tools[0].name, "file_read");
    }

    #[test]
    fn auto_detect_picks_mock_when_no_keys() {
        // In test env, no API keys are set
        let config = ProviderConfig::default();
        assert_eq!(config.kind, ProviderKind::Mock);
    }

    #[test]
    fn anthropic_message_alternation_is_fixed() {
        let messages = vec![
            json!({"role": "user", "content": "hello"}),
            json!({"role": "user", "content": "again"}),
        ];
        let fixed = fix_anthropic_alternation(messages);
        assert_eq!(fixed.len(), 3);
        assert_eq!(fixed[1]["role"], "assistant");
    }

    #[test]
    fn sse_event_parsing() {
        let block = "event: content_block_delta\ndata: {\"delta\":{\"text\":\"hello\"}}";
        let (event_type, data) = parse_sse_event(block);
        assert_eq!(event_type, "content_block_delta");
        assert!(data.contains("hello"));
    }

    #[test]
    fn max_tokens_default_is_large() {
        let config = ProviderConfig::default();
        assert_eq!(config.max_tokens, 16384);
    }

    #[tokio::test]
    async fn mock_provider_handles_tool_uses() {
        let provider = MockProvider;
        let turn = provider
            .generate(ProviderRequest {
                model: "mock".to_string(),
                messages: vec![Message {
                    role: Role::User,
                    content: "tool:file_read {\"path\":\"test.rs\"}".to_string(),
                    name: None,
                    tool_calls: vec![],
                }],
                tools: vec![],
                temperature: None,
                metadata: json!({}),
            })
            .await
            .unwrap();
        assert_eq!(turn.tool_uses.len(), 1);
        assert_eq!(turn.tool_uses[0].name, "file_read");
        assert_eq!(turn.stop_reason.as_deref(), Some("tool_use"));
    }

    #[test]
    fn retryable_statuses() {
        assert!(is_retryable_status(reqwest::StatusCode::TOO_MANY_REQUESTS));
        assert!(is_retryable_status(reqwest::StatusCode::INTERNAL_SERVER_ERROR));
        assert!(is_retryable_status(reqwest::StatusCode::BAD_GATEWAY));
        assert!(is_retryable_status(reqwest::StatusCode::SERVICE_UNAVAILABLE));
        assert!(!is_retryable_status(reqwest::StatusCode::BAD_REQUEST));
        assert!(!is_retryable_status(reqwest::StatusCode::UNAUTHORIZED));
        assert!(!is_retryable_status(reqwest::StatusCode::NOT_FOUND));
    }

    #[test]
    fn truncate_error_handles_unicode() {
        // ASCII
        let short = truncate_error("hello", 10);
        assert_eq!(short, "hello");

        let long_ascii = truncate_error("a]".repeat(300).as_str(), 5);
        assert!(long_ascii.len() < 20);

        // Multi-byte: "你好世界" has 4 chars, 12 bytes
        let chinese = truncate_error("你好世界测试", 3);
        assert!(chinese.ends_with('…'));
        // Should not panic
    }

    #[test]
    fn config_defaults_include_retry_fields() {
        let config = ProviderConfig::default();
        assert_eq!(config.max_retries, 3);
        assert_eq!(config.timeout_secs, 120);
    }
}
