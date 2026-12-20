# Architecture

## Product goal

ImprovingSmallerModelsCoding (ISMC) is a Rust terminal coding harness. The first release deliberately focuses on five workflows:

1. A responsive native TUI.
2. NVIDIA hosted inference using the OpenAI-compatible Chat Completions API.
3. Repository listing, bounded file reads, literal search and a compact initial repository snapshot.
4. Model-proposed exact-anchor patches and whole-file fallbacks staged for human review.
5. Fixed Rust formatting/check/test gates with a bounded, reviewable repair cycle.

The model is not the authority for filesystem writes or completion. It proposes actions; deterministic application code enforces them.

## Runtime boundaries

### TUI (ui.rs)

Owns rendering, keyboard input and user approvals. The terminal event poll runs on a dedicated blocking task; drawing and state updates stay in the async application task. Model tokens, tool activity, staged changes and validation results arrive over a bounded 256-event Tokio channel. Streaming token delivery awaits channel capacity, applying backpressure instead of allowing an unbounded UI event backlog. The NVIDIA SSE parser also rejects any event line larger than 1 MiB.

### Application state (app.rs)

Owns the active workspace, selected model, transcript, activity history, staged edits, busy state and repair budget. It launches agent turns without awaiting network work in the input handler.

### Provider (nvidia.rs)

Owns HTTP transport, bearer authentication, SSE parsing and OpenAI-style tool-call fragment accumulation. Default endpoint:

https://integrate.api.nvidia.com/v1/chat/completions

The base URL may be overridden with NVIDIA_BASE_URL for a compatible endpoint. API credentials are read only from NVIDIA_API_KEY.

### Agent (agent.rs)

Owns a concise engineering system prompt, typed tool definitions, a 64 KiB conversation-history budget that preserves complete user/assistant/tool exchanges, and a maximum of six tool rounds per turn. The model can inspect files, search text and stage proposed edits. Validation is supervisor-owned and runs only after explicit user action. No arbitrary shell or validation tool is exposed to the model.

### Workspace (workspace.rs)

Owns bounded file enumeration, line-window UTF-8 reads (32 KiB response / 160 lines), literal search with clipped lines and a 24 KiB response budget, path containment, sensitive-file exclusions, exact-text unique-anchor patch staging, whole-file fallback, stale-content detection and application rollback.

A proposal captures the original file contents. Before application the supervisor compares the current file to the captured original; if it changed, application is refused rather than overwriting newer work.

Each destination is written using a same-directory temporary file followed by rename. If an application step fails, already-applied files are rolled back in reverse order. This is best-effort process-level rollback, not a crash-proof multi-file filesystem transaction.

### Validation (validation.rs)

Runs only fixed commands with Tokio child processes:

- cargo fmt --all -- --check
- cargo check --all-targets
- cargo test --all-targets

Each process has a 180-second timeout and is killed on future drop. Non-Rust workspaces are explicitly reported as unvalidated; a skipped Rust adapter is not proof of correctness.

## Data flow

1. User enters a task.
2. Agent reads repository context and calls bounded tools.
3. A unique exact-text anchor patch or full-file fallback is emitted to application state but not written.
4. User inspects the proposed unified diff.
5. /accept triggers guarded application.
6. The fixed validation suite runs.
7. On failure, the transcript receives diagnostics and the model may stage a minimal repair. At most two automatic repair turns are initiated; every repair proposal requires another user approval.
8. The final state reports verified, failed, or skipped validation accurately.

## Deliberate first-release limitations

- One active model turn per TUI session.
- NVIDIA hosted API is the first provider.
- Model IDs are configurable; the curated free-endpoint list is informational and can become stale.
- Exact-text anchor patches and whole-file fallbacks are supported. Hashline/content-hash anchors and AST-aware edits remain future work.
- Validation is Rust-specific.
- No arbitrary command execution, remote shell, MCP, LSP, subagents or unattended multi-file writes.
- Transcript persistence and resumable sessions are future work.

These limitations are intentional safety and scope boundaries, not completed features.
