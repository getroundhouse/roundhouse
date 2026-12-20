//! What a test binary makes once for every process of its build, and keeps beside itself, since nextest starts a
//! process for each test.

use std::fs::{self, File};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

/// `None` when nothing can be kept beside the binary, and the caller makes what it asked for. Every process of the
/// build shares what's kept, so it's only read.
pub fn kept(what: &str, make: impl FnOnce(&Path) -> io::Result<()>) -> Option<PathBuf> {
    let (dir, binary, build) = this_build()?;
    in_use(&dir, &binary, &build);
    kept_in(&dir, &binary, &build, what, make)
}

fn kept_in(
    dir: &Path,
    binary: &str,
    build: &str,
    what: &str,
    make: impl FnOnce(&Path) -> io::Result<()>,
) -> Option<PathBuf> {
    let kept = dir.join(format!("{binary}.{build}.{what}"));
    if kept.exists() {
        return Some(kept);
    }
    let making = Making(dir.join(format!("{binary}.{build}.{}.{what}.making", std::process::id())));
    make(&making.0).ok()?;
    // Another process of the build may have kept it first.
    if fs::rename(&making.0, &kept).is_err() && !kept.exists() {
        return None;
    }
    let_go_of_earlier(dir, binary, build, what);
    Some(kept)
}

/// Read once, since once the binary is built again in place, the running one is gone, and on Linux its path then ends
/// ` (deleted)`.
fn this_build() -> Option<(PathBuf, String, String)> {
    static THIS: OnceLock<Option<(PathBuf, String, String)>> = OnceLock::new();
    THIS.get_or_init(read_this_build).clone()
}

fn read_this_build() -> Option<(PathBuf, String, String)> {
    let binary = std::env::current_exe().ok()?;
    let written = fs::metadata(&binary).ok()?;
    let mut build = DefaultHasher::new();
    (written.len(), written.modified().ok()?).hash(&mut build);
    let name = binary.file_stem()?.to_str()?.to_string();
    Some((binary.parent()?.to_path_buf(), name, format!("{:016x}", build.finish())))
}

/// Held for as long as the process runs, so a binary built again in place while this one runs doesn't delete what this
/// build kept.
fn in_use(dir: &Path, binary: &str, build: &str) {
    static HELD: OnceLock<Option<File>> = OnceLock::new();
    HELD.get_or_init(|| running(dir, binary, build));
}

/// Another build can delete the lock file between this opening it and locking it, so a lock on a file that's gone is
/// taken again on the one there now.
fn running(dir: &Path, binary: &str, build: &str) -> Option<File> {
    let path = lock_of(dir, binary, build);
    loop {
        let lock = File::options().create(true).truncate(false).write(true).open(&path).ok()?;
        lock.lock_shared().ok()?;
        if is_there(&lock, &path) {
            return Some(lock);
        }
    }
}

#[cfg(unix)]
fn is_there(file: &File, path: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let (Ok(held), Ok(there)) = (file.metadata(), fs::metadata(path)) else { return false };
    (held.dev(), held.ino()) == (there.dev(), there.ino())
}

/// It isn't checked on Windows, so a lock file deleted between opening and locking it there leaves this process unseen,
/// and what its build kept can be deleted under it.
#[cfg(not(unix))]
fn is_there(_file: &File, _path: &Path) -> bool {
    true
}

fn lock_of(dir: &Path, binary: &str, build: &str) -> PathBuf {
    dir.join(format!("{binary}.{build}.{LOCK}"))
}

const LOCK: &str = "lock";

fn let_go_of_earlier(dir: &Path, binary: &str, build: &str, what: &str) {
    let ours = format!("{binary}.{build}.");
    let making = format!(".{what}.making");
    let kept_as_what = |name: &str| {
        let Some(rest) = name.strip_prefix(binary).and_then(|rest| rest.strip_prefix('.')) else { return false };
        rest.split_once('.').is_some_and(|(_, kept)| kept == what || kept == LOCK || kept.ends_with(&making))
    };
    let earlier = fs::read_dir(dir).into_iter().flatten().flatten().map(|entry| entry.path()).filter(|other| {
        let name = other.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        kept_as_what(name) && !name.starts_with(&ours)
    });
    let mut builds: Vec<(String, Option<File>)> = Vec::new();
    for other in earlier {
        let name = other.file_name().and_then(|name| name.to_str()).unwrap_or_default();
        let Some(its) = name.strip_prefix(&format!("{binary}.")).and_then(|rest| rest.split('.').next()) else {
            continue;
        };
        let at = builds.iter().position(|(seen, _)| seen == its).unwrap_or_else(|| {
            builds.push((its.to_string(), nobody_runs(dir, binary, its)));
            builds.len() - 1
        });
        if builds[at].1.is_some() && other != lock_of(dir, binary, its) {
            remove(&other);
        }
    }
    // A build's lock goes last. Gone first, it would let a process of that build starting meanwhile take a new lock and
    // find what was kept still there, to be deleted under it.
    for (its, held) in builds {
        if held.is_some() {
            remove(&lock_of(dir, binary, &its));
        }
    }
}

/// Held, so no process of `build` starts using what it kept meanwhile.
fn nobody_runs(dir: &Path, binary: &str, build: &str) -> Option<File> {
    let lock = File::options().create(true).truncate(false).write(true).open(lock_of(dir, binary, build)).ok()?;
    lock.try_lock().ok()?;
    Some(lock)
}

fn remove(path: &Path) {
    let _ = if path.is_dir() { fs::remove_dir_all(path) } else { fs::remove_file(path) };
}

struct Making(PathBuf);

impl Drop for Making {
    fn drop(&mut self) {
        remove(&self.0);
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    /// Each test keeps a different `what`, so tests running side by side don't find each other's.
    #[test]
    fn what_is_kept_is_made_once_whole_and_found_by_the_next_to_ask() {
        let what = "kept-test-made-once";
        let_go_of_ours(what);
        let makes = Cell::new(0);
        let make = |path: &Path| {
            makes.set(makes.get() + 1);
            fs::create_dir(path)?;
            fs::write(path.join("inside"), "whole")
        };

        let first = kept(what, make).unwrap();
        let second = kept(what, make).unwrap();

        assert_eq!((&first, makes.get()), (&second, 1));
        assert_eq!(fs::read_to_string(first.join("inside")).unwrap(), "whole");
        let (dir, _, build) = this_build().unwrap();
        assert!(first.starts_with(&dir) && first.to_string_lossy().contains(&build), "{}", first.display());
        assert_eq!(left_beside_the_binary(&format!("{what}.making")), Vec::<String>::new());
    }

    #[test]
    fn what_earlier_builds_kept_goes_once_this_build_keeps_the_same() {
        let what = "kept-test-earlier";
        let_go_of_ours(what);
        let (dir, binary, _) = this_build().unwrap();
        let earlier = dir.join(format!("{binary}.0000000000000000.{what}"));
        let left_making = dir.join(format!("{binary}.0000000000000000.1.{what}.making"));
        let another = dir.join(format!("{binary}.0000000000000000.kept-test-another"));
        for path in [&earlier, &left_making, &another] {
            fs::write(path, "earlier").unwrap();
        }

        let ours = kept(what, |path| fs::write(path, "ours")).unwrap();

        assert_eq!(fs::read_to_string(ours).unwrap(), "ours");
        assert!(!earlier.exists() && !left_making.exists());
        assert!(another.exists(), "only what's kept as the same thing goes");
        fs::remove_file(another).unwrap();
    }

    /// The test runs in a temporary folder, so no other test lets go of the earlier build's lock it holds.
    #[test]
    fn what_an_earlier_build_kept_stays_while_a_process_of_it_runs() {
        let dir = tempfile::tempdir().unwrap();
        let (dir, binary, what) = (dir.path(), "ui-made-up", "repository");
        let earlier = dir.join(format!("{binary}.earlier.{what}"));
        fs::write(&earlier, "earlier").unwrap();
        let earlier_runs = running(dir, binary, "earlier").unwrap();

        kept_in(dir, binary, "later", what, |path| fs::write(path, "later")).unwrap();

        assert!(earlier.exists(), "while a process of its build runs");
        drop(earlier_runs);
    }

    #[test]
    fn a_make_that_panics_keeps_nothing() {
        let what = "kept-test-panics";

        let panicked = std::panic::catch_unwind(|| {
            kept(what, |path| {
                fs::write(path, "half")?;
                panic!("a migration failed");
            })
        });

        assert!(panicked.is_err());
        assert_eq!(left_beside_the_binary(what), Vec::<String>::new());
    }

    #[test]
    fn a_make_that_fails_keeps_nothing_and_leaves_the_caller_to_make_it() {
        let what = "kept-test-fails";

        let found = kept(what, |path| {
            fs::write(path, "half")?;
            Err(io::Error::other("the disk is full"))
        });

        assert_eq!(found, None);
        assert_eq!(left_beside_the_binary(what), Vec::<String>::new());
    }

    fn let_go_of_ours(what: &str) {
        let (dir, binary, build) = this_build().unwrap();
        remove(&dir.join(format!("{binary}.{build}.{what}")));
    }

    fn left_beside_the_binary(what: &str) -> Vec<String> {
        let (dir, binary, _) = this_build().unwrap();
        let names = fs::read_dir(dir).unwrap().flatten().map(|entry| entry.file_name().to_string_lossy().into_owned());
        names.filter(|name| name.starts_with(&binary) && name.contains(what)).collect()
    }
}
