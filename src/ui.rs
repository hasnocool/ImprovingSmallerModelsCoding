// src/ui.rs
use crate::{
    app::{App, UiEvent},
    validation::{self, ValidationReport},
    workspace::{self, ProposedChange},
};
use anyhow::Result;
use crossterm::{
    event::{self, Event as TerminalEvent, KeyCode, KeyEventKind, KeyModifiers},
    execute,
    terminal::{EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode},
};
use ratatui::{
    backend::CrosstermBackend,
    layout::{Constraint, Direction, Layout},
    style::{Color, Modifier, Style},
    text::{Line, Span, Text},
    widgets::{Block, Borders, Paragraph, Wrap},
    Terminal,
};
use similar::TextDiff;
use unicode_width::UnicodeWidthStr;
use std::{
    io,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};
use tokio::sync::mpsc::{self, Sender};

struct TerminalGuard;

struct InputPollGuard(Arc<AtomicBool>);

impl Drop for InputPollGuard {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(io::stdout(), LeaveAlternateScreen);
    }
}

pub async fn run(mut app: App) -> Result<()> {
    enable_raw_mode()?;
    let _guard = TerminalGuard;
    execute!(io::stdout(), EnterAlternateScreen)?;
    let backend = CrosstermBackend::new(io::stdout());
    let mut terminal = Terminal::new(backend)?;
    let (tx, mut rx) = mpsc::channel::<UiEvent>(256);

    let stop_input = Arc::new(AtomicBool::new(false));
    let _input_guard = InputPollGuard(stop_input.clone());
    let input_stop = stop_input.clone();
    let input_tx = tx.clone();
    let input_task = tokio::task::spawn_blocking(move || {
        while !input_stop.load(Ordering::Acquire) {
            match event::poll(Duration::from_millis(80)) {
                Ok(true) => match event::read() {
                    Ok(event) => {
                        if input_tx.blocking_send(UiEvent::Terminal(event)).is_err() {
                            break;
                        }
                    }
                    Err(error) => {
                        let _ = input_tx.blocking_send(UiEvent::Activity(format!("Terminal input error: {error}")));
                        break;
                    }
                },
                Ok(false) => {}
                Err(error) => {
                    let _ = input_tx.blocking_send(UiEvent::Activity(format!("Terminal poll error: {error}")));
                    break;
                }
            }
        }
    });

    while !app.should_quit {
        terminal.draw(|frame| draw(frame, &app))?;
        let Some(event) = rx.recv().await else { break };
        match event {
            UiEvent::Terminal(event) => handle_terminal_event(event, &mut app, &tx)?,
            UiEvent::Token(token) => {
                if let Some(last) = app.chat.back_mut() {
                    if last.starts_with("Assistant:") {
                        last.push_str(&token);
                    } else {
                        app.chat.push_back(format!("Assistant: {token}"));
                    }
                } else {
                    app.chat.push_back(format!("Assistant: {token}"));
                }
            }
            UiEvent::Activity(message) => app.add_activity(message),
            UiEvent::ProposedEdit(change) => {
                add_or_replace_change(&mut app.staged_changes, change.clone());
                app.add_activity(format!("Staged · {} · review required", change.path));
                app.status = format!("{} staged file(s) · use /diff and /accept", app.staged_changes.len());
            }
            UiEvent::TurnFinished { messages, error } => {
                app.busy = false;
                match error {
                    Some(error) => {
                        app.status = "Model turn failed".to_owned();
                        app.add_activity(format!("Model error: {error}"));
                        app.add_chat(format!("System: {error}"));
                    }
                    None => {
                        app.messages = messages;
                        app.status = if app.staged_changes.is_empty() {
                            "Ready".to_owned()
                        } else {
                            format!("{} staged file(s) · review before /accept", app.staged_changes.len())
                        };
                    }
                }
            }
            UiEvent::ValidationFinished { report, apply_error, changes_applied, auto_repair } => {
                handle_validation(report, apply_error, changes_applied, auto_repair, &mut app, &tx);
            }
        }
    }

    stop_input.store(true, Ordering::Release);
    let _ = input_task.await;
    Ok(())
}

fn handle_terminal_event(event: TerminalEvent, app: &mut App, tx: &Sender<UiEvent>) -> Result<()> {
    if let TerminalEvent::Key(key) = event {
        if key.kind != KeyEventKind::Press {
            return Ok(());
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            app.should_quit = true;
            return Ok(());
        }
        match key.code {
            KeyCode::Enter => {
                let input = app.input.trim().to_owned();
                app.input.clear();
                app.input_cursor = 0;
                if input.is_empty() {
                    return Ok(());
                }
                if input.starts_with('/') {
                    handle_command(&input, app, tx)?;
                } else {
                    app.repair_rounds = 0;
                    app.start_agent(input, tx.clone());
                }
            }
            KeyCode::Char('a') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                app.input_cursor = 0;
            }
            KeyCode::Char('e') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                app.input_cursor = app.input.len();
            }
            KeyCode::Char('u') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                app.input.clear();
                app.input_cursor = 0;
            }
            KeyCode::Char(character) => {
                insert_prompt_character(&mut app.input, &mut app.input_cursor, character);
            }
            KeyCode::Backspace => {
                delete_prompt_character_before(&mut app.input, &mut app.input_cursor);
            }
            KeyCode::Delete => {
                delete_prompt_character_at(&mut app.input, app.input_cursor);
            }
            KeyCode::Left => move_prompt_cursor_left(&app.input, &mut app.input_cursor),
            KeyCode::Right => move_prompt_cursor_right(&app.input, &mut app.input_cursor),
            KeyCode::Home => app.input_cursor = 0,
            KeyCode::End => app.input_cursor = app.input.len(),
            KeyCode::Esc => {
                app.input.clear();
                app.input_cursor = 0;
            }
            KeyCode::Up => app.scroll = app.scroll.saturating_add(2),
            KeyCode::Down => app.scroll = app.scroll.saturating_sub(2),
            _ => {}
        }
    }
    Ok(())
}

fn insert_prompt_character(input: &mut String, cursor: &mut usize, character: char) {
    let position = (*cursor).min(input.len());
    input.insert(position, character);
    *cursor = position + character.len_utf8();
}

fn delete_prompt_character_before(input: &mut String, cursor: &mut usize) {
    let position = (*cursor).min(input.len());
    if position == 0 {
        return;
    }
    let previous = input[..position]
        .char_indices()
        .next_back()
        .map(|(index, _)| index)
        .unwrap_or(0);
    input.replace_range(previous..position, "");
    *cursor = previous;
}

fn delete_prompt_character_at(input: &mut String, cursor: usize) {
    let position = cursor.min(input.len());
    if let Some((_, character)) = input[position..].char_indices().next() {
        input.replace_range(position..position + character.len_utf8(), "");
    }
}

fn move_prompt_cursor_left(input: &str, cursor: &mut usize) {
    let position = (*cursor).min(input.len());
    if position > 0 {
        *cursor = input[..position]
            .char_indices()
            .next_back()
            .map(|(index, _)| index)
            .unwrap_or(0);
    }
}

fn move_prompt_cursor_right(input: &str, cursor: &mut usize) {
    let position = (*cursor).min(input.len());
    if let Some((_, character)) = input[position..].char_indices().next() {
        *cursor = position + character.len_utf8();
    }
}

fn handle_command(command: &str, app: &mut App, tx: &UnboundedSender<UiEvent>) -> Result<()> {
    let mut parts = command.split_whitespace();
    match parts.next().unwrap_or_default() {
        "/quit" | "/exit" => app.should_quit = true,
        "/help" => {
            app.add_chat("Commands: /help · /models · /model [id] · /status · /diff · /accept · /reject · /check · /clear · /quit".to_owned());
        }
        "/model" => {
            if let Some(model) = parts.next() {
                app.model = model.to_owned();
                app.add_activity(format!("Model set to {model} for this session."));
            } else {
                app.add_chat(format!("Current model: {}", app.model));
                app.add_chat("Set with /model provider/model-id or NVIDIA_MODEL.".to_owned());
            }
        }
        "/models" => {
            app.add_chat("NVIDIA catalog candidates currently marked Free Endpoint:".to_owned());
            for (model, description) in crate::nvidia::KNOWN_FREE_ENDPOINT_MODELS {
                app.add_chat(format!("{model} — {description}"));
            }
            app.add_chat("Availability, entitlement and rate limits are account/model dependent; verify the NVIDIA catalog before relying on an endpoint.".to_owned());
        }
        "/status" => {
            app.add_chat(format!(
                "Workspace: {}\nModel: {}\nNVIDIA key: {}\nBusy: {}\nStaged changes: {}",
                app.root.display(), app.model,
                if app.client.is_configured() { "configured" } else { "missing" },
                app.busy, app.staged_changes.len()
            ));
        }
        "/diff" => {
            if app.staged_changes.is_empty() {
                app.add_chat("No staged changes.".to_owned());
            } else {
                for change in &app.staged_changes {
                    app.add_chat(format!("Staged: {} — {}", change.path, change.reason));
                }
            }
        }
        "/reject" => {
            let count = app.staged_changes.len();
            app.staged_changes.clear();
            app.status = "Staged changes rejected".to_owned();
            app.add_activity(format!("Rejected {count} staged change(s); working tree was not modified."));
        }
        "/accept" => {
            if app.busy {
                app.add_activity("Wait for the current model turn to finish.");
            } else if app.staged_changes.is_empty() {
                app.add_chat("There are no staged changes to accept.".to_owned());
            } else {
                let changes = app.staged_changes.clone();
                let root = app.root.clone();
                let sender = tx.clone();
                app.busy = true;
                app.status = "Applying approved edits and validating…".to_owned();
                tokio::spawn(async move {
                    let apply_error = workspace::apply_changes(&root, &changes).await.err().map(|error| format!("{error:#}"));
                    let report = if apply_error.is_none() {
                        validation::run_validation(&root).await
                    } else {
                        ValidationReport {
                            passed: false,
                            skipped: false,
                            summary: "Changes were not fully applied.".to_owned(),
                            output: String::new(),
                        }
                    };
                    let _ = sender.send(UiEvent::ValidationFinished {
                        report,
                        apply_error,
                        changes_applied: true,
                        auto_repair: true,
                    }).await;
                });
            }
        }
        "/check" => {
            if app.busy {
                app.add_activity("Wait for the current operation to finish.");
            } else {
                let root = app.root.clone();
                let sender = tx.clone();
                app.busy = true;
                app.status = "Running validation…".to_owned();
                tokio::spawn(async move {
                    let report = validation::run_validation(&root).await;
                    let _ = sender.send(UiEvent::ValidationFinished {
                        report,
                        apply_error: None,
                        changes_applied: false,
                        auto_repair: false,
                    }).await;
                });
            }
        }
        "/clear" => app.chat.clear(),
        other => app.add_chat(format!("Unknown command: {other}. Try /help.")),
    }
    Ok(())
}

fn handle_validation(
    report: ValidationReport,
    apply_error: Option<String>,
    changes_applied: bool,
    auto_repair: bool,
    app: &mut App,
    tx: &UnboundedSender<UiEvent>,
) {
    app.busy = false;
    if let Some(error) = apply_error {
        app.status = "Edit application failed".to_owned();
        app.add_activity(format!("Apply error: {error}"));
        app.add_chat(format!("System: edit application failed: {error}"));
        return;
    }

    if changes_applied {
        app.staged_changes.clear();
        app.add_activity("Approved changes were applied to the workspace.");
    }

    app.add_activity(report.summary.clone());
    if !report.output.trim().is_empty() {
        app.add_activity(format!("Validation output: {} characters", report.output.len()));
    }

    if report.passed {
        app.status = if report.skipped { "Edits applied · no Rust validator found".to_owned() } else { "Validation passed".to_owned() };
        app.repair_rounds = 0;
        app.add_chat(format!("System: {}", report.summary));
    } else {
        app.status = "Validation failed".to_owned();
        app.add_chat(format!("System: {}\n{}", report.summary, report.output.chars().take(5000).collect::<String>()));
        if auto_repair && app.repair_rounds < 2 {
            app.repair_rounds += 1;
            let prompt = format!(
                "The user approved the previous patch. Validation now fails. Repair only the demonstrated failures, inspect the relevant files, and stage a minimal follow-up proposal with propose_edit. Do not apply it. This is repair attempt {} of 2.\n\nDiagnostics:\n{}",
                app.repair_rounds,
                report.output.chars().take(16000).collect::<String>()
            );
            app.start_agent(prompt, tx.clone());
        } else if auto_repair {
            app.add_activity("Automatic repair budget exhausted; inspect diagnostics and decide next steps.");
        }
    }
}

fn add_or_replace_change(changes: &mut Vec<ProposedChange>, change: ProposedChange) {
    if let Some(existing) = changes.iter_mut().find(|item| item.path == change.path) {
        existing.content = change.content;
        existing.reason = change.reason;
    } else {
        changes.push(change);
    }
}

fn draw(frame: &mut ratatui::Frame<'_>, app: &App) {
    let area = frame.area();
    let narrow = area.width < 84;
    let desktop = area.width >= 120;
    let diff_height = if area.height >= 23 {
        7
    } else if area.height >= 16 {
        4
    } else {
        2
    };
    let composer_height = if area.height >= 16 { 3 } else { 1 };
    let main_min_height = if area.height >= 16 { 5 } else { 2 };

    let outer = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(1),
            Constraint::Min(main_min_height),
            Constraint::Length(diff_height),
            Constraint::Length(composer_height),
            Constraint::Length(1),
        ])
        .split(area);

    let project_name = app.root.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "/".to_owned());
    let key_state = if app.client.is_configured() {
        "NVIDIA KEY ✓"
    } else {
        "NVIDIA KEY MISSING"
    };
    let activity_state = if app.busy { "WORKING" } else { "READY" };
    let header = Line::from(vec![
        Span::styled(
            " ISMC ",
            Style::default().fg(Color::Black).bg(Color::Cyan).add_modifier(Modifier::BOLD),
        ),
        Span::styled(format!(" {project_name} "), Style::default().fg(Color::White)),
        Span::styled(format!("│ {} ", app.model), Style::default().fg(Color::Yellow)),
        Span::styled(
            format!("│ {key_state} "),
            Style::default().fg(if app.client.is_configured() { Color::Green } else { Color::Red }),
        ),
        Span::styled(
            format!("│ {activity_state} "),
            Style::default().fg(if app.busy { Color::Yellow } else { Color::Green }),
        ),
    ]);
    frame.render_widget(Paragraph::new(header), outer[0]);

    let column_constraints = if narrow {
        vec![Constraint::Percentage(100)]
    } else if desktop {
        vec![
            Constraint::Percentage(19),
            Constraint::Percentage(57),
            Constraint::Percentage(24),
        ]
    } else {
        vec![Constraint::Percentage(27), Constraint::Percentage(73)]
    };
    let columns = Layout::default()
        .direction(Direction::Horizontal)
        .constraints(column_constraints)
        .split(outer[1]);

    let agent_index = if narrow { 0 } else { 1 };

    if !narrow {
        let mut project_lines = vec![
            Line::from(Span::styled(
                "WORKSPACE",
                Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD),
            )),
            Line::from(""),
            Line::from("Repository"),
            Line::from(project_name),
            Line::from(""),
            Line::from("Staged proposals"),
            Line::from(format!("{} file(s)", app.staged_changes.len())),
            Line::from(""),
            Line::from("Actions"),
            Line::from("/accept"),
            Line::from("/reject"),
            Line::from("/check"),
        ];
        if !desktop {
            project_lines.push(Line::from(""));
            project_lines.push(Line::from(Span::styled(
                "RECENT ACTIVITY",
                Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD),
            )));
            project_lines.extend(
                app.activity.iter().rev().take(5).rev()
                    .map(|message| Line::from(message.as_str())),
            );
        }
        let project = Paragraph::new(Text::from(project_lines))
            .block(Block::default().borders(Borders::ALL).title(" Project "))
            .wrap(Wrap { trim: true });
        frame.render_widget(project, columns[0]);
    }

    let chat_lines: Vec<Line<'_>> = app.chat.iter()
        .map(|message| Line::from(message.as_str()))
        .collect();
    let chat = Paragraph::new(Text::from(chat_lines))
        .block(Block::default().borders(Borders::ALL).title(" Agent "))
        .wrap(Wrap { trim: false })
        .scroll((app.scroll, 0));
    frame.render_widget(chat, columns[agent_index]);

    if desktop {
        let activity_lines: Vec<Line<'_>> = app.activity.iter().rev().take(30).rev()
            .map(|message| Line::from(message.as_str()))
            .collect();
        let activity = Paragraph::new(Text::from(activity_lines))
            .block(Block::default().borders(Borders::ALL).title(" Activity "))
            .wrap(Wrap { trim: true });
        frame.render_widget(activity, columns[2]);
    }

    let diff_text = staged_diff(&app.staged_changes);
    let diff = Paragraph::new(diff_text)
        .block(Block::default().borders(Borders::ALL).title(
            if app.staged_changes.is_empty() {
                " Proposed diff · none "
            } else {
                " Proposed diff · not applied "
            },
        ))
        .wrap(Wrap { trim: false });
    frame.render_widget(diff, outer[2]);

    let composer_title = if area.height >= 16 {
        " Prompt · Enter to send · Esc to clear · Ctrl+C to quit "
    } else {
        " Prompt "
    };
    let available_width = outer[3].width.saturating_sub(2).max(1) as usize;
    let cursor_column = UnicodeWidthStr::width(&app.input[..app.input_cursor.min(app.input.len())]);
    let horizontal_offset = cursor_column.saturating_sub(available_width.saturating_sub(1));
    let composer = Paragraph::new(app.input.as_str())
        .style(Style::default().fg(Color::White))
        .scroll((0, horizontal_offset.min(u16::MAX as usize) as u16))
        .block(Block::default().borders(Borders::ALL).title(composer_title));
    frame.render_widget(composer, outer[3]);
    if outer[3].height >= 3 {
        let cursor_x = outer[3].x
            .saturating_add(1)
            .saturating_add(cursor_column.saturating_sub(horizontal_offset).min(available_width - 1) as u16);
        let cursor_y = outer[3].y.saturating_add(1);
        frame.set_cursor_position((cursor_x, cursor_y));
    }

    let footer = Paragraph::new(Line::from(vec![
        Span::styled(
            " /help ",
            Style::default().fg(Color::Black).bg(Color::Cyan),
        ),
        Span::raw(" /models /model /status /diff /accept /reject /check /quit "),
        Span::styled(format!(" {}", app.status), Style::default().fg(Color::Yellow)),
    ]));
    frame.render_widget(footer, outer[4]);
}

fn staged_diff(changes: &[ProposedChange]) -> Text<'static> {
    if changes.is_empty() {
        return Text::from(
            "No pending edits. Model proposals are staged for review and do not touch the working tree.",
        );
    }
    let mut lines = Vec::new();
    for change in changes {
        lines.push(Line::from(Span::styled(
            format!("--- {} · {}", change.path, change.reason),
            Style::default().fg(Color::Cyan).add_modifier(Modifier::BOLD),
        )));
        let old = change.original.as_deref().unwrap_or("");
        let diff = TextDiff::from_lines(old, &change.content)
            .unified_diff()
            .context_radius(2)
            .to_string();
        for line in diff.lines().take(80) {
            let style = if line.starts_with('+') {
                Style::default().fg(Color::Green)
            } else if line.starts_with('-') {
                Style::default().fg(Color::Red)
            } else {
                Style::default().fg(Color::Gray)
            };
            lines.push(Line::from(Span::styled(line.to_owned(), style)));
        }
    }
    Text::from(lines)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prompt_editing_preserves_utf8_boundaries() {
        let mut input = "a🦀b".to_owned();
        let mut cursor = "a🦀".len();

        delete_prompt_character_before(&mut input, &mut cursor);
        assert_eq!(input, "ab");
        assert_eq!(cursor, 1);

        insert_prompt_character(&mut input, &mut cursor, 'λ');
        assert_eq!(input, "aλb");
        assert_eq!(cursor, 3);

        move_prompt_cursor_left(&input, &mut cursor);
        assert_eq!(cursor, 1);
        delete_prompt_character_at(&mut input, cursor);
        assert_eq!(input, "ab");
        assert_eq!(cursor, 1);
    }

    #[test]
    fn prompt_cursor_handles_empty_and_end_positions() {
        let mut input = String::new();
        let mut cursor = 0;
        move_prompt_cursor_left(&input, &mut cursor);
        delete_prompt_character_before(&mut input, &mut cursor);
        delete_prompt_character_at(&mut input, cursor);
        assert_eq!(input, "");

        input.push_str("abc");
        cursor = 0;
        move_prompt_cursor_right(&input, &mut cursor);
        assert_eq!(cursor, 1);
        move_prompt_cursor_right(&input, &mut cursor);
        assert_eq!(cursor, 2);
    }
}

