use std::io;
use std::time::Duration;

use microsandbox::sandbox::{ExecOutput, SandboxStatus};
use microsandbox::{MicrosandboxError, Sandbox};
use providers::ProviderError;

use crate::guest;
use crate::provider::failed;

/// How long before a sandbox that's on its way up or down is looked at again, which is as long as the library waits
/// between its own looks.
const LOOKED_AT_AGAIN_AFTER: Duration = Duration::from_millis(100);

/// What state microsandbox has the sandbox in, from what it keeps of it, without asking the sandbox.
pub(crate) async fn status(sandbox: &Sandbox) -> Result<SandboxStatus, ProviderError> {
    sandbox.status().await.map_err(|e| failed("reading the sandbox's state", &e))
}

/// The sandbox, running. One that isn't running is started detached, so its VM outlives the provider. Left stopped, the
/// library would start it at the first command run in it, as a run that ends with the provider.
#[expect(clippy::disallowed_methods, reason = "the pace between looks at a sandbox that's on its way up or down")]
pub(crate) async fn running(sandbox: Sandbox) -> Result<Sandbox, ProviderError> {
    loop {
        if status(&sandbox).await? == SandboxStatus::Running {
            return Ok(sandbox);
        }
        match Sandbox::start_detached(sandbox.name()).await {
            Ok(started) => return Ok(started),
            // On its way up or down, so there's nothing to start yet.
            Err(MicrosandboxError::SandboxStillRunning(_)) => {}
            Err(e) => return Err(failed("starting the sandbox", &e)),
        }
        tokio::time::sleep(LOOKED_AT_AGAIN_AFTER).await;
    }
}

/// Fails as `what` failing, with what the script wrote to stderr last.
pub(crate) async fn run(
    sandbox: &Sandbox,
    what: &str,
    script: &str,
    within: Option<Duration>,
) -> Result<String, ProviderError> {
    run_given(sandbox, what, script, Vec::new(), within).await
}

/// As [`run`], with `given` in the script's environment, which is where a script reads anything the hub said, so none
/// of that is ever part of a script's text.
pub(crate) async fn run_given(
    sandbox: &Sandbox,
    what: &str,
    script: &str,
    given: Vec<(String, String)>,
    within: Option<Duration>,
) -> Result<String, ProviderError> {
    let output = sandbox
        .shell_with(script, |exec| {
            let exec = exec.envs(given);
            match within {
                Some(within) => exec.timeout(within),
                None => exec,
            }
        })
        .await
        .map_err(|e| failed(what, &e))?;
    said(what, &output)
}

/// Runs the worker with `args` in `sandbox`, as the worker's user with what a login gives it if `as_its_user`, and as
/// root otherwise.
pub(crate) async fn run_worker(
    sandbox: &Sandbox,
    what: &str,
    args: Vec<String>,
    as_its_user: bool,
) -> Result<String, ProviderError> {
    let output = sandbox
        .exec_with(guest::WORKER, |exec| {
            let exec = exec.args(args);
            if as_its_user { exec.user(guest::USER).envs(guest::worker_env()) } else { exec }
        })
        .await
        .map_err(|e| failed(what, &e))?;
    said(what, &output)
}

fn said(what: &str, output: &ExecOutput) -> Result<String, ProviderError> {
    if output.status().success {
        return Ok(String::from_utf8_lossy(output.stdout_bytes()).into_owned());
    }
    let stderr = String::from_utf8_lossy(output.stderr_bytes());
    let lines: Vec<&str> = stderr.trim().lines().collect();
    let last = lines[lines.len().saturating_sub(5)..].join("\n");
    Err(ProviderError::io(what, io::Error::other(format!("it exited {}: {last}", output.status().code))))
}

/// Something else could take it before the sandbox does, which fails making the sandbox, and a make that's asked again
/// picks another.
pub(crate) fn free_udp_port() -> Result<u16, ProviderError> {
    let socket = std::net::UdpSocket::bind(("127.0.0.1", 0))
        .map_err(|e| ProviderError::io("finding a free UDP port to forward", e))?;
    socket.local_addr().map(|addr| addr.port()).map_err(|e| ProviderError::io("finding a free UDP port to forward", e))
}

pub(crate) async fn forwarded_port(sandbox: &Sandbox) -> Result<u16, ProviderError> {
    let config = sandbox.config().await.map_err(|e| failed("reading the sandbox's ports", &e))?;
    let forwarded = config.local_spec().and_then(|spec| {
        spec.network.ports.iter().find(|port| {
            port.guest_port == guest::WORKER_PORT && port.protocol == microsandbox::sandbox::PortProtocol::Udp
        })
    });
    forwarded.map(|port| port.host_port).ok_or_else(|| {
        let why = format!(
            "no UDP port is forwarded to the worker's port {}, so it was made by an older provider",
            guest::WORKER_PORT
        );
        ProviderError::io("starting the worker", io::Error::other(why))
    })
}
