use std::time::Instant;

use protocol::client::switches::{HubSwitchesClient, SetOutcome, Switch, Switches};
use protocol::client_to_hub::RPC_TIMEOUT;

use super::lists::List;
use crate::{ClientError, Connection, Result};

impl List for Switches {
    type Change = Self;

    fn read(client: rrpc::Client) -> rrpc::Read<Self, Self> {
        HubSwitchesClient::new(client).current()
    }
}

impl Connection {
    /// Read switch values and revisions from the switch subscription.
    pub fn set_switch(&self, setting: Switch, on: bool) -> Result<SetOutcome> {
        self.set_switch_until(setting, on, Instant::now() + RPC_TIMEOUT)
    }

    pub(crate) fn set_switch_until(&self, setting: Switch, on: bool, deadline: Instant) -> Result<SetOutcome> {
        if self.is_disconnected() {
            return Err(rrpc::Error::Disconnected.into());
        }
        let client = self.application_client().ok_or(rrpc::Error::Unsupported)?;
        let mut attempt = self.inner.lasting.lock().recorder.begin::<Switch>(false);
        let call = HubSwitchesClient::new(client.clone()).set(setting, on).until(deadline);
        call.enqueue().and_then(rrpc::CommandReply::wait).map_err(ClientError::from).inspect_err(|error| {
            if let Some(attempt) = &mut attempt {
                attempt.failed(error);
            }
        })
    }
}

#[cfg(test)]
#[test]
fn a_missing_application_method_sends_nothing() {
    use protocol::client::v7::ClientToHub;

    use super::queries::{Peer, control_pipe};

    let (connection, control) = control_pipe("phone");
    assert!(connection.set_switch(Switch::AutomaticUpdates, true).unwrap_err().is_unsupported());

    let (send, requests) = flume::unbounded();
    let mut spec = ClientToHub::spec();
    spec.methods.retain(|m| m.name != "HubSwitches.set");
    let client = rrpc::Client::new(spec, Peer(send));
    connection.use_client_seven(client, |_| panic!("unexpected read")).unwrap();
    assert!(connection.set_switch(Switch::AutomaticUpdates, true).unwrap_err().is_unsupported());
    assert!(requests.is_empty());
    assert!(control.try_iter().all(|r| matches!(r, protocol::client::ClientRequest::Hello(_))));
}
