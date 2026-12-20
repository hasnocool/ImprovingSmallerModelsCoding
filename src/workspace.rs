// src/workspace.rs
use anyhow::{Context, bail};
use serde::{Deserialize, Serialize};
use std::{
    path::{Component, Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};
use walkdir::WalkDir;

const MAX_READ_BYTES: u64 = 1024 * 1024;
const MAX_READ_RESPONSE_BYTES: usize = 32 * 1024;
const MAX_READ_LINES: usize = 160;
const MAX_SEARCH_RESPONSE_BYTES: usize = 24 * 1024;
const MAX_SEARCH_LINE_BYTES: usize = 500;
const MAX_EDIT_BYTES: usize = 256 * 1024;
const MAX_EDIT_ORIGINAL_BYTES: u64 = 1024 * 1024;
const MAX_SEARCH_FILES: usize = 10_000;
const MAX_SEARCH_BYTES: u64 = 64 * 1024 * 1024;
const IGNORED_DIRS: &[&str] = &[
    ".git", ".hg", ".svn", "target", "node_modules", ".venv", "venv",
    "dist", "build", ".next", ".turbo", ".cache", "vendor"
];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProposedChange {
    pub path: String,
    pub original: Option<String>,
    pub content: String,
    pub reason: String,
}

pub async fn repository_context(root: &Path, limit: usize) -> anyhow::Result<String> {
    let files = list_files(root, limit).await?;
    let mut summary = format!("Workspace files (first {}):\n{}", files.len(), files.join("\n"));
    for important in ["Cargo.toml", "README.md", "AGENTS.md"] {
        if let Ok(contents) = read_file(root, important).await {
            let excerpt: String = contents.chars().take(3500).collect();
            summary.push_str(&format!("\n\n--- {important} ---\n{excerpt}"));
        }
    }
    Ok(summary)
}

pub async fn list_files(root: &Path, limit: usize) -> anyhow::Result<Vec<String>> {
    let root = root.to_path_buf();
    tokio::task::spawn_blocking(move || {
        let mut files = Vec::new();
        let max_entries = limit.saturating_mul(100).clamp(200, 20_000);
        for entry in WalkDir::new(&root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|entry| {
                !entry.file_type().is_dir()
                    || !entry.file_name().to_str().is_some_and(|name| IGNORED_DIRS.contains(&name))
            })
            .take(max_entries)
        {
            let entry = entry?;
            if entry.file_type().is_file() {
                if let Ok(relative) = entry.path().strip_prefix(&root) {
                    files.push(relative.to_string_lossy().into_owned());
                }
            }
        }
        files.sort();
        files.truncate(limit);
        Ok::<_, anyhow::Error>(files)
    }).await?
}

pub async fn read_file(root: &Path, relative: &str) -> anyhow::Result<String> {
    read_file_range(root, relative, 1, MAX_READ_LINES).await
}

pub async fn read_file_range(
    root: &Path,
    relative: &str,
    start_line: usize,
    max_lines: usize,
) -> anyhow::Result<String> {
    let path = resolve_target(root, relative).await?;
    let metadata = tokio::fs::metadata(&path).await?;
    if metadata.len() > MAX_READ_BYTES {
        bail!("file is {} bytes; inspection limit is {} bytes", metadata.len(), MAX_READ_BYTES);
    }
    let contents = tokio::fs::read_to_string(path).await
        .with_context(|| format!("reading UTF-8 file {relative}"))?;
    let total_lines = contents.lines().count();
    let first_line = start_line.max(1);
    let line_limit = max_lines.clamp(1, MAX_READ_LINES);
    let mut output = format!(
        "File: {relative}\nLines {first_line} onward of {total_lines}; at most {line_limit} lines and {} output bytes.\n",
        MAX_READ_RESPONSE_BYTES
    );
    let mut last_line = first_line.saturating_sub(1);
    let mut was_truncated = false;

    for (index, line) in contents.lines().enumerate().skip(first_line.saturating_sub(1)).take(line_limit) {
        let line_number = index + 1;
        let prefix = format!("{line_number:>6}: ");
        let available = MAX_READ_RESPONSE_BYTES.saturating_sub(output.len());
        if available <= prefix.len() + 1 {
            was_truncated = true;
            break;
        }

        let text_budget = available - prefix.len() - 1;
        let (excerpt, truncated) = truncate_utf8(line, text_budget);
        output.push_str(&prefix);
        output.push_str(excerpt);
        if truncated {
            output.push_str(" …[line truncated]");
            was_truncated = true;
        }
        output.push('\n');
        last_line = line_number;
        if truncated || output.len() >= MAX_READ_RESPONSE_BYTES {
            was_truncated = true;
            break;
        }
    }

    if was_truncated || last_line < total_lines {
        output.push_str(&format!(
            "\nMore content available; request read_file with start_line={} to continue.",
            last_line.saturating_add(1).max(first_line)
        ));
    } else if last_line < first_line {
        output.push_str("\nNo lines exist at or after the requested start_line.");
    }
    Ok(output)
}

fn truncate_utf8(value: &str, max_bytes: usize) -> (&str, bool) {
    if value.len() <= max_bytes {
        return (value, false);
    }
    let mut end = max_bytes;
    while !value.is_char_boundary(end) {
        end -= 1;
    }
    (&value[..end], true)
}

pub async fn search_code(root: &Path, query: &str, limit: usize) -> anyhow::Result<Vec<String>> {
    if query.trim().is_empty() {
        bail!("search query cannot be empty");
    }
    let root = root.to_path_buf();
    let query = query.to_owned();
    tokio::task::spawn_blocking(move || {
        let mut matches = Vec::new();
        let mut scanned_files = 0usize;
        let mut scanned_bytes = 0u64;
        let mut response_bytes = 0usize;
        for entry in WalkDir::new(&root)
            .follow_links(false)
            .into_iter()
            .filter_entry(|entry| {
                !entry.file_type().is_dir()
                    || !entry.file_name().to_str().is_some_and(|name| IGNORED_DIRS.contains(&name))
            })
        {
            let entry = entry?;
            if !entry.file_type().is_file()
                || is_sensitive_path(entry.path().strip_prefix(&root).unwrap_or(entry.path()))
            {
                continue;
            }
            let file_size = entry.metadata()?.len();
            if file_size > 1024 * 1024 {
                continue;
            }
            scanned_files += 1;
            scanned_bytes = scanned_bytes.saturating_add(file_size);
            if scanned_files > MAX_SEARCH_FILES || scanned_bytes > MAX_SEARCH_BYTES {
                break;
            }
            let Ok(contents) = std::fs::read_to_string(entry.path()) else { continue };
            for (line_number, line) in contents.lines().enumerate() {
                if line.contains(query.as_str()) {
                    let relative = entry.path().strip_prefix(&root)
                        .unwrap_or(entry.path()).to_string_lossy();
                    let (excerpt, truncated) = truncate_utf8(line.trim(), MAX_SEARCH_LINE_BYTES);
                    let suffix = if truncated { " …[line truncated]" } else { "" };
                    let result = format!("{relative}:{}: {excerpt}{suffix}", line_number + 1);
                    let added_bytes = result.len() + 1;
                    if response_bytes.saturating_add(added_bytes) > MAX_SEARCH_RESPONSE_BYTES {
                        return Ok::<_, anyhow::Error>(matches);
                    }
                    response_bytes += added_bytes;
                    matches.push(result);
                    if matches.len() >= limit {
                        return Ok::<_, anyhow::Error>(matches);
                    }
                }
            }
        }
        Ok(matches)
    }).await?
}

pub async fn propose_edit(
    root: &Path,
    relative: &str,
    content: &str,
    reason: &str,
) -> anyhow::Result<ProposedChange> {
    if content.len() > MAX_EDIT_BYTES {
        bail!("proposed file exceeds the {} byte edit limit", MAX_EDIT_BYTES);
    }
    let path = resolve_target(root, relative).await?;
    let metadata = match tokio::fs::metadata(&path).await {
        Ok(metadata) => Some(metadata),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error.into()),
    };
    if metadata.as_ref().is_some_and(|value| value.len() > MAX_EDIT_ORIGINAL_BYTES) {
        bail!("original file exceeds the {} byte staging limit", MAX_EDIT_ORIGINAL_BYTES);
    }
    let original = match tokio::fs::read_to_string(&path).await {
        Ok(value) => Some(value),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
        Err(error) => return Err(error).with_context(|| format!("reading original file {relative}")),
    };
    Ok(ProposedChange {
        path: relative.to_owned(),
        original,
        content: content.to_owned(),
        reason: reason.to_owned(),
    })
}

pub async fn propose_patch(
    root: &Path,
    relative: &str,
    old_text: &str,
    new_text: &str,
    reason: &str,
) -> anyhow::Result<ProposedChange> {
    if old_text.is_empty() {
        bail!("patch anchor cannot be empty");
    }
    let path = resolve_target(root, relative).await?;
    let metadata = tokio::fs::metadata(&path).await
        .with_context(|| format!("reading file metadata for {relative}"))?;
    if metadata.len() > MAX_EDIT_ORIGINAL_BYTES {
        bail!("original file exceeds the {} byte patch limit", MAX_EDIT_ORIGINAL_BYTES);
    }
    let original = tokio::fs::read_to_string(&path).await
        .with_context(|| format!("reading patch target {relative}"))?;
    let occurrences = original.match_indices(old_text).count();
    if occurrences == 0 {
        bail!("exact patch anchor was not found in {relative}; reread the file and copy a larger exact snippet");
    }
    if occurrences > 1 {
        bail!("patch anchor is ambiguous: found {occurrences} occurrences in {relative}; include more surrounding context");
    }

    let content = original.replacen(old_text, new_text, 1);
    if content == original {
        bail!("patch would not change {relative}");
    }
    if content.len() > MAX_EDIT_BYTES {
        bail!("patched file exceeds the {} byte edit limit", MAX_EDIT_BYTES);
    }

    Ok(ProposedChange {
        path: relative.to_owned(),
        original: Some(original),
        content,
        reason: reason.to_owned(),
    })
}

async fn resolve_target(root: &Path, relative: &str) -> anyhow::Result<PathBuf> {
    let relative_path = Path::new(relative);
    if relative_path.as_os_str().is_empty()
        || relative_path.is_absolute()
        || relative_path.components().any(|component| !matches!(component, Component::Normal(_)))
    {
        bail!("path must be a non-empty repository-relative path without '.', '..', or root components");
    }
    if is_sensitive_path(relative_path) {
        bail!("access to likely credential or private-key files is blocked");
    }

    let canonical_root = tokio::fs::canonicalize(root).await?;
    let parent_relative = relative_path.parent().unwrap_or_else(|| Path::new(""));
    let parent = tokio::fs::canonicalize(canonical_root.join(parent_relative)).await
        .with_context(|| format!("resolving parent directory for {relative}"))?;
    if !parent.starts_with(&canonical_root) {
        bail!("path escapes the repository root");
    }

    let file_name = relative_path.file_name().context("path has no file name")?;
    let target = parent.join(file_name);
    match tokio::fs::symlink_metadata(&target).await {
        Ok(metadata) if metadata.file_type().is_symlink() => bail!("symbolic-link edits and reads are disabled"),
        Ok(_) => {
            let canonical_target = tokio::fs::canonicalize(&target).await?;
            if !canonical_target.starts_with(&canonical_root) {
                bail!("resolved file escapes the repository root");
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    Ok(target)
}

pub async fn apply_changes(root: &Path, changes: &[ProposedChange]) -> anyhow::Result<()> {
    let mut applied: Vec<(PathBuf, Option<Vec<u8>>, Option<std::fs::Permissions>)> = Vec::new();
    let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();

    for (index, change) in changes.iter().enumerate() {
        let target = match resolve_target(root, &change.path).await {
            Ok(path) => path,
            Err(error) => {
                rollback(&applied, nonce).await;
                return Err(error);
            }
        };
        let current = match tokio::fs::read(&target).await {
            Ok(bytes) => Some(bytes),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => {
                rollback(&applied, nonce).await;
                return Err(error.into());
            }
        };
        let expected = change.original.as_ref().map(|value| value.as_bytes());
        if current.as_deref() != expected {
            rollback(&applied, nonce).await;
            bail!("{} changed after it was staged; refusing to overwrite newer content", change.path);
        }

        let original_permissions = match tokio::fs::metadata(&target).await {
            Ok(metadata) => Some(metadata.permissions()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
            Err(error) => {
                rollback(&applied, nonce).await;
                return Err(error.into());
            }
        };
        let file_name = target.file_name().unwrap_or_default().to_string_lossy();
        let temporary = target.with_file_name(format!(".{file_name}.ismc-{nonce}-{index}.tmp"));
        if let Err(error) = tokio::fs::write(&temporary, change.content.as_bytes()).await {
            let _ = tokio::fs::remove_file(&temporary).await;
            rollback(&applied, nonce).await;
            return Err(error).with_context(|| format!("writing temporary file for {}", change.path));
        }
        if let Some(permissions) = original_permissions.as_ref() {
            if let Err(error) = tokio::fs::set_permissions(&temporary, (*permissions).clone()).await {
                let _ = tokio::fs::remove_file(&temporary).await;
                rollback(&applied, nonce).await;
                return Err(error).with_context(|| format!("preserving permissions for {}", change.path));
            }
        }
        if let Err(error) = tokio::fs::rename(&temporary, &target).await {
            let _ = tokio::fs::remove_file(&temporary).await;
            rollback(&applied, nonce).await;
            return Err(error).with_context(|| format!("applying {}", change.path));
        }
        applied.push((target, current, original_permissions));
    }
    Ok(())
}

fn is_sensitive_path(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|value| value.to_str()) else {
        return false;
    };
    let lower = name.to_ascii_lowercase();
    if lower == ".env.example" {
        return false;
    }
    let sensitive_name = lower == ".env"
        || lower.starts_with(".env.")
        || lower == ".npmrc"
        || lower == ".pypirc"
        || lower == "authorized_keys"
        || lower == "known_hosts"
        || lower.starts_with("id_rsa")
        || lower.starts_with("id_ed25519")
        || lower.starts_with("credentials")
        || lower.starts_with("secrets");
    let sensitive_extension = Path::new(&lower)
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|extension| matches!(extension, "pem" | "key" | "p12" | "pfx" | "keystore"));
    let sensitive_directory = path.components().any(|component| {
        component.as_os_str().to_string_lossy().eq_ignore_ascii_case(".ssh")
            || component.as_os_str().to_string_lossy().eq_ignore_ascii_case("secrets")
    });
    sensitive_name || sensitive_extension || sensitive_directory
}

async fn rollback(
    applied: &[(PathBuf, Option<Vec<u8>>, Option<std::fs::Permissions>)],
    nonce: u128,
) {
    for (path, original, permissions) in applied.iter().rev() {
        match original {
            Some(bytes) => {
                let file_name = path.file_name().unwrap_or_default().to_string_lossy();
                let temporary = path.with_file_name(format!(".{file_name}.ismc-rollback-{nonce}.tmp"));
                if tokio::fs::write(&temporary, bytes).await.is_ok() {
                    if let Some(permissions) = permissions {
                        let _ = tokio::fs::set_permissions(&temporary, (*permissions).clone()).await;
                    }
                    let _ = tokio::fs::rename(&temporary, path).await;
                }
            }
            None => {
                let _ = tokio::fs::remove_file(path).await;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    #[tokio::test]
    async fn search_results_have_a_hard_response_budget() {
        let root = tempdir().unwrap();
        let long_line = format!("MATCH {}", "x".repeat(20_000));
        tokio::fs::write(root.path().join("long.txt"), long_line).await.unwrap();

        let results = search_code(root.path(), "MATCH", 20).await.unwrap();
        assert_eq!(results.len(), 1);
        assert!(results[0].len() < MAX_SEARCH_LINE_BYTES + 100);
        assert!(results[0].contains("[line truncated]"));
        assert!(results.iter().map(String::len).sum::<usize>() <= MAX_SEARCH_RESPONSE_BYTES);
    }

    #[tokio::test]
    async fn reads_large_files_in_numbered_bounded_windows() {
        let root = tempdir().unwrap();
        let contents = (1..=220)
            .map(|line| format!("line-{line}"))
            .collect::<Vec<_>>()
            .join("\n");
        tokio::fs::write(root.path().join("large.rs"), contents).await.unwrap();

        let result = read_file_range(root.path(), "large.rs", 40, 3).await.unwrap();
        assert!(result.contains("    40: line-40"));
        assert!(result.contains("    42: line-42"));
        assert!(!result.contains("line-39"));
        assert!(!result.contains("line-43"));
        assert!(result.contains("start_line=43"));
    }

    #[tokio::test]
    async fn truncates_extremely_long_lines_without_breaking_utf8() {
        let root = tempdir().unwrap();
        let contents = format!("{}{}", "🦀".repeat(MAX_READ_RESPONSE_BYTES), "\nend");
        tokio::fs::write(root.path().join("long.txt"), contents).await.unwrap();

        let result = read_file_range(root.path(), "long.txt", 1, 2).await.unwrap();
        assert!(result.len() <= MAX_READ_RESPONSE_BYTES + 256);
        assert!(result.contains("…[line truncated]"));
        assert!(result.contains("start_line=2"));
    }

    #[tokio::test]
    async fn blocks_common_credential_files() {
        let root = tempdir().unwrap();
        tokio::fs::write(root.path().join(".env"), "NVIDIA_API_KEY=secret").await.unwrap();
        tokio::fs::write(root.path().join(".env.example"), "NVIDIA_API_KEY=placeholder").await.unwrap();
        assert!(read_file(root.path(), ".env").await.is_err());
        assert!(read_file(root.path(), ".env.example").await.is_ok());
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn rejects_symlink_targets_and_parent_directories() {
        let root = tempdir().unwrap();
        let outside = tempdir().unwrap();
        tokio::fs::write(outside.path().join("secret.txt"), "outside").await.unwrap();

        std::os::unix::fs::symlink(
            outside.path().join("secret.txt"),
            root.path().join("linked-file.txt"),
        ).unwrap();
        std::os::unix::fs::symlink(
            outside.path(),
            root.path().join("linked-directory"),
        ).unwrap();

        assert!(read_file(root.path(), "linked-file.txt").await.is_err());
        assert!(read_file(root.path(), "linked-directory/secret.txt").await.is_err());
        assert!(propose_edit(root.path(), "linked-file.txt", "overwrite", "test").await.is_err());
    }

    #[tokio::test]
    async fn rejects_parent_traversal() {
        let root = tempdir().unwrap();
        let result = resolve_target(root.path(), "../outside.txt").await;
        assert!(result.is_err());
    }

    #[tokio::test]
    async fn stages_without_writing_and_applies_only_after_acceptance() {
        let root = tempdir().unwrap();
        tokio::fs::write(root.path().join("hello.rs"), "fn main() {}\n").await.unwrap();
        let proposal = propose_edit(root.path(), "hello.rs", "fn main() { println!(\"hi\"); }\n", "test").await.unwrap();

        assert_eq!(tokio::fs::read_to_string(root.path().join("hello.rs")).await.unwrap(), "fn main() {}\n");
        apply_changes(root.path(), &[proposal]).await.unwrap();
        assert!(tokio::fs::read_to_string(root.path().join("hello.rs")).await.unwrap().contains("println!"));
    }

    #[tokio::test]
    async fn rolls_back_prior_files_when_a_later_proposal_is_stale() {
        let root = tempdir().unwrap();
        tokio::fs::write(root.path().join("first.txt"), "original").await.unwrap();
        tokio::fs::write(root.path().join("second.txt"), "changed outside ISMC").await.unwrap();

        let first = ProposedChange {
            path: "first.txt".to_owned(),
            original: Some("original".to_owned()),
            content: "new content".to_owned(),
            reason: "first staged edit".to_owned(),
        };
        let second = ProposedChange {
            path: "second.txt".to_owned(),
            original: Some("expected old content".to_owned()),
            content: "replacement".to_owned(),
            reason: "stale staged edit".to_owned(),
        };

        assert!(apply_changes(root.path(), &[first, second]).await.is_err());
        assert_eq!(
            tokio::fs::read_to_string(root.path().join("first.txt")).await.unwrap(),
            "original"
        );
        assert_eq!(
            tokio::fs::read_to_string(root.path().join("second.txt")).await.unwrap(),
            "changed outside ISMC"
        );
    }

    #[cfg(unix)]
    #[tokio::test]
    async fn preserves_valid_unix_backslash_filenames() {
        let root = tempdir().unwrap();
        let relative = "file\\name.txt";
        tokio::fs::write(root.path().join(relative), "old").await.unwrap();

        let proposal = propose_edit(root.path(), relative, "new", "test").await.unwrap();
        assert_eq!(proposal.path, relative);
        apply_changes(root.path(), &[proposal]).await.unwrap();
        assert_eq!(tokio::fs::read_to_string(root.path().join(relative)).await.unwrap(), "new");
    }

    #[tokio::test]
    async fn stages_exact_anchor_patch_without_writing() {
        let root = tempdir().unwrap();
        let original = "fn greet() {\n    println!(\"hello\");\n}\n";
        tokio::fs::write(root.path().join("sample.rs"), original).await.unwrap();

        let proposal = propose_patch(
            root.path(),
            "sample.rs",
            "    println!(\"hello\");",
            "    println!(\"hello, world\");",
            "expand greeting",
        ).await.unwrap();

        assert_eq!(tokio::fs::read_to_string(root.path().join("sample.rs")).await.unwrap(), original);
        assert!(proposal.content.contains("println!(\"hello, world\");"));
        apply_changes(root.path(), &[proposal]).await.unwrap();
        assert!(tokio::fs::read_to_string(root.path().join("sample.rs")).await.unwrap().contains("hello, world"));
    }

    #[tokio::test]
    async fn rejects_ambiguous_patch_anchors() {
        let root = tempdir().unwrap();
        tokio::fs::write(root.path().join("sample.rs"), "same\nsame\n").await.unwrap();

        let result = propose_patch(root.path(), "sample.rs", "same", "different", "test").await;
        assert!(result.is_err());
        assert_eq!(tokio::fs::read_to_string(root.path().join("sample.rs")).await.unwrap(), "same\nsame\n");
    }

    #[tokio::test]
    async fn refuses_stale_proposals() {
        let root = tempdir().unwrap();
        tokio::fs::write(root.path().join("file.txt"), "old").await.unwrap();
        let proposal = propose_edit(root.path(), "file.txt", "new", "test").await.unwrap();
        tokio::fs::write(root.path().join("file.txt"), "changed elsewhere").await.unwrap();
        assert!(apply_changes(root.path(), &[proposal]).await.is_err());
        assert_eq!(tokio::fs::read_to_string(root.path().join("file.txt")).await.unwrap(), "changed elsewhere");
    }
}
