use std::fs::File;
use std::io;
use std::path::Path;

/// A Mac's `.app` has links, without which its framework isn't found.
#[cfg(unix)]
pub(super) fn make_link(target: &Path, at: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(target, at)
}

/// Windows lets only an administrator, or a machine in developer mode, make a link, and Chrome's Windows archive has
/// none, so an archive with one is refused.
#[cfg(windows)]
pub(super) fn make_link(_target: &Path, _at: &Path) -> io::Result<()> {
    Err(io::Error::new(io::ErrorKind::Unsupported, "an archive with a link, which Windows can't unpack here"))
}

/// Keeps the permissions the archive gives, so Chrome's programs stay executable, but not setuid, setgid or sticky.
#[cfg(unix)]
pub(super) fn keep_mode(file: &File, mode: Option<u32>) -> io::Result<()> {
    use std::os::unix::fs::PermissionsExt as _;
    let Some(mode) = mode else { return Ok(()) };
    file.set_permissions(std::fs::Permissions::from_mode(mode & 0o777))
}

/// Windows has no executable bit, since a program is known by its name.
#[cfg(windows)]
#[expect(clippy::unnecessary_wraps, reason = "Unix's sets the permissions, and can fail")]
pub(super) fn keep_mode(_file: &File, _mode: Option<u32>) -> io::Result<()> {
    Ok(())
}
