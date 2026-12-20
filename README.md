# ImprovingSmallerModelsCoding (ISMC)

A native Rust coding harness built to make smaller hosted models more effective at real software engineering. The first inference provider is NVIDIA's hosted OpenAI-compatible API. The interface is a keyboard-first terminal UI built with Ratatui.

> **Current stage: first implementation baseline.** The application, provider, workspace tools, staged-edit flow and Rust validation loop are scaffolded. Passing CI and a live NVIDIA model smoke test are still required before calling this release usable.

## First-version priorities

1. A responsive native TUI with a live conversation, activity feed, repository panel and proposed-diff panel.
2. Streaming NVIDIA Chat Completions with OpenAI-style tool-call accumulation.
3. Repository listing, bounded UTF-8 reads and literal code search.
4. Small, exact-text patch proposals when a source anchor is unique, with whole-file fallback for new files or larger changes. All proposals are staged, diffed and never written until the user runs `/accept`.
5. After accepted changes, run fixed Rust formatting, compile and test commands. On failure, allow at most two repair turns; every repair patch requires a new user approval.

The model does not own filesystem permissions, validation, retry budgets or completion state.

## Requirements

- Rust 1.88 or newer (required by the Ratatui 0.30 line).
- rustfmt and clippy components.
- A terminal with Unicode support.
- An NVIDIA API key for hosted inference.

## Build and run

~~~sh
git clone https://github.com/hasnocool/ImprovingSmallerModelsCoding.git
cd ImprovingSmallerModelsCoding

rustup update stable
rustup component add rustfmt clippy

export NVIDIA_API_KEY="nvapi-..."
export NVIDIA_MODEL="minimaxai/minimax-m3.1-flash"

cargo run -- .
~~~

The executable accepts an optional workspace path:

~~~sh
cargo run -- /path/to/project
~~~

The key is read from the environment only. Do not commit it or place it in configuration files.

## NVIDIA model selection

The initial default preset is `minimaxai/minimax-m3.1-flash`. Use `/models` inside ISMC to view the curated catalog candidates and `/model provider/model-id` to select another.

The NVIDIA model catalog marked the following as Free Endpoint when checked on 2026-12-19:

- `minimaxai/minimax-m3.1-flash`
- `nvidia/nemotron-3.5-super-vl-120b-a12b`
- `poolside/laguna-xs-2.1`

Catalog labels, rate limits, account availability and tool-call compatibility can change. Verify the live model listing and terms before relying on a particular endpoint. Free hosted access is intended for development/testing subject to NVIDIA's current policies; do not assume production rights or unlimited quota.

Provider details: [docs/NVIDIA_PROVIDER.md](docs/NVIDIA_PROVIDER.md).

## TUI commands

| Command | Description |
|---|---|
| `/help` | Show commands |
| `/models` | Show curated NVIDIA model presets |
| `/model [id]` | Show or change the active model |
| `/status` | Show workspace/provider/staged status |
| `/diff` | List staged proposals |
| `/accept` | Apply staged edits and run Rust validation |
| `/reject` | Discard staged proposals |
| `/check` | Run formatting, check and tests without editing |
| `/clear` | Clear visible conversation |
| `/quit` | Exit |

Press Enter to send, Esc to clear the composer, Left/Right or Home/End to move the input cursor, Backspace/Delete to edit, Ctrl+A/Ctrl+E to jump, Ctrl+U to clear the prompt, Up/Down to scroll the chat, and Ctrl+C to quit.

## Safety boundaries

- No arbitrary shell tool is exposed to the model.
- Reads are repository-relative and size-limited.
- Absolute paths, traversal and symlink targets are rejected.
- Proposed edits capture original content; stale changes are refused.
- Writes are applied through same-directory temporary files and rename; failures trigger best-effort rollback.
- Every edit requires `/accept`.
- Cargo validation can execute project build scripts and tests; only validate workspaces you trust. Common provider/source-control token environment variables are removed from Cargo subprocesses, but execution is not sandboxed.
- Validation is limited to fixed Cargo commands with per-command timeouts.
- A non-Rust workspace is reported as **validation skipped**, not verified.
- API keys are not persisted or intentionally logged.
- Automatic repairs are bounded to two model turns and each repair must be accepted separately.

See [AGENTS.md](AGENTS.md), [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md), [docs/TUI_DESIGN.md](docs/TUI_DESIGN.md), [docs/SMALL_MODEL_ENGINEERING.md](docs/SMALL_MODEL_ENGINEERING.md), [docs/TESTING.md](docs/TESTING.md), [docs/ROADMAP.md](docs/ROADMAP.md) and [TODO.md](TODO.md).

## Quality gates

~~~sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo check --all-targets
cargo test --all-targets
cargo build --release
~~~

GitHub Actions runs the same quality gates on pushes and pull requests.

## License

MIT. See [LICENSE](LICENSE).
