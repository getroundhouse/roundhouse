use std::path::Path;
use std::process::Stdio;

use process::Environment;
use protocol::dialing::WorkerTicket;
use protocol::model::InstanceId;
use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

use super::launching::Dropped;
use super::provider::LocalConfig;
use crate::ProviderError;

/// The ticket goes on stdin rather than in the arguments, which any user on the machine can read, or the environment,
/// which would reach everything the worker starts.
pub(super) async fn start_dialing(
    config: &LocalConfig,
    dropped: &Dropped,
    folders: Option<super::LocalFolders>,
    environment: &Environment,
    instance_id: &InstanceId,
    state_dir: &Path,
    ticket: &WorkerTicket,
) -> Result<(), ProviderError> {
    let failed = |e: std::io::Error| ProviderError::io("starting the worker", e);
    let log = protocol::paths::worker_log(&config.worker_logs_dir, instance_id);
    if let Some(dir) = log.parent() {
        std::fs::create_dir_all(dir).map_err(|e| ProviderError::io(format!("creating {}", dir.display()), e))?;
    }
    let mut command = tokio::process::Command::new(&config.worker_exe);
    command.args(["worker", "--ticket", "-", "--detach"]);
    if let Some(file) = &config.hub_address_file {
        command.arg("--hub-address-file").arg(file);
    }
    environment.apply(command.as_std_mut());
    let (workspaces, clones) = match &folders {
        Some(folders) => (&folders.workspaces, &folders.clones),
        None => (&config.workspaces_root, &config.clones_dir),
    };
    command
        .arg("--log")
        .arg(&log)
        .arg("--workspaces-root")
        .arg(workspaces)
        .arg("--state-dir")
        .arg(state_dir)
        .arg("--clones-dir")
        .arg(clones)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .kill_on_drop(true);
    let mut child = command.spawn().map_err(failed)?;
    let (stdin, stderr) = (child.stdin.take(), child.stderr.take());
    let mut launcher = dropped.launcher(instance_id, child);
    if let Some(mut stdin) = stdin {
        stdin.write_all(ticket.line_for_stdin().as_bytes()).await.map_err(failed)?;
    }
    let mut said = Vec::new();
    let saying = async {
        match stderr {
            Some(mut stderr) => stderr.read_to_end(&mut said).await,
            None => Ok(0),
        }
    };
    let (exited, _) = tokio::try_join!(launcher.exited(), saying).map_err(failed)?;
    if exited.success() {
        return Ok(());
    }
    let why = format!("the worker exited with {exited}: {}", String::from_utf8_lossy(&said).trim());
    Err(failed(std::io::Error::other(why)))
}
