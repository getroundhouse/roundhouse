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
pub(crate) fn open(path: &std::path::Path) -> std::io::Result<std::fs::File> {
    let file = crate::private::file_options().create(true).append(true).open(path)?;
    crate::private::exclude_from_backups(path)?;
    Ok(file)
}

pub(crate) fn flush(cx: &App) -> Task<()> {
    cx.background_spawn(async { telemetry::flush() })
}
