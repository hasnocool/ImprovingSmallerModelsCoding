#!/usr/bin/env bash
# scripts/check.sh
set -Eeuo pipefail

ROOT_DIR="$(cd -- "$(dirname -- "$0")/.." && pwd)"
cd "$ROOT_DIR"

LOG_FILE="target/ismc/check.log"
if [[ -n "${ISM_CI_LOG:-}" ]]; then
    LOG_FILE="${ISM_CI_LOG:-}"
fi
mkdir -p "$(dirname -- "$LOG_FILE")"
: > "$LOG_FILE"

run_gate() {
    local name="$1"
    shift
    printf '\n===== %s =====\n' "$name" | tee -a "$LOG_FILE"

    if "$@" 2>&1 | tee -a "$LOG_FILE"; then
        printf 'PASS: %s\n' "$name" | tee -a "$LOG_FILE"
    else
        local status="${PIPESTATUS[0]}"
        printf 'FAIL: %s (exit %s)\n' "$name" "$status" | tee -a "$LOG_FILE"
        return "$status"
    fi
}

run_gate "format" cargo fmt --all -- --check
run_gate "clippy" cargo clippy --all-targets --all-features -- -D warnings
run_gate "check" cargo check --all-targets
run_gate "tests" cargo test --all-targets
run_gate "release build" cargo build --release

printf '\nAll quality gates passed. Log: %s\n' "$LOG_FILE" | tee -a "$LOG_FILE"
