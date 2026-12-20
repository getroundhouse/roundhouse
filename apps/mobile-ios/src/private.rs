use std::fs::OpenOptions;
use std::io;
use std::path::Path;

#[cfg(unix)]
pub(crate) fn file_options() -> OpenOptions {
    use std::os::unix::fs::OpenOptionsExt as _;

    let mut options = OpenOptions::new();
    options.mode(0o600);
    options
}

#[cfg(windows)]
pub(crate) fn file_options() -> OpenOptions {
    OpenOptions::new()
}

#[cfg(unix)]
pub(crate) fn create_dir(path: &Path) -> io::Result<()> {
    use std::os::unix::fs::DirBuilderExt as _;

    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(path)?;
    exclude_from_backups(path)
}

#[cfg(windows)]
pub(crate) fn create_dir(path: &Path) -> io::Result<()> {
    std::fs::create_dir_all(path)
}

#[cfg(any(target_os = "ios", all(test, target_os = "macos")))]
pub(crate) fn exclude_from_backups(path: &Path) -> io::Result<()> {
    use objc2_foundation::{NSNumber, NSString, NSURL, NSURLIsExcludedFromBackupKey};

    let path = path.to_str().ok_or(std::io::ErrorKind::InvalidInput)?;
    // Recording and telemetry writers run outside the app's event loop.
    objc2::rc::autoreleasepool(|_| {
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        // SAFETY: Foundation takes an NSNumber boolean for this key. Don't write until the file is excluded.
        unsafe { url.setResourceValue_forKey_error(Some(&NSNumber::new_bool(true)), NSURLIsExcludedFromBackupKey) }
            .map_err(|_| std::io::ErrorKind::PermissionDenied)
    })?;
    Ok(())
}

/// Only the iOS app writes into a container that iCloud backs up.
#[cfg(all(unix, not(any(target_os = "ios", all(test, target_os = "macos")))))]
#[expect(clippy::unnecessary_wraps, reason = "the same interface as the iOS backup exclusion")]
fn exclude_from_backups(_: &Path) -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
#[cfg(target_os = "macos")]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use objc2_foundation::{NSNumber, NSString, NSURL, NSURLIsExcludedFromBackupKey};

    #[test]
    fn diagnostics_are_private_and_excluded_from_backups_even_after_rotation() {
        let dir = tempfile::tempdir().unwrap();
        let queue = crate::diagnostics::queue_directory(dir.path()).unwrap();
        assert_eq!(queue.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        assert_excluded(&queue);
        let path = dir.path().join("app.log");
        crate::diagnostics::open(&path).unwrap().set_len(11 * 1024 * 1024).unwrap();
        telemetry_sdk::move_aside_if_long(&path);
        crate::diagnostics::open(&path).unwrap();
        for file in [path, dir.path().join("app.log.1")] {
            assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
            assert_excluded(&file);
        }
    }

    #[test]
    fn recordings_are_private_and_excluded_before_writing_even_after_deletion() {
        let dir = tempfile::tempdir().unwrap();
        let folder = client_core::this_device::RecordingFolder::new(dir.path(), super::create_dir, super::file_options);
        folder.replace("unsent.json", b"[]").unwrap();
        assert_excluded(folder.path());
        folder.delete().unwrap();
        let recording = folder.recording("r1").unwrap();
        for path in [folder.path(), recording.path()] {
            assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o700);
            assert_excluded(path);
        }
        let audio = recording.create("audio.wav").unwrap();
        assert_eq!(audio.metadata().unwrap().permissions().mode() & 0o777, 0o600);
    }

    fn assert_excluded(file: &std::path::Path) {
        let url = NSURL::fileURLWithPath(&NSString::from_str(file.to_str().unwrap()));
        let mut value = None;
        // SAFETY: the value is written to a local that outlives the call, with the Foundation resource key.
        unsafe { url.getResourceValue_forKey_error(&mut value, NSURLIsExcludedFromBackupKey) }.unwrap();
        assert!(value.unwrap().downcast::<NSNumber>().unwrap().boolValue());
    }
}
