use gpui_kit::{App, AppContext as _, Task};

#[cfg(target_os = "ios")]
pub fn start(dir: &std::path::Path, directives: Option<&str>) {
    use telemetry::Telemetry;

    let setup = Telemetry::new("roundhouse-ios", directives).local_export(dir, open);
    let path = dir.join("app.log");
    telemetry::move_aside_if_long(&path);
    let setup = if let Ok(file) = std::fs::create_dir_all(dir).and_then(|()| open(&path)) {
        setup.json_to(std::sync::Arc::new(file))
    } else {
        eprintln!("couldn't open the app's private log, writing to stderr");
        setup.text_to(std::io::stderr)
    };
    if setup.start().is_err() {
        eprintln!("couldn't start the app's telemetry");
    }
    tracing::info!(name: "app.started", "The app started");
}

#[cfg(any(target_os = "ios", all(test, target_os = "macos")))]
fn open(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    use std::os::unix::fs::OpenOptionsExt as _;

    use objc2_foundation::{NSNumber, NSString, NSURL, NSURLIsExcludedFromBackupKey};

    let file = std::fs::OpenOptions::new().create(true).append(true).mode(0o600).open(path)?;
    let path = path.to_str().ok_or(std::io::ErrorKind::InvalidInput)?;
    // The SDK's export threads run outside the app's event loop.
    objc2::rc::autoreleasepool(|_| {
        let url = NSURL::fileURLWithPath(&NSString::from_str(path));
        // SAFETY: Foundation takes an NSNumber boolean for this key. Don't write until the file is excluded.
        unsafe { url.setResourceValue_forKey_error(Some(&NSNumber::new_bool(true)), NSURLIsExcludedFromBackupKey) }
            .map_err(|_| std::io::ErrorKind::PermissionDenied)
    })?;
    Ok(file)
}

pub(crate) fn flush(cx: &App) -> Task<()> {
    cx.background_spawn(async { telemetry::flush() })
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use std::os::unix::fs::PermissionsExt as _;

    use objc2_foundation::{NSNumber, NSString, NSURL, NSURLIsExcludedFromBackupKey};

    #[test]
    fn diagnostics_are_private_and_excluded_from_backups_even_after_rotation() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.log");
        super::open(&path).unwrap().set_len(11 * 1024 * 1024).unwrap();
        telemetry::move_aside_if_long(&path);
        super::open(&path).unwrap();
        for file in [path, dir.path().join("app.log.1")] {
            assert_eq!(file.metadata().unwrap().permissions().mode() & 0o777, 0o600);
            let url = NSURL::fileURLWithPath(&NSString::from_str(file.to_str().unwrap()));
            let mut value = None;
            // SAFETY: the value is written to a local that outlives the call, with the Foundation resource key.
            unsafe { url.getResourceValue_forKey_error(&mut value, NSURLIsExcludedFromBackupKey) }.unwrap();
            assert!(value.unwrap().downcast::<NSNumber>().unwrap().boolValue());
        }
    }
}
