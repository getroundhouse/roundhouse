use std::io;
use std::io::Write as _;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Folder {
    /// An agent's instructions send it here, so the worker makes it before each agent starts.
    Context,
    Attachments,
}

impl Folder {
    #[cfg(test)]
    pub(crate) const ALL: [Folder; 2] = [Folder::Context, Folder::Attachments];

    pub(crate) const fn path(self) -> &'static str {
        match self {
            Folder::Context => ".context",
            Folder::Attachments => ".context/attachments",
        }
    }

    /// Any folder on the way that isn't one, a link included, is refused as `NotADirectory`, or a repository could
    /// point it anywhere and have files written there.
    pub(crate) fn make(self, worktree: &Path) -> io::Result<PathBuf> {
        let mut dir = worktree.to_path_buf();
        for part in self.path().split('/') {
            dir.push(part);
            match std::fs::symlink_metadata(&dir) {
                Ok(found) if found.is_dir() => {}
                Ok(_) => {
                    return Err(io::Error::new(
                        io::ErrorKind::NotADirectory,
                        format!("{} isn't a folder", dir.display()),
                    ));
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => match std::fs::create_dir(&dir) {
                    Err(e) if e.kind() != io::ErrorKind::AlreadyExists => return Err(with_path(&e, &dir)),
                    _ => {}
                },
                Err(e) => return Err(with_path(&e, &dir)),
            }
        }
        // Never written through anything already there, a link included.
        let ignore = dir.join(".gitignore");
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&ignore) {
            Ok(mut file) => file.write_all(b"*\n").map_err(|e| with_path(&e, &ignore))?,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(with_path(&e, &ignore)),
        }
        Ok(dir)
    }
}

/// Says which path it was about, which an I/O error doesn't.
fn with_path(e: &io::Error, path: &Path) -> io::Error {
    io::Error::new(e.kind(), format!("{} couldn't be made: {e}", path.display()))
}
