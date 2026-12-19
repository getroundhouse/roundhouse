use std::borrow::Cow;
use std::num::NonZeroU32;

use protocol::markdown_path;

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

fn worker_file(rest: &str) -> Option<&str> {
    let Some(authority) = rest.strip_prefix("//") else { return rest.starts_with('/').then_some(rest) };
    let (host, path) = authority.split_at(authority.find('/')?);
    (host.is_empty() || host.eq_ignore_ascii_case("localhost")).then_some(path)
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

fn drive_path(path: &str) -> bool {
    let bytes = path.as_bytes();
    matches!(bytes, [drive, b':', b'/' | b'\\', ..] if drive.is_ascii_alphabetic())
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

    /// A reply's absolute path must belong to the worker's worktree. In a document, a leading slash names the
    /// worktree's top. The worktree's top is an empty path. The worker checks the resulting path again on disk as it
    /// follows symlinks.
    pub fn in_worktree(&self, root: Option<&str>, folder: Option<&str>) -> Option<String> {
        let windows = root.is_some_and(|root| drive_path(root) || root.starts_with(r"\\"));
        let path = slashes(&self.path, windows);
        // A Windows file URL has a slash before its drive letter.
        let path = path.strip_prefix('/').filter(|p| self.base == Base::Worker && drive_path(p)).unwrap_or(&path);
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
