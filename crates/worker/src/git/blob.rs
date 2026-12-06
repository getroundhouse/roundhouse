//! A file as a commit has it, so a client can show what a change replaced. It's read as checking it out would write
//! it, so a file Git LFS keeps is the file rather than the pointer git holds in its place.

use std::ops::ControlFlow;
use std::path::Path;
use std::process::Stdio;

use process::Environment;
use protocol::client::{ApiError, ErrorCode};
use protocol::model::CommitId;
use tokio::io::AsyncReadExt as _;

use super::{command, git_error, run};

/// A pipe's worth, a few times over.
const CHUNK_BYTES: usize = 256 * 1024;
/// As Git LFS's spec has it.
const MOST_POINTER_BYTES: u64 = 1024;
const POINTER_VERSION: &str = "version https://git-lfs.github.com/spec/v1";

#[derive(Debug)]
pub(crate) struct Blob {
    object: String,
    /// Which of git's filters it's read through goes by its path.
    path_option: String,
    /// For a file Git LFS keeps, the size its pointer gives.
    pub(crate) bytes: u64,
    given: Environment,
}

/// Refused as an invalid request unless `commit` is a full object ID, so it can't be taken for an option or name a
/// branch that has moved since the diff, and when the commit has a folder or a submodule at `path`. Refused as not
/// found when there's no such commit, or nothing at `path`. A link isn't followed: its file is the path it leads to.
pub(crate) async fn find(
    given: &Environment,
    worktree: &Path,
    commit: &CommitId,
    path: &str,
) -> Result<Blob, ApiError> {
    if !is_object_id(commit.as_str()) {
        return Err(ApiError::new(ErrorCode::InvalidRequest, format!("{commit} isn't a commit's full object ID")));
    }
    // Literal, so a name such as `:notes.txt` is only itself, rather than what git reads into it.
    let args = ["--literal-pathspecs", "ls-tree", "-l", "-z", commit.as_str(), "--", path];
    let output = run(given, worktree, &args).await?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(ApiError::new(ErrorCode::NotFound, format!("{commit} isn't here: {}", stderr.trim())));
    }
    let entry = output.stdout.split(|byte| *byte == 0).filter_map(entry).find(|entry| entry.path == path.as_bytes());
    let Some(entry) = entry else {
        return Err(ApiError::new(ErrorCode::NotFound, format!("{path} isn't in {commit}")));
    };
    let (b"blob", Some(bytes)) = (entry.kind, entry.bytes) else {
        return Err(ApiError::new(ErrorCode::InvalidRequest, format!("{path} isn't a file in {commit}")));
    };
    let mut blob = Blob { object: entry.object, path_option: format!("--path={path}"), bytes, given: given.clone() };
    if bytes <= MOST_POINTER_BYTES
        && let Some(bytes) = pointed_to_bytes(&blob.output(worktree, &["cat-file", "blob", &blob.object]).await?)
    {
        blob.bytes = bytes;
    }
    Ok(blob)
}

impl Blob {
    pub(crate) async fn read(&self, worktree: &Path) -> Result<Vec<u8>, ApiError> {
        self.output(worktree, &self.filtered()).await
    }

    async fn output(&self, worktree: &Path, args: &[&str]) -> Result<Vec<u8>, ApiError> {
        let output = run(&self.given, worktree, args).await?;
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(git_error(format!("couldn't read {}: {}", self.object, stderr.trim())));
        }
        Ok(output.stdout)
    }

    fn filtered(&self) -> [&str; 4] {
        ["cat-file", "--filters", &self.path_option, &self.object]
    }

    pub(crate) async fn stream(
        &self,
        worktree: &Path,
        each: impl FnMut(&[u8]) -> ControlFlow<()>,
    ) -> Result<Streamed, ApiError> {
        stream(&self.given, worktree, &self.object, &self.filtered(), each).await
    }

    /// Its first `most` bytes, reading no more of a big file than that.
    pub(crate) async fn start(&self, worktree: &Path, most: usize) -> Result<Vec<u8>, ApiError> {
        let mut start = Vec::new();
        self.stream(worktree, |chunk| {
            start.extend_from_slice(&chunk[..chunk.len().min(most - start.len())]);
            if start.len() < most { ControlFlow::Continue(()) } else { ControlFlow::Break(()) }
        })
        .await?;
        Ok(start)
    }
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Streamed {
    pub(crate) bytes: u64,
    pub(crate) stopped: bool,
}

/// Stops git when `each` says to stop, so a big file is never held whole. Refused as not found when git fails having
/// written nothing, as for an object that isn't there.
async fn stream(
    given: &Environment,
    worktree: &Path,
    object: &str,
    args: &[&str],
    mut each: impl FnMut(&[u8]) -> ControlFlow<()>,
) -> Result<Streamed, ApiError> {
    let failed = |e: std::io::Error| git_error(format!("couldn't read {object}: {e}"));
    let mut git =
        command(given, worktree, args).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(failed)?;
    let Some(mut stdout) = git.stdout.take() else {
        return Err(git_error(format!("couldn't read {object}: git's output wasn't piped")));
    };
    let mut chunk = vec![0; CHUNK_BYTES];
    let mut streamed = Streamed { bytes: 0, stopped: false };
    loop {
        let read = stdout.read(&mut chunk).await.map_err(failed)?;
        if read == 0 {
            break;
        }
        streamed.bytes += u64::try_from(read).unwrap_or(u64::MAX);
        if each(&chunk[..read]).is_break() {
            streamed.stopped = true;
            break;
        }
    }
    // Closed first, so git can't be left waiting to write before it's stopped or says why it stopped.
    drop(stdout);
    if streamed.stopped {
        let _ = git.start_kill();
        git.wait().await.map_err(failed)?;
        return Ok(streamed);
    }
    let status = git.wait().await.map_err(failed)?;
    match (status.success(), streamed.bytes) {
        (true, _) => Ok(streamed),
        (false, 0) => Err(ApiError::new(ErrorCode::NotFound, format!("{object} isn't here"))),
        (false, _) => Err(git_error(format!("couldn't read {object}: git ended with {status}"))),
    }
}

/// The size of the file a Git LFS pointer stands for, if `pointer` is one.
fn pointed_to_bytes(pointer: &[u8]) -> Option<u64> {
    let mut lines = std::str::from_utf8(pointer).ok()?.lines();
    if lines.next()? != POINTER_VERSION {
        return None;
    }
    lines.find_map(|line| line.strip_prefix("size "))?.parse().ok()
}

/// What git names a commit by in full: 40 hex digits, or 64 in a repository that uses SHA-256.
fn is_object_id(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
}

struct Entry<'a> {
    kind: &'a [u8],
    object: String,
    /// `None` for a folder or a submodule, which have no size.
    bytes: Option<u64>,
    path: &'a [u8],
}

/// An entry of `ls-tree -l -z`: its mode, kind, object and size, with spaces between, then a tab and its path.
fn entry(line: &[u8]) -> Option<Entry<'_>> {
    let tab = line.iter().position(|byte| *byte == b'\t')?;
    let (about, path) = (std::str::from_utf8(&line[..tab]).ok()?, &line[tab + 1..]);
    let mut fields = about.split_ascii_whitespace();
    let (_mode, kind, object, bytes) = (fields.next()?, fields.next()?, fields.next()?, fields.next()?);
    let bytes = if bytes == "-" { None } else { Some(bytes.parse().ok()?) };
    Some(Entry { kind: kind.as_bytes(), object: object.to_string(), bytes, path })
}

#[cfg(test)]
mod tests {
    use protocol::model::CommitId;

    use super::{entry, find, is_object_id};
    use crate::git::tests::{new_repo, run};
    use crate::testing::given;

    /// More than a pipe holds, so git is still writing when the start has been read, and is stopped.
    #[tokio::test]
    async fn the_start_of_a_file_is_as_much_as_asked_for_and_no_more() {
        let dir = tempfile::tempdir().unwrap();
        let repo = new_repo(dir.path());
        std::fs::write(repo.join("long.txt"), "a".repeat(1024 * 1024)).unwrap();
        run(&repo, &["add", "."]);
        run(&repo, &["commit", "-qm", "long"]);
        let commit = CommitId::from(run(&repo, &["rev-parse", "HEAD"]));
        let (long, short) = (
            find(&given(), &repo, &commit, "long.txt").await.unwrap(),
            find(&given(), &repo, &commit, "a.txt").await.unwrap(),
        );

        let (start, all) = (long.start(&repo, 10).await.unwrap(), short.start(&repo, 10).await.unwrap());

        assert_eq!(start, b"aaaaaaaaaa");
        assert_eq!(all, b"one\n", "all of one that's shorter");
    }

    #[spec_link::spec(
        "diff/images.md",
        "a-changed-image-shows-as-it-was-in-the-commit-the-diff-was-taken-from-as-before-and-as-it-is-in-the-worktree-as-after"
    )]
    #[tokio::test]
    async fn a_file_git_lfs_keeps_is_the_file_and_as_big_as_it() {
        let dir = tempfile::tempdir().unwrap();
        let repo = new_repo(dir.path());
        run(&repo, &["lfs", "install", "--local"]);
        std::fs::write(repo.join(".gitattributes"), "*.log filter=lfs diff=lfs merge=lfs -text\n").unwrap();
        let file = "a".repeat(2048);
        std::fs::write(repo.join("kept.log"), &file).unwrap();
        run(&repo, &["add", "."]);
        run(&repo, &["commit", "-qm", "kept"]);
        let commit = CommitId::from(run(&repo, &["rev-parse", "HEAD"]));

        let kept = find(&given(), &repo, &commit, "kept.log").await.unwrap();

        assert!(run(&repo, &["cat-file", "blob", "HEAD:kept.log"]).starts_with("version"), "git holds a pointer");
        assert_eq!(kept.bytes, 2048);
        assert_eq!(kept.read(&repo).await.unwrap(), file.as_bytes());
        assert_eq!(kept.start(&repo, 4).await.unwrap(), b"aaaa");
    }

    #[test]
    fn only_a_full_object_id_names_a_commit() {
        assert!(is_object_id(&"a1".repeat(20)));
        assert!(is_object_id(&"0f".repeat(32)));

        for id in ["HEAD", "main", "3f4c19c", "--output=x", &"A1".repeat(20), &"g1".repeat(20), &"a1".repeat(21)] {
            assert!(!is_object_id(id), "{id}");
        }
    }

    #[test]
    fn an_entry_is_its_kind_its_object_its_size_and_its_path() {
        let line = b"100644 blob 5d6e7f8a      2048\tdocs/a shot.png";

        let read = entry(line).unwrap();

        assert_eq!((read.kind, read.object.as_str(), read.bytes), (&b"blob"[..], "5d6e7f8a", Some(2048)));
        assert_eq!(read.path, b"docs/a shot.png");
        assert_eq!(entry(b"160000 commit 5d6e7f8a       -\tvendor/inner").unwrap().bytes, None, "a submodule");
    }
}
