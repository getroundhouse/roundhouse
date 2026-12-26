#[cfg(unix)]
use std::fs::File;
use std::io;
#[cfg(unix)]
use std::os::fd::{AsFd as _, AsRawFd as _, BorrowedFd};
use std::path::Path;

/// For a hub that a Mac's launcher starts. A client opens the log of one it starts, but launchd is given the same job
/// on every Mac, which can't name a file in someone's home.
#[cfg(unix)]
pub(crate) fn write_to(log: &Path) -> io::Result<()> {
    if let Some(dir) = log.parent() {
        private_files::create_dir_all(dir)?;
    }
    telemetry_sdk::move_aside_if_long(log);
    let opened = private_files::file_options().create(true).append(true).open(log)?;
    let (out, err) = (io::stdout(), io::stderr());
    [out.as_fd(), err.as_fd()].into_iter().try_for_each(|output| replace(output, &opened))
}

/// Only a Mac has a launcher.
#[cfg(windows)]
pub(crate) fn write_to(_log: &Path) -> io::Result<()> {
    Err(io::ErrorKind::Unsupported.into())
}

/// A client begins a hub's log anew when it opens it, but a service manager only opens it. This does nothing for output
/// that isn't that log, as when a service was set up to keep it elsewhere.
#[cfg(unix)]
pub(crate) fn begin_anew_if_long(log: &Path) {
    let (out, err) = (io::stdout(), io::stderr());
    let outputs = [out.as_fd(), err.as_fd()];
    let to_the_log = outputs.map(|output| is_open_as(log, output));
    if to_the_log == [false, false] {
        return;
    }
    telemetry_sdk::move_aside_if_long(log);
    if std::fs::exists(log).unwrap_or(true) {
        return;
    }
    let Ok(new) = private_files::file_options().create(true).append(true).open(log) else { return };
    for (output, to_the_log) in outputs.into_iter().zip(to_the_log) {
        if to_the_log {
            // One that can't be replaced goes on to the log moved aside.
            let _ = replace(output, &new);
        }
    }
}

#[cfg(windows)]
pub(crate) fn begin_anew_if_long(_log: &Path) {}

#[cfg(unix)]
fn replace(output: BorrowedFd<'_>, with: &File) -> io::Result<()> {
    // SAFETY: dup2(2) takes any descriptors. Both are open, and what's replaced is this process's own output, which
    // nothing else is writing to, since `main` calls this before any other thread exists.
    if unsafe { libc::dup2(with.as_raw_fd(), output.as_raw_fd()) } == -1 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(unix)]
fn is_open_as(path: &Path, output: BorrowedFd<'_>) -> bool {
    use std::os::unix::fs::MetadataExt as _;

    let Ok(open) = output.try_clone_to_owned().and_then(|copy| File::from(copy).metadata()) else {
        return false;
    };
    std::fs::metadata(path).is_ok_and(|there| (there.dev(), there.ino()) == (open.dev(), open.ino()))
}
