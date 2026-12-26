use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

static NEXT_LINK: AtomicU64 = AtomicU64::new(0);

/// Points the link `at` at the folder or file `target`, by way of a hidden name beside it, so there's no moment without
/// one.
pub fn point_link(target: &Path, at: &Path) -> io::Result<()> {
    let name = at.file_name().ok_or_else(|| io::Error::other("the link has no name"))?.to_string_lossy();
    let n = NEXT_LINK.fetch_add(1, Ordering::Relaxed);
    let linking = at.with_file_name(format!(".{name}.{}.{n}", std::process::id()));
    // What a process that had this one's ID left, ended while it linked.
    let _ = std::fs::remove_file(&linking);
    link(target, &linking)?;
    std::fs::rename(&linking, at)
}

#[cfg(unix)]
fn link(target: &Path, at: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, at)
}

#[cfg(windows)]
fn link(target: &Path, at: &Path) -> io::Result<()> {
    std::os::windows::fs::symlink_dir(target, at)
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;

    #[test]
    fn a_link_moves_to_another_target_and_leaves_nothing_beside_it() {
        let dir = tempfile::tempdir().unwrap();
        let link = dir.path().join("current");

        for target in ["first", "second"] {
            point_link(Path::new(target), &link).unwrap();

            assert_eq!(std::fs::read_link(&link).unwrap(), Path::new(target));
            assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1, "{target}");
        }
    }
}
