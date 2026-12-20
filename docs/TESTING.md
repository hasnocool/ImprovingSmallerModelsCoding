# Testing and acceptance

## Local prerequisites

- Current stable Rust toolchain.
- rustfmt and clippy components.
- A terminal with Unicode support.
- NVIDIA API key for hosted provider integration tests.

## Deterministic gates

~~~sh
cargo fmt --all -- --check
cargo clippy --all-targets --all-features -- -D warnings
cargo check --all-targets
cargo test --all-targets
~~~

CI runs formatting, Clippy, tests and a release build.

## First-release acceptance matrix

| Area | Acceptance evidence |
|---|---|
| TUI launch | Starts in a real terminal; restores terminal mode on exit |
| Responsiveness | Terminal input and redraw continue while HTTP streaming is active |
| Provider | Sends a Chat Completions request and displays incremental SSE tokens |
| Tool calls | Reassembles split tool-call name, ID and JSON argument fragments; oversized SSE lines are rejected |
| Context | Trims old complete conversation exchanges while retaining the system message and latest exchange |
| Event flow | Bounded UI queue applies streaming backpressure without dropping token text |
| Repository | Lists files, reads bounded line-numbered UTF-8 windows with continuation offsets, and searches clipped text within a fixed response budget |
| Path safety | Rejects absolute paths, traversal and symlink targets |
| Staging | Exact-anchor patches and full-file proposals leave the working tree unchanged until acceptance; ambiguous anchors are rejected |
| Stale writes | Refuses application when a file changed after staging |
| Approval | Only /accept applies staged content; /reject leaves files untouched |
| Validation | Runs fixed formatter/check/test commands with 180-second per-command bounds |
| Repair | Failed validation may initiate at most two model repair turns; each patch requires approval |
| Secrets | API key is sourced from environment and excluded from logs and repository files |
| Failure reporting | Provider/validation errors remain visible and are not represented as success |

## Manual provider smoke test

~~~sh
export NVIDIA_API_KEY="nvapi-..."
cargo run -- .
~~~

Then enter a small read-only task such as: List the top-level modules and explain the current architecture. Do not propose edits.

Test /models, /model <id>, /status, /help and /quit.

## Executing validation on a workspace

Cargo validation can compile and execute repository-controlled build scripts, procedural macros and tests. Run it only in workspaces you trust. ISMC removes common API-token environment variables from Cargo child processes, but this is not a sandbox and does not prevent filesystem access or access to credentials stored elsewhere on the machine.

## Current validation status

Do not treat GitHub source creation as proof that the crate compiles. The implementation must pass the CI workflow. Record the exact workflow URL and result in the completion report after CI has run.
