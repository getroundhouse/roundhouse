use std::collections::HashSet;
use std::path::Path;

use process::Environment;

use super::Settings;
use crate::git;

/// What Conductor copies with nothing configured.
const DEFAULT_INCLUDE: &str = ".env*";

/// Patterns mean what they do in `.gitignore`. Only ignored files qualify, since any other is tracked, and already
/// there, or the user's work in progress.
pub async fn copy_local_files(
    given: &Environment,
    checkout: Option<&Path>,
    worktree: &Path,
    settings: &Settings,
    warnings: &mut Vec<String>,
) -> Vec<String> {
    let Some(repo) = checkout else { return Vec::new() };
    let patterns = include_patterns(repo, settings);
    if patterns.is_empty() {
        return Vec::new();
    }
    let standard: Vec<String> =
        ["ls-files", "-z", "--others", "--ignored", "--exclude-standard"].map(String::from).to_vec();
    let mut matching: Vec<String> = ["ls-files", "-z", "--others", "--ignored"].map(String::from).to_vec();
    for pattern in &patterns {
        matching.push(format!("--exclude={pattern}"));
    }
    let (ignored, matched) = match tokio::try_join!(
        git::list_nul_separated(given, repo, &standard),
        git::list_nul_separated(given, repo, &matching)
    ) {
        Ok(lists) => lists,
        Err(e) => {
            warnings.push(format!("couldn't list files to copy: {}", e.message));
            return Vec::new();
        }
    };
    let ignored: HashSet<String> = ignored.into_iter().collect();
    let mut copied = Vec::new();
    for relative in matched.into_iter().filter(|file| ignored.contains(file)) {
        let (from, to) = (repo.join(&relative), worktree.join(&relative));
        // A symlink could point anywhere, and a stale copy of its target isn't what anyone asked for.
        if !std::fs::symlink_metadata(&from).is_ok_and(|m| m.is_file()) || to.exists() {
            continue;
        }
        let result =
            to.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::copy(&from, &to).map(drop));
        match result {
            Ok(()) => copied.push(relative),
            Err(e) => warnings.push(format!("couldn't copy {relative}: {e}")),
        }
    }
    copied
}

fn include_patterns(repo: &Path, settings: &Settings) -> Vec<String> {
    let text = std::fs::read_to_string(repo.join(".worktreeinclude"))
        .ok()
        .or_else(|| settings.file_include_globs.clone())
        .unwrap_or_else(|| DEFAULT_INCLUDE.to_string());
    text.lines().map(str::trim).filter(|line| !line.is_empty() && !line.starts_with('#')).map(str::to_string).collect()
}
