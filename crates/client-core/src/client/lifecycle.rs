use std::time::{Duration, Instant};

use protocol::client::hub::HubClient;
use protocol::client::{ErrorCode, HubStatus, admin};

use super::{ClientError, Connection, Result, hub_is_missing};

/// Longer than a hub waits for a stuck worker, which is 15 seconds.
const STOP_TIMEOUT: Duration = Duration::from_secs(30);

impl Connection {
    pub fn hub_status(&self) -> Result<HubStatus> {
        let Some(client) = self.application_client() else {
            return self.call(admin::HubStatus);
        };
        Ok(HubClient::new(client.clone()).inspect().enqueue()?.wait()?)
    }

    pub fn hub_shutdown(&self) -> Result<()> {
        let result = if let Some(client) = self.application_client() {
            HubClient::new(client.clone()).shutdown().enqueue().and_then(rrpc::Pending::wait).map_err(Into::into)
        } else {
            self.call(admin::HubShutdown)
        };
        self.stopping(result)
    }

    /// A hub that stopping would cut something off refuses with Conflict.
    pub fn hub_shutdown_if_idle(&self) -> Result<()> {
        self.stopping(self.call(admin::HubShutdownIfIdle))
    }

    fn request_restart(&self) -> Result<()> {
        let result = if let Some(client) = self.application_client() {
            HubClient::new(client.clone()).restart().enqueue().and_then(rrpc::Pending::wait).map_err(Into::into)
        } else {
            self.call(admin::HubRestart)
        };
        self.stopping(result)
    }

    /// A local caller can check the lock if the hub exits before replying. A lost relay proves nothing.
    fn stopping(&self, result: Result<()>) -> Result<()> {
        match result {
            Err(e) if self.hub_on_this_machine() && hub_is_missing(&e) => Ok(()),
            other => other,
        }
    }

    pub fn stop_hub(&self) -> Result<()> {
        self.hub_shutdown()?;
        wait_for_exit(self)
    }

    /// An update can hand over to another build only after the current process releases its lock.
    pub fn restart_and_wait(&self) -> Result<()> {
        self.request_restart()?;
        wait_for_exit(self)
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
    connection.request_restart()?;
    let exited = setups == 0 && exited_within(connection, STOP_TIMEOUT);
    Ok(if exited { Restart::Exited } else { Restart::Finishing })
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
