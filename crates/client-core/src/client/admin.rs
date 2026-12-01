//! What a client can do with a hub of any version.

use std::path::Path;
use std::time::{Duration, Instant};

use protocol::client::{ErrorCode, HubStatus, admin};

use super::{ClientError, Connection, Result, hub_is_missing};

/// Longer than a hub waits for a stuck worker, which is 15 seconds.
const STOP_TIMEOUT: Duration = Duration::from_secs(30);

/// A connection that doesn't say hello, so it works across a real protocol break, when [`Connection::connect`]
/// gets refused. All it can do is see the hub and stop it, which is what those requests never changing buys.
pub struct HubAdmin {
    connection: Connection,
}

impl HubAdmin {
    pub fn connect(socket: &Path) -> Result<Self> {
        Ok(Self { connection: Connection::open(socket)? })
    }

    /// Administers the hub `connection` reaches, which hasn't said hello, as `local-hub` has it for one it dials another
    /// way than by the socket.
    #[must_use]
    pub fn over(connection: Connection) -> Self {
        Self { connection }
    }

    pub fn status(&self) -> Result<HubStatus> {
        self.connection.hub_status()
    }

    /// Restarts the hub, as [`restart_hub`] says, on a connection of its own, as the app does on its link's thread so
    /// the link connects again only once the hub has gone.
    pub fn restart(self) -> Result<Restart> {
        restart_hub(&self.connection)
    }

    /// Stops the hub and its agents, and returns once it has exited. A hub holds this connection open
    /// until then, and only after it has let go of its lock, so a new one can start straight away.
    pub fn stop(self) -> Result<()> {
        self.connection.hub_shutdown()?;
        wait_for_exit(&self.connection)
    }
}

/// Returns once the hub this client asked to stop has exited, which closes the connection.
fn wait_for_exit(connection: &Connection) -> Result<()> {
    if exited_within(connection, STOP_TIMEOUT) {
        Ok(())
    } else {
        Err(ClientError::Unexpected(format!("the hub didn't stop within {STOP_TIMEOUT:?}")))
    }
}

/// Whether the hub this client asked to go has exited within `wait`, which closes the connection.
#[expect(
    clippy::disallowed_methods,
    reason = "the pace a client looks again whether the hub it asked to stop has closed the connection"
)]
fn exited_within(connection: &Connection, wait: Duration) -> bool {
    let deadline = Instant::now() + wait;
    while !connection.is_disconnected() {
        if Instant::now() >= deadline {
            return false;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    connection.hub_has_gone(deadline)
}

/// What came of asking a hub to restart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restart {
    /// It has exited, so the next client to connect starts the next hub.
    Exited,
    /// It's still finishing what it waits for first, such as a setup script, and goes by itself once that's done,
    /// which closes this connection. Meanwhile it carries on as before.
    Finishing,
}

/// Restarts the hub this client is connected to, which stops nothing: its workers carry on with their agents, for the
/// next hub to connect to again. Only a hub whose status says [`HubStatus::keeps_workers`] knows how. It first waits for
/// a setup script that's running, so with one running this returns at once, and otherwise once the hub has exited,
/// unless something still holds it up after as long as a hub gets to stop, such as another client's request.
pub fn restart_hub(connection: &Connection) -> Result<Restart> {
    let setups = connection.hub_status()?.running_setups;
    match connection.call(admin::HubRestart) {
        // The hub did what was asked before its reply got out.
        Err(e) if hub_is_missing(&e) => {}
        other => other?,
    }
    let exited = setups == 0 && exited_within(connection, STOP_TIMEOUT);
    Ok(if exited { Restart::Exited } else { Restart::Finishing })
}

/// Stops whichever hub is at this socket, and returns once it has exited. A hub that has already gone is what
/// was wanted, so that isn't an error.
pub fn stop_hub(socket: &Path) -> Result<()> {
    stop_hub_by(|| HubAdmin::connect(socket))
}

/// Stops the hub `connect` reaches, as [`stop_hub`] does the one at a socket.
pub fn stop_hub_by(connect: impl FnOnce() -> Result<HubAdmin>) -> Result<()> {
    match connect() {
        Ok(hub) => hub.stop(),
        Err(e) if hub_is_missing(&e) => Ok(()),
        Err(e) => Err(e),
    }
}

/// Stops the hub at this socket only if it's still the one with this `pid`, such as one someone was asked about, and
/// returns once it has exited. Another hub there, started since, is left alone, and one that has gone is what was
/// wanted, so neither is an error.
pub fn stop_hub_if_still(socket: &Path, pid: u32) -> Result<()> {
    stop_hub_if_still_by(|| HubAdmin::connect(socket), pid)
}

/// Stops the hub `connect` reaches only if it's still the one with this `pid`, as [`stop_hub_if_still`] does the one at
/// a socket.
pub fn stop_hub_if_still_by(connect: impl FnOnce() -> Result<HubAdmin>, pid: u32) -> Result<()> {
    let hub = match connect() {
        Ok(hub) => hub,
        Err(e) if hub_is_missing(&e) => return Ok(()),
        Err(e) => return Err(e),
    };
    if hub.status()?.pid == pid { hub.stop() } else { Ok(()) }
}

/// What came of asking a hub to stop if it's idle.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdleStop {
    /// It was idle, and has exited.
    Stopped,
    /// Something was running on it or using it after all, so it carries on, and so does this connection.
    Busy,
}

/// Stops the hub this client is connected to if that cuts nothing off, and returns once it has exited, or says it's
/// busy. The hub decides as it stops, so a prompt sent after the client last saw it idle isn't cut off. Asked on the
/// client's own connection, since the hub counts a request on any other as one it would cut off.
pub fn stop_hub_if_idle(connection: &Connection) -> Result<IdleStop> {
    match connection.hub_shutdown_if_idle() {
        Ok(()) => wait_for_exit(connection).map(|()| IdleStop::Stopped),
        Err(ClientError::Api(e)) if e.code == ErrorCode::Conflict => Ok(IdleStop::Busy),
        Err(e) => Err(e),
    }
}
