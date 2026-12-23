use protocol::client::switches::{HubSwitchesClient, SetOutcome, Switch};

use crate::{Connection, Result};

impl Connection {
    /// Read switch values and revisions from the switch subscription.
    pub fn set_switch(&self, setting: Switch, on: bool) -> Result<SetOutcome> {
        Ok(self.send(|api: HubSwitchesClient| api.set(setting, on)).wait()?)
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
