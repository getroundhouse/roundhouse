use std::fmt::Write as _;
use std::fs::File;
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};

use protocol::model::WorkerTarget;
use providers::WorkerBinary;
use serde::Deserialize;
use tracing::error;

#[derive(Clone, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct WorkerEntry {
    target: WorkerTarget,
    path: PathBuf,
}

/// One whose file can't be read is left out, and says why, so a provider that needs it says the hub has no worker for
/// its target rather than get a path that isn't there.
pub(super) fn with_checksums(entries: Vec<WorkerEntry>) -> Vec<WorkerBinary> {
    let mut builds = Vec::new();
    for WorkerEntry { target, path } in entries {
        match sha256(&path) {
            Ok(sha256) => {
                builds.push(WorkerBinary { target, path: path.to_string_lossy().into_owned(), sha256 });
            }
            Err(e) => {
                error!(
                    name: "worker.build_unreadable",
                    %target,
                    path = %path.display(),
                    error = %e,
                    "Leaving out a worker build that can't be read"
                );
            }
        }
    }
    builds
}

fn sha256(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buffer = vec![0; 1 << 16];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hash.update(&buffer[..read]);
    }
    let mut hex = String::with_capacity(64);
    for byte in hash.finish().as_ref() {
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(hex)
}
