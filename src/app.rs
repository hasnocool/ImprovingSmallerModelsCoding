// src/app.rs
use crate::{nvidia::NvidiaClient, workspace::ProposedChange};
use crossterm::event::Event as TerminalEvent;
use serde_json::{json, Value};
use std::{collections::VecDeque, path::PathBuf};
use tokio::sync::mpsc::UnboundedSender;

#[derive(Debug)]
pub enum UiEvent {
    Terminal(TerminalEvent),
    Token(String),
    Activity(String),
    ProposedEdit(ProposedChange),
    TurnFinished {
        messages: Vec<Value>,
        error: Option<String>,
    },
    ValidationFinished {
        report: crate::validation::ValidationReport,
        apply_error: Option<String>,
        changes_applied: bool,
        auto_repair: bool,
    },
}

pub struct App {
    pub root: PathBuf,
    pub model: String,
    pub client: NvidiaClient,
    pub messages: Vec<Value>,
    pub chat: VecDeque<String>,
    pub activity: VecDeque<String>,
    pub staged_changes: Vec<ProposedChange>,
    pub input: String,
    pub input_cursor: usize,
    pub status: String,
    pub busy: bool,
    pub should_quit: bool,
    pub repair_rounds: u8,
    pub scroll: u16,
}

impl App {
    pub async fn new(root: PathBuf) -> anyhow::Result<Self> {
        let client = NvidiaClient::from_env()?;
        let model = std::env::var("NVIDIA_MODEL")
            .unwrap_or_else(|_| "minimaxai/minimax-m3.1-flash".to_owned());
        let context = crate::workspace::repository_context(&root, 60).await?;
        let system_prompt = format!(
            "You are ISMC, a careful software-engineering agent designed to work well with \
             smaller models. The project root is: {}.\n\n\
             WORKING RULES:\n\
             1. Inspect relevant files before proposing changes. Use list_files, read_file, \
             and search_code instead of guessing.\n\
             2. Make the smallest change that satisfies the request. Preserve existing behavior \
             and public interfaces unless explicitly asked otherwise.\n\
             3. Never claim code was compiled or tested unless the supervisor reports passing validation.\n\
             4. Prefer propose_patch with exact source snippets for minimal edits. Use propose_edit \
             for new files or necessary full-file replacements. Both stage reviewable changes and \
             never write to disk. Never invent a successful write.\n\
             5. Do not ask the user to paste files that the tools can read.\n\
             6. Validation is supervisor-owned and is run only after the user explicitly invokes \
             /check or approves edits. No shell or validation tool is available to you.\n\
             7. For failures, explain the observed diagnostic, not a guessed cause.\n\
             Keep plans concise. Prefer concrete findings and bounded tool use.\n\n\
             REPOSITORY SNAPSHOT:\n{}",
            root.display(),
            context
        );
        let mut app = Self {
            root,
            model,
            client,
            messages: vec![json!({"role": "system", "content": system_prompt})],
            chat: VecDeque::new(),
            activity: VecDeque::new(),
            staged_changes: Vec::new(),
            input: String::new(),
            input_cursor: 0,
            status: "Ready · NVIDIA API key not checked".to_owned(),
            busy: false,
            should_quit: false,
            repair_rounds: 0,
            scroll: 0,
        };
        app.add_chat("ISMC · small-model coding harness".to_owned());
        app.add_chat(format!("Workspace: {}", app.root.display()));
        app.add_chat("Describe a coding task to begin. Model changes are staged for review; use /accept to apply them or /reject to discard them.".to_owned());
        app.add_activity(if app.client.is_configured() {
            "NVIDIA_API_KEY detected; provider is ready to try."
        } else {
            "Set NVIDIA_API_KEY before sending a prompt."
        });
        app.add_activity("Use /help to see commands. Changes are staged until /accept.");
        Ok(app)
    }

    pub fn add_activity(&mut self, message: impl Into<String>) {
        self.activity.push_back(message.into());
        while self.activity.len() > 80 {
            self.activity.pop_front();
        }
    }

    pub fn add_chat(&mut self, message: impl Into<String>) {
        self.chat.push_back(message.into());
        while self.chat.len() > 300 {
            self.chat.pop_front();
        }
        self.scroll = 0;
    }

    pub fn start_agent(&mut self, prompt: String, tx: UnboundedSender<UiEvent>) {
        if self.busy {
            self.add_activity("A model turn is already running.");
            return;
        }
        if !self.client.is_configured() {
            self.status = "Missing NVIDIA_API_KEY".to_owned();
            self.add_activity("Export NVIDIA_API_KEY, then restart ISMC.");
            return;
        }

        self.busy = true;
        self.status = format!("Thinking · {}", self.model);
        self.add_chat(format!("You: {prompt}"));
        self.add_chat("Assistant:".to_owned());

        let messages = self.messages.clone();
        let root = self.root.clone();
        let model = self.model.clone();
        let client = self.client.clone();
        tokio::spawn(async move {
            let mut worker = tokio::spawn(crate::agent::run_turn(
                messages,
                &prompt,
                &root,
                &client,
                &model,
                tx.clone(),
            ));

            let result = match tokio::time::timeout(
                std::time::Duration::from_secs(600),
                &mut worker,
            )
            .await
            {
                Ok(Ok(result)) => result,
                Ok(Err(join_error)) => Err(anyhow::anyhow!(
                    "agent worker terminated unexpectedly: {join_error}"
                )),
                Err(_) => {
                    worker.abort();
                    let _ = worker.await;
                    Err(anyhow::anyhow!(
                        "agent turn exceeded the 600-second supervisor deadline; worker aborted"
                    ))
                }
            };

            let event = match result {
                Ok(messages) => UiEvent::TurnFinished { messages, error: None },
                Err(error) => UiEvent::TurnFinished {
                    messages: Vec::new(),
                    error: Some(format!("{error:#}")),
                },
            };
            let _ = tx.send(event);
        });
    }
}
