use std::fs::File;
use std::io;
use std::sync::Arc;

use protocol::paths::{ENV_LOG, Paths};
use telemetry_sdk::Telemetry;

/// Starts the log, on stderr and in the app's log file. With no file to write, it's on stderr alone, which it says.
pub(crate) fn start(paths: Option<&Paths>) {
    let directives = std::env::var(ENV_LOG).ok();
    let log = Telemetry::new("roundhouse-desktop", directives.as_deref()).text_to(io::stderr);
    let (log, unopened) = match paths.map(open) {
        Some(Ok(file)) => (log.json_to(Arc::new(file)), None),
        Some(Err(e)) => (log, Some(e)),
        None => (log, None),
    };
    if let Err(e) = log.start() {
        eprintln!("couldn't start the log: {e}");
    }
    if let Some(error) = unopened {
        tracing::warn!(name: "log.unopened", %error, "Couldn't open the log's file, so it's on stderr alone");
    }
}

fn open(paths: &Paths) -> io::Result<File> {
    private_files::create_dir_all(&paths.data_dir)?;
    telemetry_sdk::move_aside_if_long(&paths.app_log);
    private_files::file_options().create(true).append(true).open(&paths.app_log)
}
