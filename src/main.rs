// src/main.rs
mod agent;
mod app;
mod nvidia;
mod ui;
mod validation;
mod workspace;

use anyhow::Result;
use std::path::PathBuf;

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env()
                .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("warn")),
        )
        .with_writer(std::io::stderr)
        .init();

    let requested_root = std::env::args_os()
        .nth(1)
        .map(PathBuf::from)
        .unwrap_or(std::env::current_dir()?);
    let root = tokio::fs::canonicalize(&requested_root).await?;

    let app = app::App::new(root).await?;
    ui::run(app).await
}
