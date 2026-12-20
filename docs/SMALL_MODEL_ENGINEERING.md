# Small-model engineering strategy

The harness improves task success by reducing unnecessary reasoning work and increasing the quality of feedback. It does not assume that a smaller model has frontier-level reasoning.

## Current mechanisms

- Compact system prompt with explicit tool-use rules.
- Initial repository snapshot containing a bounded file list and key project docs.
- Exact file reads and literal search to ground implementation decisions.
- Small, structured tool surface with strict argument schemas.
- Whole-file staged proposals that prevent unreviewed model writes.
- Compiler, formatter and test diagnostics returned as concrete evidence.
- A maximum six tool rounds per turn.
- At most two repair turns after approved edits fail validation.

## Planned mechanisms

1. Language-aware repository indexing using Tree-sitter.
2. Symbol and dependency graphs.
3. Task-specific context compilation and token budgeting.
4. Model capability profiles for tool calling, code editing and reasoning.
5. Tool-call compatibility probes and model-specific prompting.
6. Hashline/anchor-based edits with stale-anchor rejection.
7. Test selection based on changed symbols and dependency impact.
8. Independent reviewer pass and structured findings.
9. Session memory that stores accepted facts, not unverified model claims.
10. Evaluation corpus built from real, reviewed repository tasks.

## Evaluation discipline

Compare candidate configurations with the same task snapshots, acceptance tests, tool budgets and maximum repair rounds. Keep held-out tasks out of prompt/fine-tuning material. Report pass@1, pass@3, regression rate, review acceptance, human intervention, latency and inference usage. Do not claim a harness improvement from anecdotal successful demos.
