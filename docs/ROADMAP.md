# Roadmap

## M0 — Repository baseline

- [x] Establish project purpose and engineering guardrails.
- [x] Add a Rust binary crate and stable toolchain configuration.
- [x] Add a terminal-first Ratatui application.
- [x] Add NVIDIA-compatible streaming provider.
- [x] Add bounded repository tools and staged edit proposals.
- [x] Add fixed Rust validation and bounded repair flow.
- [ ] Obtain passing CI evidence and repair compile/lint failures.

## M1 — Reliability and provider hardening

- [ ] Add provider contract tests using a local mock SSE server.
- [ ] Add model-specific tool-call capability profiles.
- [ ] Add request cancellation propagation and explicit idle/overall deadlines.
- [ ] Add bounded 429/5xx retry policy honoring Retry-After; no account rotation.
- [ ] Add an explicit /models live catalog probe where NVIDIA exposes it safely.
- [ ] Redact secrets in every error and diagnostic path.

## M2 — Repository intelligence

- [ ] Add Tree-sitter language detection and AST indexing.
- [ ] Add symbol definitions/references and dependency graph.
- [ ] Add task-specific context compiler with per-file token/byte budgets.
- [ ] Add ignore-file support and binary/file-size inventories.
- [ ] Add changed-symbol impact analysis.

## M3 — Safer editing

- [ ] Upgrade exact-text unique-anchor patches to content-hash/hashline anchors and AST-aware edits.
- [ ] Add content-hash anchors and stale-anchor rejection.
- [ ] Add multi-file apply journal and crash recovery.
- [ ] Add explicit per-path permissions and protected-file policy.
- [ ] Add diff navigation, hunk accept/reject and undo.

## M4 — Verification intelligence

- [ ] Add language-specific validator adapters (Rust first, then Python/TypeScript/C++).
- [ ] Select targeted tests using changed symbols and dependency graph.
- [ ] Add independent reviewer role with structured P0-P3 findings.
- [ ] Add deterministic regression fixtures and a held-out coding benchmark.
- [ ] Track pass@1/pass@3, regression rate, human intervention, latency and resource usage.

## M5 — Multi-agent and durability

- [ ] Add SQLite session persistence and resumable sessions.
- [ ] Add isolated Git worktrees and task-level checkpoints.
- [ ] Add supervisor-owned worker lifecycle, cancellation, retries and orphan cleanup.
- [ ] Add specialized planner/debugger/reviewer roles.
- [ ] Add parallelism only after isolation and recovery gates pass.

## M6 — Local inference and extensibility

- [ ] Add OpenAI-compatible local endpoints (llama.cpp/Ollama/vLLM).
- [ ] Add model registry and endpoint capability discovery.
- [ ] Add LSP integration.
- [ ] Add plugin/tool extension contracts.
- [ ] Add optional editor/ACP transport.
