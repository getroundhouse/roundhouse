//! Stands in for a worker an earlier build left listening on a socket, which this build's `worker --attach` reaches.
//! Run as `earlier_worker <daemon> --workspaces-root … --state-dir … --clones-dir …`.

#[cfg(unix)]
fn main() -> anyhow::Result<()> {
    unix::main()
}

#[cfg(not(unix))]
fn main() -> anyhow::Result<()> {
    anyhow::bail!("a worker listens only where there are Unix sockets")
}

#[cfg(unix)]
mod unix {
    use std::io::{ErrorKind, Read, Write};
    use std::net::Shutdown;
    use std::os::unix::net::UnixListener;
    use std::os::unix::process::CommandExt as _;
    use std::path::PathBuf;
    use std::process::{ChildStdin, ChildStdout, Command, Stdio};
    use std::time::Duration;

    use anyhow::Context;

    pub(super) fn main() -> anyhow::Result<()> {
        let mut args = std::env::args_os().skip(1);
        let daemon = PathBuf::from(args.next().context("the daemon to run the worker with")?);
        let given: Vec<_> = args.collect();
        let state_dir = given
            .iter()
            .position(|arg| arg == "--state-dir")
            .and_then(|at| given.get(at + 1))
            .map(PathBuf::from)
            .context("--state-dir")?;
        std::fs::create_dir_all(&state_dir)?;
        // So the socket is named relative to it, as an earlier build's was, since the whole path can be too long for a
        // socket.
        std::env::set_current_dir(&state_dir)?;
        // Leading its own process group, as an earlier build's did, which is how its provider ends it.
        let mut worker = Command::new(daemon)
            .arg("worker")
            .arg("--stdio")
            .args(&given)
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let (to_worker, from_worker) = worker.stdin.take().zip(worker.stdout.take()).context("the worker's pipes")?;
        let listener = UnixListener::bind(protocol::paths::WORKER_SOCKET_FILE)?;
        std::thread::spawn(move || serve(&listener, to_worker, from_worker));

        worker.wait()?;
        let _ = std::fs::remove_file(protocol::paths::WORKER_SOCKET_FILE);
        Ok(())
    }

    /// The longest the relay from the hub waits in one read. On a Mac, the hub's side closing for writing sometimes
    /// marks the end of the stream here without waking a thread already blocked reading it. Reading again finds the
    /// end, rather than waiting until the hub kills what it reached the worker through.
    const READ_AGAIN_AFTER: Duration = Duration::from_millis(100);

    fn serve(listener: &UnixListener, mut to_worker: ChildStdin, mut from_worker: ChildStdout) -> std::io::Result<()> {
        let (hub, _) = listener.accept()?;
        let mut from_hub = hub.try_clone()?;
        from_hub.set_read_timeout(Some(READ_AGAIN_AFTER))?;
        // Dropping the worker's stdin once the hub has gone closes it, as a hub that goes does.
        std::thread::spawn(move || relay(&mut from_hub, &mut to_worker));
        relay(&mut from_worker, &mut &hub)?;
        hub.shutdown(Shutdown::Write)
    }

    fn relay(from: &mut impl Read, to: &mut impl Write) -> std::io::Result<()> {
        let mut buffer = vec![0; 64 * 1024];
        loop {
            let read = match from.read(&mut buffer) {
                // Only the hub's side has a timeout, as `READ_AGAIN_AFTER` says.
                Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => continue,
                read => read?,
            };
            match read {
                0 => return Ok(()),
                read => {
                    to.write_all(&buffer[..read])?;
                    to.flush()?;
                }
            }
        }
    }
}
