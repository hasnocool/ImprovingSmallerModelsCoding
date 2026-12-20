# AGENTS.md — ImprovingSmallerModelsCoding

## Mission

Build a native, terminal-first Rust coding harness that makes smaller hosted models useful for real software engineering. NVIDIA's hosted API is the first provider; the runtime must remain provider-agnostic.

## Non-negotiable engineering rules

1. Preserve existing behavior by default. Do not delete, comment out, stub, or simplify functionality to make tests pass.
2. Make the smallest complete change that satisfies the task. Avoid unrelated refactors and generated-file churn.
3. Inspect the repository before changing it. Use existing modules, contracts, tests, and documentation instead of inventing parallel systems.
4. Never claim a feature, fix, test, benchmark, or runtime behavior is complete without recorded evidence.
5. Every source change must have a test or a documented reason why a deterministic test is not practical.
6. The model may propose changes; the application supervisor owns permissions, filesystem writes, validation, retries, and task completion.
7. Source edits must be reviewable before application. Never silently write a model-generated patch.
8. Do not expose API keys in logs, errors, session history, screenshots, or committed files. Secrets come from environment variables.
9. Async work must not block the TUI event loop. Use Tokio async I/O/processes; isolate blocking filesystem scans and terminal polling with spawn_blocking. Prefer bounded channels and explicit backpressure over unbounded event queues.
10. Every spawned task must have bounded work, cancellation/recovery behavior, and an observable result. Avoid detached process trees and unbounded retries.
11. Do not add arbitrary shell access to the model. Add a narrowly-scoped tool with explicit validation and permission rules instead.
12. Do not rotate accounts or credentials to evade NVIDIA rate limits, quotas, or access controls.

## Rust quality gates

Before reporting a Rust change complete, run:

- cargo fmt --all -- --check
- cargo clippy --all-targets --all-features -- -D warnings
- cargo check --all-targets
- cargo test --all-targets

For user-facing changes, also manually inspect the TUI in a real terminal. For filesystem changes, test traversal rejection, stale-write rejection, and failure rollback. For provider changes, test streaming fragments, tool-call accumulation, HTTP errors, cancellation, and secret redaction.

If a command cannot run in the current environment, report the exact blocker and do not mark the gate passed.

## Scope and architecture

- src/app.rs: application state and UI events.
- src/ui.rs: Ratatui rendering, keyboard handling and slash commands.
- src/nvidia.rs: NVIDIA OpenAI-compatible HTTP/SSE provider.
- src/agent.rs: bounded model/tool orchestration.
- src/workspace.rs: repository context, safe reads/search, staged proposals and guarded application.
- src/validation.rs: fixed, bounded Rust validation commands.
- Keep provider implementations separate from agent policies and TUI rendering.
- Add language-specific validation adapters rather than passing arbitrary shell commands to models.

## Documentation and repository hygiene

- Keep stable documentation under docs/.
- Update existing documents when behavior changes; do not create duplicate notes or dated documentation clutter.
- Keep TODO.md as the implementation source of truth.
- Record every new file's purpose in the relevant architecture or testing documentation.
- Do not create unrelated workspace files or directories.
- Add dependencies only when a concrete use case justifies them; prefer existing dependencies.

## Definition of done

A task is complete only when:
- The implementation exists and preserves unrelated behavior.
- Formatting, lint, build and relevant tests pass, or exact blockers are documented.
- User-visible behavior and security implications are documented.
- The diff is reviewed for scope and accidental changes.
- No orphan child processes or unbounded background tasks remain.
