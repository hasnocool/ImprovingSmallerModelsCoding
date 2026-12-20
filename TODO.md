# TODO — source of truth

## Immediate blockers

- [ ] Run the GitHub CI workflow and fix every compiler, formatter, Clippy and test failure.
- [ ] Inspect the rendered TUI in a real terminal and correct layout/resize issues.
- [ ] Verify the default NVIDIA model identifier against the current account's endpoint.
- [ ] Test tool-call streaming against at least one currently available NVIDIA Free Endpoint model.

## First-version quality

- [ ] Add mock-server integration tests for split SSE events and HTTP error responses.
- [ ] Verify cancellation of in-flight provider streams when the app exits.
- [ ] Add API-key redaction tests.
- [ ] Add a test proving no file is written before /accept for both patch and full-file proposals.
- [ ] Add an apply-failure rollback test for a multi-file proposal.
- [ ] Clarify status output when Rust validation is skipped for a non-Rust workspace.
- [ ] Ensure repair context includes exact changed files and validation logs.

## Later milestones

See docs/ROADMAP.md. Do not implement multi-agent execution before worktree isolation, durable checkpoints and supervisor-owned process cleanup exist.
