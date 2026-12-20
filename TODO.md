# TODO — source of truth

## Immediate blockers

- [ ] Run the GitHub CI workflow and fix every compiler, formatter, Clippy and test failure.
- [ ] Inspect the rendered TUI in a real terminal and correct layout/resize issues.
- [ ] Verify the default NVIDIA model identifier against the current account's endpoint.
- [ ] Test tool-call streaming against at least one currently available NVIDIA Free Endpoint model.

## First-version quality

- [ ] Add mock-server integration tests for split SSE events and HTTP error responses.
- [x] Add supervisor deadline/abort for an in-flight agent turn; provider stream future is cancelled when its worker is aborted.
- [ ] Add API-key redaction tests.
- [x] Add tests proving patch and full-file proposals do not write before /accept.
- [x] Add a multi-file stale-proposal rollback test.
- [x] Report skipped Rust validation distinctly; do not label non-Rust workspaces verified.
- [ ] Include a structured changed-file summary and bounded validation diagnostics in repair context.
- [ ] Add context ranking from symbol/call-graph results.
- [ ] Generate and commit Cargo.lock after the first successful local dependency resolution.

## Later milestones

See docs/ROADMAP.md. Do not implement multi-agent execution before worktree isolation, durable checkpoints and supervisor-owned process cleanup exist.
