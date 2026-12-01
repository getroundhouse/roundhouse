use std::path::Path;
use std::time::{Duration, Instant};

use protocol::client::{ErrorCode, HubStatus, admin};

use super::{ClientError, Connection, Result, hub_is_missing};

/// Longer than a hub waits for a stuck worker, which is 15 seconds.
const STOP_TIMEOUT: Duration = Duration::from_secs(30);

/// A connection that doesn't say hello, so it works across a protocol break, when [`Connection::connect`] is refused.
/// It can only see the hub and stop it, since those requests never change.
pub struct HubAdmin {
    connection: Connection,
}

impl HubAdmin {
    pub fn connect(socket: &Path) -> Result<Self> {
        Ok(Self { connection: Connection::open(socket)? })
    }

    /// Uses a `connection` that hasn't said hello, for a hub dialed another way than by its socket.
    #[must_use]
    pub fn over(connection: Connection) -> Self {
        Self { connection }
    }

    pub fn status(&self) -> Result<HubStatus> {
        self.connection.hub_status()
    }

    pub fn restart(self) -> Result<Restart> {
        restart_hub(&self.connection)
    }

    /// Returns once the hub has exited and let go of its lock, so a new one can start straight away.
    pub fn stop(self) -> Result<()> {
        self.connection.hub_shutdown()?;
        wait_for_exit(&self.connection)
    }
}

fn wait_for_exit(connection: &Connection) -> Result<()> {
    if exited_within(connection, STOP_TIMEOUT) {
        Ok(())
    } else {
        Err(ClientError::Unexpected(format!("the hub didn't stop within {STOP_TIMEOUT:?}")))
    }
}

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Restart {
    Exited,
    /// It goes by itself once what it waits for is done, such as a setup script, which closes this connection.
    Finishing,
}

/// Stops nothing: the workers carry on with their agents, for the next hub. Only a hub whose status says
/// [`HubStatus::keeps_workers`] knows how. It waits first for a setup script that's running, so with one, this returns
/// at once.
pub fn restart_hub(connection: &Connection) -> Result<Restart> {
    let setups = connection.hub_status()?.running_setups;
    match connection.call(admin::HubRestart) {
        Err(e) if hub_is_missing(&e) => {}
        other => other?,
    }
    let exited = setups == 0 && exited_within(connection, STOP_TIMEOUT);
    Ok(if exited { Restart::Exited } else { Restart::Finishing })
}

/// A hub that has already gone isn't an error.
pub fn stop_hub(socket: &Path) -> Result<()> {
    stop_hub_by(|| HubAdmin::connect(socket))
}

pub fn stop_hub_by(connect: impl FnOnce() -> Result<HubAdmin>) -> Result<()> {
    match connect() {
        Ok(hub) => hub.stop(),
        Err(e) if hub_is_missing(&e) => Ok(()),
        Err(e) => Err(e),
    }
}

/// Stops the hub on `socket` only if it's still the one with this `pid`, such as one someone was asked about. Another
/// hub there, or none, isn't an error.
pub fn stop_hub_if_still(socket: &Path, pid: u32) -> Result<()> {
    stop_hub_if_still_by(|| HubAdmin::connect(socket), pid)
}

pub fn stop_hub_if_still_by(connect: impl FnOnce() -> Result<HubAdmin>, pid: u32) -> Result<()> {
    let hub = match connect() {
        Ok(hub) => hub,
        Err(e) if hub_is_missing(&e) => return Ok(()),
        Err(e) => return Err(e),
    };
    if hub.status()?.pid == pid { hub.stop() } else { Ok(()) }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IdleStop {
    Stopped,
    /// It carries on, and so does this connection.
    Busy,
}

/// The hub decides as it stops, so a prompt sent after the client last saw it idle isn't cut off. Asked on the client's
/// own connection, since the hub counts a request on any other as one it would cut off.
pub fn stop_hub_if_idle(connection: &Connection) -> Result<IdleStop> {
    match connection.hub_shutdown_if_idle() {
        Ok(()) => wait_for_exit(connection).map(|()| IdleStop::Stopped),
        Err(ClientError::Api(e)) if e.code == ErrorCode::Conflict => Ok(IdleStop::Busy),
        Err(e) => Err(e),
    }
}
