# TUI design

## Layout

The initial TUI uses five horizontal regions:

1. Header: workspace, active model, NVIDIA key status and operation state.
2. Main area: project summary, conversation and recent activity.
3. Proposed diff: staged content with additions and deletions highlighted.
4. Composer: one-line prompt input.
5. Footer: commands and current status.

The interface is intentionally keyboard-first and does not require a browser or background server.

## Commands

| Command | Behavior |
|---|---|
| /help | Show available commands |
| /models | Show curated NVIDIA Free Endpoint candidates |
| /model [id] | Show or change the active model |
| /status | Show workspace, model, credential and staged-change status |
| /diff | List staged files and reasons |
| /accept | Apply staged edits and run Rust validation |
| /reject | Discard staged proposals without changing the working tree |
| /check | Run fixed Rust validation without editing |
| /clear | Clear visible chat history |
| /quit | Exit |

Ctrl+C exits the application. Esc clears the composer. Left/Right and Home/End move the input cursor; Backspace/Delete edit at the cursor; Ctrl+A and Ctrl+E jump to the beginning/end; Ctrl+U clears the prompt. Up/Down scroll the conversation.

## Interaction principles

- Streaming responses must not freeze keyboard input or redraw.
- Tool activity is visible independently of assistant prose.
- Proposed edits are clearly marked as not applied.
- The user must explicitly invoke /accept.
- Stale proposals are rejected if the underlying file changed.
- Validation failures are shown with bounded diagnostics.
- The application never displays a green verified state for skipped checks.
