use std::path::Path;

/// A client begins a hub's log anew when it opens it, but a service manager only opens it. This does nothing for output
/// that isn't that log, as when a service was set up to keep it elsewhere.
#[cfg(unix)]
pub(crate) fn begin_anew_if_long(log: &Path) {
    use std::os::fd::{AsFd as _, AsRawFd as _};

    let (out, err) = (std::io::stdout(), std::io::stderr());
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
            // SAFETY: dup2(2) takes any descriptors. Both are open, and what's replaced is this process's own output,
            // which nothing else is writing to, since `main` calls this before any other thread exists.
            unsafe { libc::dup2(new.as_raw_fd(), output.as_raw_fd()) };
        }
    }
}

#[cfg(windows)]
pub(crate) fn begin_anew_if_long(_log: &Path) {}

#[cfg(unix)]
fn is_open_as(path: &Path, output: std::os::fd::BorrowedFd<'_>) -> bool {
    use std::os::unix::fs::MetadataExt as _;

    let Ok(open) = output.try_clone_to_owned().and_then(|copy| std::fs::File::from(copy).metadata()) else {
        return false;
    };
    std::fs::metadata(path).is_ok_and(|there| (there.dev(), there.ino()) == (open.dev(), open.ino()))
}
