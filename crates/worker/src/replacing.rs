use std::ffi::OsString;
use std::fs::{File, Permissions};
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};

/// How many names a partial file is tried under before giving up, each found taken.
const NAMES_TRIED: usize = 8;

/// Replaces `file` with `bytes`, as every file the worker writes whole is replaced, so a reader sees all of what it
/// held or all of `bytes`, never part of either. They're written to a partial file beside it, given `permissions` if
/// there are any, synced, so a crash can't leave the rename done and the bytes not, and renamed over `file`.
///
/// The partial file is `.<name>.<random>.partial`, made new, so it's never a file or a link that was there: a name
/// that's taken is passed over for another, and what's there is left as it is. It's removed if writing or renaming it
/// fails, and nothing else is removed. So two writes of one file at once don't meet, and the last renamed is the file.
///
/// Not guarded: a crash before the rename leaves the partial file beside `file`, which nothing removes; `file` may
/// still be the old one after a crash, since its folder isn't synced; and `file` becomes a new file, so it's owned by
/// the worker's user, loses its extended attributes, and no longer shares its bytes with a hard link to it. A link that
/// led to `file` still does.
///
/// A file added under a new name, as an attachment is, is linked into place instead, since it replaces nothing.
pub(crate) fn replace(file: &Path, bytes: &[u8], permissions: Option<Permissions>) -> io::Result<()> {
    let random = std::iter::repeat_with(|| uuid::Uuid::new_v4().simple().to_string());
    replace_through(file, bytes, permissions, random.take(NAMES_TRIED))
}

/// As [`replace`], with the partial file's name taken from the first of `random` that isn't there.
fn replace_through(
    file: &Path,
    bytes: &[u8],
    permissions: Option<Permissions>,
    random: impl IntoIterator<Item = String>,
) -> io::Result<()> {
    let (partial, written) = made_beside(file, random)?;
    let replaced = fill(written, bytes, permissions).and_then(|()| std::fs::rename(&partial, file));
    if replaced.is_err() {
        // What's already failing is what's said.
        let _ = std::fs::remove_file(&partial);
    }
    replaced
}

fn made_beside(file: &Path, random: impl IntoIterator<Item = String>) -> io::Result<(PathBuf, File)> {
    let (Some(folder), Some(name)) = (file.parent(), file.file_name()) else {
        return Err(io::Error::other("a file to replace has a name in a folder"));
    };
    let mut taken = None;
    for random in random {
        let mut partial = OsString::from(".");
        partial.push(name);
        partial.push(format!(".{random}.partial"));
        let partial = folder.join(partial);
        match private_files::file_options().write(true).create_new(true).open(&partial) {
            Ok(written) => return Ok((partial, written)),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => taken = Some(e),
            Err(e) => return Err(e),
        }
    }
    Err(taken.unwrap_or_else(|| io::Error::other("no name was tried for the partial file")))
}

/// Closes `file` once it's synced, since Windows can't rename a file that's open.
fn fill(mut file: File, bytes: &[u8], permissions: Option<Permissions>) -> io::Result<()> {
    file.write_all(bytes)?;
    if let Some(permissions) = permissions {
        file.set_permissions(permissions)?;
    }
    file.sync_all()
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{replace, replace_through};

    fn names(folder: &Path) -> Vec<String> {
        let entries = std::fs::read_dir(folder).unwrap();
        let mut names: Vec<String> = entries.map(|entry| entry.unwrap().file_name().into_string().unwrap()).collect();
        names.sort_unstable();
        names
    }

    #[test]
    fn a_write_that_fails_leaves_nothing_beside_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("folder");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("inside.txt"), "kept\n").unwrap();

        let replaced = replace(&folder, b"bytes\n", None);

        assert!(replaced.is_err(), "a file isn't renamed over a folder that holds one");
        assert_eq!(names(dir.path()), ["folder"]);
        assert_eq!(std::fs::read_to_string(folder.join("inside.txt")).unwrap(), "kept\n");
    }

    /// A file, and a link, at names the partial file could have had are passed over, and left with what they held.
    #[cfg(unix)]
    #[test]
    fn what_s_at_a_name_tried_is_left_as_it_is() {
        let dir = tempfile::tempdir().unwrap();
        let worktree = dir.path().join("worktree");
        std::fs::create_dir(&worktree).unwrap();
        std::fs::write(worktree.join("a.txt"), "old\n").unwrap();
        std::fs::write(worktree.join(".a.txt.taken.partial"), "theirs\n").unwrap();
        std::fs::write(dir.path().join("outside.txt"), "outside\n").unwrap();
        std::os::unix::fs::symlink(dir.path().join("outside.txt"), worktree.join(".a.txt.linked.partial")).unwrap();

        let names_tried = ["taken", "linked", "free"].map(String::from);
        replace_through(&worktree.join("a.txt"), b"new\n", None, names_tried).unwrap();

        assert_eq!(std::fs::read_to_string(worktree.join("a.txt")).unwrap(), "new\n");
        assert_eq!(std::fs::read_to_string(worktree.join(".a.txt.taken.partial")).unwrap(), "theirs\n");
        assert_eq!(std::fs::read_to_string(dir.path().join("outside.txt")).unwrap(), "outside\n");
        assert_eq!(names(&worktree), [".a.txt.linked.partial", ".a.txt.taken.partial", "a.txt"]);
    }

    #[test]
    fn a_write_with_every_name_taken_changes_nothing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.txt"), "old\n").unwrap();
        std::fs::write(dir.path().join(".a.txt.taken.partial"), "theirs\n").unwrap();

        let replaced = replace_through(&dir.path().join("a.txt"), b"new\n", None, ["taken".to_string()]);

        assert_eq!(replaced.map_err(|e| e.kind()), Err(std::io::ErrorKind::AlreadyExists));
        assert_eq!(std::fs::read_to_string(dir.path().join("a.txt")).unwrap(), "old\n");
        assert_eq!(std::fs::read_to_string(dir.path().join(".a.txt.taken.partial")).unwrap(), "theirs\n");
    }
}
