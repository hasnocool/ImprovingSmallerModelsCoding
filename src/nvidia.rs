// src/nvidia.rs
use crate::app::UiEvent;
use anyhow::{Context, bail};
use futures_util::StreamExt;
use serde_json::{Value, json};
use std::{collections::BTreeMap, time::Duration};
use tokio::sync::mpsc::Sender;

const DEFAULT_BASE_URL: &str = "https://integrate.api.nvidia.com/v1";
const MAX_SSE_LINE_BYTES: usize = 1024 * 1024;

pub const KNOWN_FREE_ENDPOINT_MODELS: &[(&str, &str)] = &[
    ("minimaxai/minimax-m3.1-flash", "MiniMax · coding and agentic workflows"),
    ("nvidia/nemotron-3.5-super-vl-120b-a12b", "NVIDIA · reasoning, coding and tool calling"),
    ("poolside/laguna-xs-2.1", "Poolside · agentic coding and terminal tasks"),
];

#[derive(Clone)]
pub struct NvidiaClient {
    client: reqwest::Client,
    api_key: Option<String>,
    base_url: String,
}

#[derive(Debug, Default)]
struct ToolCallAccumulator {
    id: String,
    name: String,
    arguments: String,
}

#[derive(Debug, Default)]
pub struct Completion {
    pub text: String,
    pub tool_calls: Vec<Value>,
}

impl NvidiaClient {
    pub fn from_env() -> anyhow::Result<Self> {
        let api_key = std::env::var("NVIDIA_API_KEY")
            .ok()
            .map(|value| value.trim().to_owned())
            .filter(|value| !value.is_empty());
        let base_url = std::env::var("NVIDIA_BASE_URL")
            .unwrap_or_else(|_| DEFAULT_BASE_URL.to_owned());
        let client = reqwest::Client::builder()
            .connect_timeout(Duration::from_secs(15))
            .timeout(Duration::from_secs(300))
            .user_agent(concat!("ismc/", env!("CARGO_PKG_VERSION")))
            .build()
            .context("building NVIDIA HTTP client")?;
        Ok(Self { client, api_key, base_url })
    }

    pub fn is_configured(&self) -> bool {
        self.api_key.is_some()
    }

    pub async fn stream_chat(
        &self,
        model: &str,
        messages: &[Value],
        tools: &[Value],
        events: &Sender<UiEvent>,
    ) -> anyhow::Result<Completion> {
        let api_key = self.api_key.as_deref()
            .context("NVIDIA_API_KEY is not set")?;
        let endpoint = format!("{}/chat/completions", self.base_url.trim_end_matches('/'));
        let mut body = json!({
            "model": model,
            "messages": messages,
            "stream": true,
            "max_tokens": 4096,
            "temperature": 0.2
        });
        if !tools.is_empty() {
            body["tools"] = json!(tools);
            body["tool_choice"] = json!("auto");
        }

        let response = self.client
            .post(endpoint)
            .bearer_auth(api_key)
            .header(reqwest::header::ACCEPT, "text/event-stream")
            .json(&body)
            .send()
            .await
            .context("sending request to NVIDIA NIM")?;

        let status = response.status();
        if !status.is_success() {
            let body = response.text().await.unwrap_or_else(|_| "<response body unavailable>".to_owned());
            let sanitized_body = body.replace(api_key, "[REDACTED]");
            let excerpt: String = sanitized_body.chars().take(2400).collect();
            bail!("NVIDIA API returned HTTP {status}: {excerpt}");
        }

        let mut stream = response.bytes_stream();
        let mut buffer = Vec::<u8>::new();
        let mut completion = Completion::default();
        let mut tool_calls: BTreeMap<usize, ToolCallAccumulator> = BTreeMap::new();
        let mut finished = false;

        while let Some(chunk) = stream.next().await {
            let chunk = chunk.context("reading NVIDIA response stream")?;
            buffer.extend_from_slice(&chunk);

            while let Some(newline) = buffer.iter().position(|byte| *byte == b'\n') {
                if newline + 1 > MAX_SSE_LINE_BYTES {
                    bail!("NVIDIA SSE event exceeded the {} byte safety limit", MAX_SSE_LINE_BYTES);
                }
                let line_bytes: Vec<u8> = buffer.drain(..=newline).collect();
                let line = String::from_utf8(line_bytes).context("NVIDIA SSE event was not valid UTF-8")?;
                if consume_sse_line(&line, &mut completion, &mut tool_calls, events).await? {
                    finished = true;
                    break;
                }
            }
            if buffer.len() > MAX_SSE_LINE_BYTES {
                bail!("NVIDIA SSE event exceeded the {} byte safety limit", MAX_SSE_LINE_BYTES);
            }
            if finished {
                break;
            }
        }

        if !finished && !buffer.is_empty() {
            let line = String::from_utf8(buffer).context("final NVIDIA SSE event was not valid UTF-8")?;
            let _ = consume_sse_line(&line, &mut completion, &mut tool_calls, events).await?;
        }

        completion.tool_calls = tool_calls.into_iter().map(|(_, call)| {
            json!({
                "id": call.id,
                "type": "function",
                "function": {
                    "name": call.name,
                    "arguments": call.arguments
                }
            })
        }).collect();

        Ok(completion)
    }
}

async fn consume_sse_line(
    line: &str,
    completion: &mut Completion,
    calls: &mut BTreeMap<usize, ToolCallAccumulator>,
    events: &Sender<UiEvent>,
) -> anyhow::Result<bool> {
    let line = line.trim_end_matches(['\r', '\n']);
    let Some(data) = line.strip_prefix("data:") else {
        return Ok(false);
    };
    let data = data.trim();
    if data == "[DONE]" {
        return Ok(true);
    }

    let value: Value = serde_json::from_str(data)
        .context("parsing an NVIDIA streaming event")?;
    let delta = value
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(|choice| choice.get("delta"))
        .cloned()
        .unwrap_or(Value::Null);

    if let Some(text) = delta.get("content").and_then(Value::as_str) {
        completion.text.push_str(text);
        events.send(UiEvent::Token(text.to_owned())).await
            .context("TUI event receiver closed while streaming model output")?;
    }

    if let Some(deltas) = delta.get("tool_calls").and_then(Value::as_array) {
        for item in deltas {
            let index = item.get("index").and_then(Value::as_u64).unwrap_or(0) as usize;
            let call = calls.entry(index).or_default();
            if let Some(id) = item.get("id").and_then(Value::as_str) {
                call.id.push_str(id);
            }
            if let Some(name) = item
                .get("function")
                .and_then(|function| function.get("name"))
                .and_then(Value::as_str)
            {
                call.name.push_str(name);
            }
            if let Some(arguments) = item
                .get("function")
                .and_then(|function| function.get("arguments"))
                .and_then(Value::as_str)
            {
                call.arguments.push_str(arguments);
            }
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn streams_text_deltas_through_the_bounded_event_channel() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(1);
        let mut completion = Completion::default();
        let mut calls = BTreeMap::new();

        consume_sse_line(
            r#"data: {"choices":[{"delta":{"content":"hello"}}]}"#,
            &mut completion,
            &mut calls,
            &tx,
        ).await.unwrap();

        assert_eq!(completion.text, "hello");
        assert!(matches!(rx.recv().await, Some(UiEvent::Token(token)) if token == "hello"));
    }

    #[tokio::test]
    async fn accumulates_streamed_tool_call_fragments() {
        let (tx, mut rx) = tokio::sync::mpsc::channel(8);
        let mut completion = Completion::default();
        let mut calls = BTreeMap::new();

        consume_sse_line(
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"call_","function":{"name":"read_","arguments":"{\"path\":"}}]}}]}"#,
            &mut completion,
            &mut calls,
            &tx,
        ).await.unwrap();
        consume_sse_line(
            r#"data: {"choices":[{"delta":{"tool_calls":[{"index":0,"id":"1","function":{"name":"file","arguments":"\"src/main.rs\"}"}}]}}]}"#,
            &mut completion,
            &mut calls,
            &tx,
        ).await.unwrap();
        assert!(matches!(rx.try_recv(), Err(tokio::sync::mpsc::error::TryRecvError::Empty)));

        let values: Vec<Value> = calls.into_values().map(|call| json!({
            "id": call.id,
            "type": "function",
            "function": {"name": call.name, "arguments": call.arguments}
        })).collect();
        assert_eq!(values[0]["id"], "call_1");
        assert_eq!(values[0]["function"]["name"], "read_file");
        assert_eq!(values[0]["function"]["arguments"], r#"{"path":"src/main.rs"}"#);
    }
}
