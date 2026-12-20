use std::borrow::Cow;
use std::num::NonZeroU32;

use protocol::markdown_path::{self, drive_path, worker_file};

/// A path as the link names it, on the worker's machine.
#[derive(Clone, Debug)]
pub struct FileLink {
    pub path: String,
    pub line: Option<NonZeroU32>,
    pub target: FileTarget,
    base: Base,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileTarget {
    File,
    Change,
    Deletion,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Base {
    Markdown,
    Worker,
    OtherHost,
}

pub(super) enum Address<'a> {
    File(FileLink),
    External(Cow<'a, str>),
    Fragment,
}

impl<'a> Address<'a> {
    pub(super) fn read(url: &'a str) -> Self {
        if let Some(host) = url.strip_prefix("//") {
            return Self::External(format!("https://{host}").into());
        }
        let path = url.split(['?', '#']).next().unwrap_or_default();
        let scheme = path.split_once(':').filter(|(scheme, _)| is_scheme(scheme) && !drive_path(path));
        let (path, base) = match scheme {
            Some((scheme, rest)) if scheme.eq_ignore_ascii_case("file") => {
                worker_file(rest).map_or((url, Base::OtherHost), |path| (path, Base::Worker))
            }
            // A bare filename such as README.md before a line number is also a valid URI scheme.
            Some((name, suffix)) if name.contains('.') && line_number(suffix).is_some() => (path, Base::Markdown),
            Some(_) => return Self::External(url.into()),
            None => (path, Base::Markdown),
        };
        let (path, line) = file_location(path);
        if path.is_empty() {
            return Self::Fragment;
        }
        Self::File(FileLink { path: markdown_path::decoded(path), line, target: FileTarget::File, base })
    }
}

/// The line in a line, line:column or line-range suffix.
fn line_number(suffix: &str) -> Option<&str> {
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let first = match suffix.split_once([':', '-']) {
        Some((first, end)) if digits(end) => first,
        Some(_) => return None,
        None => suffix,
    };
    digits(first).then_some(first)
}

fn file_location(path: &str) -> (&str, Option<NonZeroU32>) {
    for (colon, _) in path.match_indices(':') {
        if let Some(number) = line_number(&path[colon + 1..]) {
            return number.parse().map_or((path, None), |line| (&path[..colon], Some(line)));
        }
    }
    (path, None)
}

fn is_scheme(s: &str) -> bool {
    s.starts_with(|c: char| c.is_ascii_alphabetic())
        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))
}

impl FileLink {
    /// A tool or a saved attachment names a literal path. A colon, hash or percent sign belongs to the filename.
    pub fn from_worker(path: &str, first: Option<u32>) -> Self {
        Self {
            path: path.to_owned(),
            line: first.and_then(NonZeroU32::new),
            target: FileTarget::File,
            base: Base::Markdown,
        }
    }

    /// Only chat can name an outside file. A document's links, relative names that climb above the root, folders
    /// and other machines never take this route. Use the worker's path syntax even on another platform.
    pub fn outside_file(&self, root: Option<&str>) -> Option<String> {
        let root = root.filter(|root| !root.is_empty())?;
        let windows = drive_path(root) || root.starts_with(r"\\");
        let path = self.worker_path(windows);
        let local = if windows { drive_path(&path) } else { path.starts_with('/') && !path.starts_with("//") };
        (self.base != Base::OtherHost && local && !path.ends_with('/') && !path.split('/').any(|part| part == ".."))
            .then(|| path.into_owned())
    }

    fn worker_path(&self, windows: bool) -> Cow<'_, str> {
        let path = slashes(&self.path, windows);
        // A Windows file URL has a slash before its drive letter.
        if self.base == Base::Worker && path.strip_prefix('/').is_some_and(drive_path) {
            return Cow::Owned(path[1..].to_owned());
        }
        path
    }

    /// In a document, a leading slash names the worktree's top, represented by an empty path.
    /// The worker checks the resulting path again on disk as it follows symlinks.
    pub fn in_worktree(&self, root: Option<&str>, folder: Option<&str>) -> Option<String> {
        let windows = root.is_some_and(|root| drive_path(root) || root.starts_with(r"\\"));
        let worker_path = self.worker_path(windows);
        let path = worker_path.as_ref();
        let absolute = match self.base {
            Base::OtherHost => return None,
            Base::Worker => true,
            Base::Markdown => {
                drive_path(path) || (windows && path.starts_with("//")) || (folder.is_none() && path.starts_with('/'))
            }
        };
        if !absolute {
            return markdown_path::joined(folder.unwrap_or_default(), path);
        }
        let root = slashes(root.filter(|root| !root.is_empty())?, windows);
        let root = root.trim_end_matches('/');
        let (prefix, suffix) = path.split_at_checked(root.len())?;
        if prefix != root && !(windows && prefix.eq_ignore_ascii_case(root)) {
            return None;
        }
        let suffix = if suffix.is_empty() { suffix } else { suffix.strip_prefix('/')? };
        markdown_path::joined("", suffix)
    }
}

fn slashes(path: &str, windows: bool) -> Cow<'_, str> {
    if windows && path.contains('\\') { Cow::Owned(path.replace('\\', "/")) } else { Cow::Borrowed(path) }
}
