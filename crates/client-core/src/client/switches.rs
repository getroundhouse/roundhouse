use std::time::Instant;

use protocol::client::switches::{HubSwitchesClient, SetOutcome, Switch, Switches};
use protocol::client::{ErrorCode, admin};
use protocol::client_to_hub::RPC_TIMEOUT;
use protocol::model::Rev;

use super::lists::List;
use crate::{ClientError, Connection, Result};

impl List for Switches {
    type Change = Self;

    fn read(client: rrpc::Client) -> rrpc::Read<Self, Self> {
        HubSwitchesClient::new(client).current()
    }
}

impl Connection {
    /// The saved preference and its revision, or None if this hub does not offer the switch.
    pub fn set_switch(&self, setting: Switch, on: bool) -> Result<Option<(bool, Rev)>> {
        self.set_switch_until(setting, on, Instant::now() + RPC_TIMEOUT)
    }

    pub(crate) fn set_switch_until(&self, setting: Switch, on: bool, deadline: Instant) -> Result<Option<(bool, Rev)>> {
        if self.is_disconnected() {
            return Err(ClientError::Disconnected);
        }
        let Some(client) = self.application_client() else {
            // Goes at client protocol 7. Never retry on control after an uncertain Client 7 edit.
            return match self.call(admin::HubConfigure { settings: setting.change(on) }) {
                Ok(settings) => Ok(Switches::from(&settings).value(setting).map(|value| (value, settings.rev))),
                Err(ClientError::Api(e)) if e.code == ErrorCode::Unavailable => Ok(None),
                Err(e) => Err(e),
            };
        };
        let mut attempt = self.inner.lasting.lock().recorder.begin::<admin::HubConfigure>(false);
        let call = HubSwitchesClient::new(client.clone()).set(setting, on).until(deadline).with_reply();
        let answer = call.enqueue().and_then(rrpc::Pending::wait).map_err(ClientError::from).inspect_err(|error| {
            if let Some(attempt) = &mut attempt {
                attempt.failed(error);
            }
        })?;
        // A close after the receipt cannot undo the save.
        match (answer.value, answer.revision) {
            (SetOutcome::Saved | SetOutcome::Unchanged, Some(rev)) => Ok(Some((on, Rev::new(rev)))),
            (SetOutcome::Unavailable, None) => Ok(None),
            _ => Err(rrpc::Error::Malformed.into()),
        }
    }
}

#[cfg(test)]
#[test]
fn a_missing_application_method_cannot_fall_back_to_a_patch_on_control() {
    use protocol::client::ClientRequest;
    use protocol::client_to_hub::ClientToHub;

    use super::queries::{Peer, control_pipe};

    let (connection, control) = control_pipe("phone");
    // Use a method table with only Projects, leaving control available on the same client.
    let (send, requests) = flume::unbounded();
    let client = ClientToHub::client(Peer(send));
    connection.use_client_seven(client, |_| panic!("unexpected read")).unwrap();
    assert!(connection.set_switch(Switch::AutomaticUpdates, true).unwrap_err().is_unsupported());
    assert!(requests.is_empty());
    assert!(!control.try_iter().any(|r| matches!(r, ClientRequest::HubConfigure(_))));
}
