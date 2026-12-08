//! Paths from Markdown addresses are decoded after their URL syntax is read, so an encoded '#' belongs to the name.

use std::borrow::Cow;

pub fn decoded(path: &str) -> String {
    percent_encoding::percent_decode_str(path).decode_utf8().map_or_else(|_| path.to_string(), Cow::into_owned)
}

/// Joins a decoded path to a file's folder in the worktree. A leading slash starts at the worktree's top.
pub fn from_folder(folder: &str, path: &str) -> Option<String> {
    let (folder, path) = path.strip_prefix('/').map_or((folder, path), |path| ("", path));
    let mut parts = Vec::new();
    for part in folder.split('/').chain(path.split('/')) {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}
