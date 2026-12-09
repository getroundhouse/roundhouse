use std::fs::OpenOptions;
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
    /// A plain program is the hidden file. A bundle is in the hidden folder under the name it will have, since a Mac
    /// judges a bundle as it first runs the bundle's program, which is here, to check its build.
    copy: DaemonFiles,
}

impl Temporary {
    /// Never one that's there already, as one a client killed mid-copy left, whose process ID this one now has.
    fn beside(copy: &DaemonFiles) -> io::Result<Self> {
        loop {
            let n = NEXT_TEMPORARY.fetch_add(1, Ordering::Relaxed);
            // Windows runs a file only with its extension, and `check_build` runs it.
            let name = format!("{}{}.{n}{}", temporary_prefix(), std::process::id(), std::env::consts::EXE_SUFFIX);
            let hidden = copy.whole().with_file_name(name);
            let (made, temporary) = match copy {
                DaemonFiles::Program(_) => {
                    let made = OpenOptions::new().write(true).create_new(true).open(&hidden).map(drop);
                    (made, DaemonFiles::Program(hidden.clone()))
                }
                DaemonFiles::Bundle(_) => (std::fs::create_dir(&hidden), DaemonFiles::bundle_in(&hidden)),
            };
            match made {
                Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
                made => return made.map(|()| Self { hidden, copy: temporary }),
            }
        }
    }

    fn remove(self) {
        let _ = match self.copy {
            DaemonFiles::Program(_) => std::fs::remove_file(self.hidden),
            DaemonFiles::Bundle(_) => std::fs::remove_dir_all(self.hidden),
        };
    }
}

fn copy_contents(original: &DaemonFiles, temporary: &DaemonFiles) -> io::Result<()> {
    match original {
        DaemonFiles::Program(file) => process::copy_program(file, temporary.whole()),
        DaemonFiles::Bundle(folder) => process::copy_folder(folder, temporary.whole()),
    }
}

/// A client still running after an update replaced its install directory finds the new build's daemon beside it. It's
/// also the first time the copy's program runs, which is when a Mac ends the program of a bundle it won't run.
fn check_build(daemon: &DaemonFiles, build: &StampedBuild) -> io::Result<()> {
    process::check_version(&daemon.program(), &protocol::paths::daemon_version_line(build.version()))
}

fn put_in_place(temporary: &DaemonFiles, copy: &DaemonFiles) -> io::Result<()> {
    let placed = match temporary {
        // A second name for the file, since a rename would replace a copy that's there.
        DaemonFiles::Program(file) => std::fs::hard_link(file, copy.whole()),
        // A folder can't have a second name, and a rename never replaces a folder that has anything in it.
        DaemonFiles::Bundle(folder) => std::fs::rename(folder, copy.whole()),
    };
    match placed {
        Err(e) if matches!(e.kind(), io::ErrorKind::AlreadyExists | io::ErrorKind::DirectoryNotEmpty) => Ok(()),
        placed => placed,
    }
}
