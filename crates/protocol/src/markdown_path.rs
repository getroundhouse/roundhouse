//! Paths from Markdown addresses are decoded after their URL syntax is read, so an encoded '#' belongs to the name.

use std::borrow::Cow;

pub fn decoded(path: &str) -> String {
    percent_encoding::percent_decode_str(path).decode_utf8().map_or_else(|_| path.to_string(), Cow::into_owned)
}

/// As [`joined`], refusing the worktree's top, which names no file.
pub fn from_folder(folder: &str, path: &str) -> Option<String> {
    joined(folder, path).filter(|path| !path.is_empty())
}

/// Joins a decoded path to a file's folder in the worktree, as an empty path for the worktree's top. A leading slash
/// starts at the top.
pub fn joined(folder: &str, path: &str) -> Option<String> {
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
    Some(parts.join("/"))
}

/// The path in a file URL, only when the host is local to the worker.
pub fn worker_file(rest: &str) -> Option<&str> {
    let Some(authority) = rest.strip_prefix("//") else { return rest.starts_with('/').then_some(rest) };
    let (host, path) = authority.split_at(authority.find('/')?);
    (host.is_empty() || host.eq_ignore_ascii_case("localhost")).then_some(path)
}

/// Recognize a worker's drive letter on any client.
pub fn drive_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    matches!(bytes, [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic())
}
