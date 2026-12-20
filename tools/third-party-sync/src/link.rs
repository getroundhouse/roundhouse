use std::io;
use std::path::Path;

/// `target` is from the link's folder.
#[cfg(unix)]
pub(crate) fn link(target: &Path, at: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, at)
}

/// `target` is from the link's folder. Windows makes a link to a folder differently from one to a file.
#[cfg(windows)]
pub(crate) fn link(target: &Path, at: &Path) -> io::Result<()> {
    if at.parent().is_some_and(|folder| folder.join(target).is_dir()) {
        std::os::windows::fs::symlink_dir(target, at)
    } else {
        std::os::windows::fs::symlink_file(target, at)
    }
}

#[cfg(unix)]
pub(crate) fn unlink(at: &Path) -> io::Result<()> {
    std::fs::remove_file(at)
}

/// Windows takes a link to a folder away as it would a folder.
#[cfg(windows)]
pub(crate) fn unlink(at: &Path) -> io::Result<()> {
    let link_to_folder = std::fs::symlink_metadata(at).is_ok_and(|there| there.is_symlink())
        && std::fs::metadata(at).is_ok_and(|target| target.is_dir());
    if link_to_folder { std::fs::remove_dir(at) } else { std::fs::remove_file(at) }
}
