use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

use protocol::paths::{cli_file, daemon_version_line, worker_version_line};

use super::unpacking::{UnpackError, unpack};

#[derive(Debug, thiserror::Error)]
pub(super) enum PlaceError {
    #[error(transparent)]
    Unpack(#[from] UnpackError),
    #[error("couldn't run the release's {program}: {source}")]
    Run { program: String, source: io::Error },
    #[error("the release's daemon didn't show it's that release: {0}")]
    Daemon(io::Error),
    #[error("the release's worker didn't show it's that release: {0}")]
    Worker(io::Error),
    #[error("the release couldn't place itself: {0}")]
    NotPlaced(String),
}

pub(super) fn place(archive: &Path, version: &str, into: &Path) -> Result<(), PlaceError> {
    let release = unpack(archive, into)?;
    process::check_version(&release.daemon.program(), &daemon_version_line(version)).map_err(PlaceError::Daemon)?;
    process::check_version(&release.daemon.worker(), &worker_version_line(version)).map_err(PlaceError::Worker)?;
    // It finds where to place itself from the environment, which is this hub's, as the service gave it.
    output_of(Command::new(release.cli).args(["hub", "place"]), &cli_file())?;
    Ok(())
}

fn output_of(command: &mut Command, program: &str) -> Result<String, PlaceError> {
    process::without_window(command);
    // Each was just unpacked.
    let ran = process::run_once_not_busy(|| command.stdin(Stdio::null()).output());
    let output = ran.map_err(|source| PlaceError::Run { program: program.to_owned(), source })?;
    if !output.status.success() {
        let said = String::from_utf8_lossy(&output.stderr).trim().to_owned();
        return Err(PlaceError::NotPlaced(format!("{program} {}: {said}", output.status)));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}
