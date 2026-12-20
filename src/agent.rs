// src/agent.rs
use crate::{
    app::UiEvent,
    nvidia::NvidiaClient,
    workspace,
};
use anyhow::{Context, bail};
use serde_json::{Value, json};
use std::path::Path;
use tokio::sync::mpsc::UnboundedSender;

const MAX_TOOL_ROUNDS: usize = 6;

pub async fn run_turn(
    mut messages: Vec<Value>,
    prompt: &str,
    root: &Path,
    client: &NvidiaClient,
    model: &str,
    events: UnboundedSender<UiEvent>,
) -> anyhow::Result<Vec<Value>> {
    messages.push(json!({"role": "user", "content": prompt}));
    let tools = tool_definitions();

    for round in 0..MAX_TOOL_ROUNDS {
        let completion = client.stream_chat(model, &messages, &tools, &events).await?;
        if completion.tool_calls.is_empty() {
            messages.push(json!({"role": "assistant", "content": completion.text}));
            return Ok(messages);
        }

        let assistant_text = completion.text;
        let tool_calls = completion.tool_calls;
        messages.push(json!({
            "role": "assistant",
            "content": if assistant_text.is_empty() { Value::Null } else { Value::String(assistant_text) },
            "tool_calls": tool_calls
        }));

        for call in tool_calls {
            let call_id = call.get("id").and_then(Value::as_str).unwrap_or("missing-call-id");
            let function = call.get("function").context("tool call is missing function")?;
            let name = function.get("name").and_then(Value::as_str).unwrap_or_default();
            let raw_arguments = function.get("arguments").and_then(Value::as_str).unwrap_or("{}");
            let arguments: Value = serde_json::from_str(raw_arguments)
                .with_context(|| format!("invalid arguments for tool {name}"))?;

            let _ = events.send(UiEvent::Activity(format!("Tool · {name}")));
            let result = match execute_tool(name, &arguments, root, &events).await {
                Ok(result) => result,
                Err(error) => format!("Tool error: {error:#}"),
            };
            messages.push(json!({
                "role": "tool",
                "tool_call_id": call_id,
                "content": result
            }));
        }

        let _ = events.send(UiEvent::Activity(format!(
            "Tool round {} of {} complete.", round + 1, MAX_TOOL_ROUNDS
        )));
    }

    messages.push(json!({
        "role": "user",
        "content": "The tool-call budget for this turn is exhausted. Summarize verified findings and any staged changes. Do not claim unverified work is complete."
    }));
    let completion = client.stream_chat(model, &messages, &[], &events).await?;
    messages.push(json!({"role": "assistant", "content": completion.text}));
    Ok(messages)
}

async fn execute_tool(
    name: &str,
    args: &Value,
    root: &Path,
    events: &UnboundedSender<UiEvent>,
) -> anyhow::Result<String> {
    match name {
        "list_files" => {
            let limit = args.get("limit").and_then(Value::as_u64).unwrap_or(100).clamp(1, 200) as usize;
            let files = workspace::list_files(root, limit).await?;
            Ok(files.join("\n"))
        }
        "read_file" => {
            let path = required_string(args, "path")?;
            let contents = workspace::read_file(root, path).await?;
            Ok(contents)
        }
        "search_code" => {
            let query = required_string(args, "query")?;
            let matches = workspace::search_code(root, query, 40).await?;
            Ok(if matches.is_empty() { "No matches found.".to_owned() } else { matches.join("\n") })
        }
        "propose_patch" => {
            let path = required_string(args, "path")?;
            let old_text = required_string(args, "old_text")?;
            let new_text = required_string(args, "new_text")?;
            let reason = args.get("reason").and_then(Value::as_str).unwrap_or("No reason provided.");
            let change = workspace::propose_patch(root, path, old_text, new_text, reason).await?;
            let summary = format!(
                "Staged exact-anchor patch for {} ({} resulting bytes). It has NOT been written. The user must inspect it and run /accept.",
                change.path,
                change.content.len()
            );
            let _ = events.send(UiEvent::ProposedEdit(change));
            Ok(summary)
        }
        "propose_edit" => {
            let path = required_string(args, "path")?;
            let content = required_string(args, "content")?;
            let reason = args.get("reason").and_then(Value::as_str).unwrap_or("No reason provided.");
            let change = workspace::propose_edit(root, path, content, reason).await?;
            let summary = format!(
                "Staged full-file proposal for {} ({} resulting bytes). It has NOT been written. The user must inspect it and run /accept.",
                change.path,
                change.content.len()
            );
            let _ = events.send(UiEvent::ProposedEdit(change));
            Ok(summary)
        }
        other => bail!("unknown tool: {other}"),
    }
}

fn required_string<'a>(args: &'a Value, key: &str) -> anyhow::Result<&'a str> {
    args.get(key).and_then(Value::as_str)
        .with_context(|| format!("tool argument '{key}' must be a string"))
}

fn tool_definitions() -> Vec<Value> {
    vec![
        json!({
            "type": "function",
            "function": {
                "name": "list_files",
                "description": "List repository files. Hidden build and dependency directories are excluded.",
                "parameters": {
                    "type": "object",
                    "properties": {"limit": {"type": "integer", "description": "Maximum results, 1 to 200."}},
                    "additionalProperties": false
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "read_file",
                "description": "Read a UTF-8 file inside the repository. Paths must be relative to the project root.",
                "parameters": {
                    "type": "object",
                    "properties": {"path": {"type": "string"}},
                    "required": ["path"],
                    "additionalProperties": false
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "search_code",
                "description": "Search repository text for a literal query and return matching file and line numbers.",
                "parameters": {
                    "type": "object",
                    "properties": {"query": {"type": "string"}},
                    "required": ["query"],
                    "additionalProperties": false
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "propose_patch",
                "description": "Stage a minimal exact-text replacement in one existing file. The old_text anchor must match exactly once; ambiguous or stale anchors are rejected. This never writes to disk.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string"},
                        "old_text": {"type": "string"},
                        "new_text": {"type": "string"},
                        "reason": {"type": "string"}
                    },
                    "required": ["path", "old_text", "new_text", "reason"],
                    "additionalProperties": false
                }
            }
        }),
        json!({
            "type": "function",
            "function": {
                "name": "propose_edit",
                "description": "Stage a complete replacement for one UTF-8 file. This never writes to disk; the user reviews and accepts staged edits.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "path": {"type": "string"},
                        "content": {"type": "string"},
                        "reason": {"type": "string"}
                    },
                    "required": ["path", "content", "reason"],
                    "additionalProperties": false
                }
            }
        }),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_contracts_are_named_and_have_parameters() {
        let tools = tool_definitions();
        assert_eq!(tools.len(), 5);
        assert!(tools.iter().all(|tool| tool["function"]["parameters"].is_object()));
    }

    #[test]
    fn model_tools_cannot_execute_validation_commands() {
        let names: Vec<&str> = tool_definitions()
            .iter()
            .filter_map(|tool| tool["function"]["name"].as_str())
            .collect();
        assert!(!names.contains(&"run_validation"));
    }

    #[test]
    fn missing_required_string_is_reported() {
        let result = required_string(&json!({}), "path");
        assert!(result.is_err());
    }

    #[test]
    fn proposed_change_type_is_sendable() {
        fn assert_send<T: Send>() {}
        assert_send::<workspace::ProposedChange>();
    }
}
