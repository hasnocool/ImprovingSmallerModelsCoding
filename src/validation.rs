// src/validation.rs
use std::{path::Path, time::Duration};
use tokio::{process::Command, time::timeout};

#[derive(Debug, Clone)]
pub struct ValidationReport {
    pub passed: bool,
    pub skipped: bool,
    pub summary: String,
    pub output: String,
}

pub async fn run_validation(root: &Path) -> ValidationReport {
    if !root.join("Cargo.toml").is_file() {
        return ValidationReport {
            passed: true,
            skipped: true,
            summary: "Rust validation skipped: no Cargo.toml exists at the workspace root.".to_owned(),
            output: "No Rust commands were run. Add a language-specific validation adapter before treating this repository as verified.".to_owned(),
        };
    }

    let commands: [(&str, &[&str]); 3] = [
        ("format", &["fmt", "--all", "--", "--check"]),
        ("check", &["check", "--all-targets"]),
        ("tests", &["test", "--all-targets"]),
    ];
    let mut all_passed = true;
    let mut output = String::new();

    for (label, arguments) in commands {
        let mut command = Command::new("cargo");
        command.args(arguments)
            .current_dir(root)
            .kill_on_drop(true)
            .env("CARGO_TERM_COLOR", "never")
            // Project build scripts and tests must not inherit the model-provider secret.
            .env_remove("NVIDIA_API_KEY")
            .env_remove("OPENAI_API_KEY")
            .env_remove("ANTHROPIC_API_KEY")
            .env_remove("GITHUB_TOKEN")
            .env_remove("GH_TOKEN")
            .env_remove("GITLAB_TOKEN");

        let result = timeout(Duration::from_secs(180), command.output()).await;
        match result {
            Ok(Ok(result)) => {
                let success = result.status.success();
                all_passed &= success;
                output.push_str(&format!("\n===== {label}: {} =====\n", if success { "PASS" } else { "FAIL" }));
                output.push_str(&String::from_utf8_lossy(&result.stdout));
                output.push_str(&String::from_utf8_lossy(&result.stderr));
            }
            Ok(Err(error)) => {
                all_passed = false;
                output.push_str(&format!("\n===== {label}: EXECUTION ERROR =====\n{error}\n"));
            }
            Err(_) => {
                all_passed = false;
                output.push_str(&format!("\n===== {label}: TIMEOUT after 180 seconds =====\n"));
            }
        }
    }

    if output.len() > 24_000 {
        let mut start = output.len() - 24_000;
        while !output.is_char_boundary(start) {
            start += 1;
        }
        let tail = output.split_off(start);
        output = format!("[Earlier validation output truncated]\n{tail}");
    }

    ValidationReport {
        passed: all_passed,
        skipped: false,
        summary: if all_passed {
            "All Rust validation gates passed: formatting, cargo check, and cargo test.".to_owned()
        } else {
            "One or more Rust validation gates failed. Diagnostics are available for a bounded repair turn.".to_owned()
        },
        output,
    }
}
