use std::io;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use protocol::StampedBuild;
use protocol::paths::{DAEMON_NAME, DaemonFiles};

/// Puts the copy in place only once it's whole and checked, so a half-written or wrong copy never runs. It never
/// replaces a copy another client published first, which a hub may have just started from.
pub(in super::super) fn publish_copy(
    original: &DaemonFiles,
    build: &StampedBuild,
    copy: &DaemonFiles,
) -> io::Result<()> {
    if let Some(dir) = copy.whole().parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temporary = Temporary::beside(copy)?;
    let published = copy_contents(original, &temporary.copy)
        .and_then(|()| check_build(&temporary.copy, build))
        .and_then(|()| put_in_place(&temporary.copy, copy));
    temporary.remove();
    published
}

static NEXT_TEMPORARY: AtomicU64 = AtomicU64::new(0);

pub(in super::super) fn temporary_prefix() -> String {
    format!(".{DAEMON_NAME}.")
}

struct Temporary {
    hidden: PathBuf,
    copy: DaemonFiles,
}

impl Temporary {
    /// Keep the final names when checking versions. A Mac judges the bundle when its program first runs.
    fn beside(copy: &DaemonFiles) -> io::Result<Self> {
        let name = copy.whole().file_name().ok_or_else(|| io::Error::other("the hub copy has no name"))?;
        loop {
            let n = NEXT_TEMPORARY.fetch_add(1, Ordering::Relaxed);
            let hidden = copy.whole().with_file_name(format!("{}{}.{n}", temporary_prefix(), std::process::id()));
            match std::fs::create_dir(&hidden) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
                made => made?,
            }
            let copy = DaemonFiles::at(hidden.join(name));
            return Ok(Self { hidden, copy });
        }
    }

    fn remove(self) {
        let _ = std::fs::remove_dir_all(self.hidden);
    }
}

fn copy_contents(original: &DaemonFiles, temporary: &DaemonFiles) -> io::Result<()> {
    match original {
        DaemonFiles::Program(file) => {
            process::copy_program(file, temporary.whole())?;
            process::copy_program(&original.worker(), &temporary.worker())
        }
        DaemonFiles::Bundle(folder) => process::copy_folder(folder, temporary.whole()),
    }
}

/// A client still running after an update replaced its install directory finds the new build's daemon beside it. It's
/// also the first time the copy's program runs, which is when a Mac ends the program of a bundle it won't run.
fn check_build(daemon: &DaemonFiles, build: &StampedBuild) -> io::Result<()> {
    process::check_version(&daemon.program(), &protocol::paths::daemon_version_line(build.version()))?;
    process::check_version(&daemon.worker(), &protocol::paths::worker_version_line(build.version()))
}

fn put_in_place(temporary: &DaemonFiles, copy: &DaemonFiles) -> io::Result<()> {
    let placed = match temporary {
        // Clients start the hub as soon as its name appears. An interrupted publication can leave a checked
        // worker in place, which the next client can use.
        DaemonFiles::Program(file) => {
            let worker = copy.worker();
            match std::fs::hard_link(temporary.worker(), &worker) {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists && worker.is_file() => {}
                placed => placed?,
            }
            std::fs::hard_link(file, copy.whole())
        }
        // A folder can't have a second name, and a rename never replaces a folder that has anything in it.
        DaemonFiles::Bundle(folder) => std::fs::rename(folder, copy.whole()),
    };
    match placed {
        Err(e)
            if matches!(e.kind(), io::ErrorKind::AlreadyExists | io::ErrorKind::DirectoryNotEmpty)
                && copy.program().is_file()
                && copy.worker().is_file() =>
        {
            Ok(())
        }
        placed => placed,
    }
}
