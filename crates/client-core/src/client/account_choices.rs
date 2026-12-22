use std::time::Instant;

use protocol::client::accounts::{AgentAccountsClient, Choice, ChoiceOutcome};
use protocol::client::{ApiError, ErrorCode};
use protocol::client_to_hub::RPC_TIMEOUT;
use protocol::model::{AccountId, AgentKind, Reserve};

use super::{ClientError, Connection, Reply, Result};
use crate::Hub;

impl Hub {
    pub fn choose_default(&self, agent: AgentKind, choice: Choice) -> Reply<()> {
        let deadline = Instant::now() + RPC_TIMEOUT;
        self.start(move |connection| connection.choose::<Choice>(deadline, |api| api.set_default(agent, choice)))
    }

    pub fn set_reserve(&self, account: AccountId, reserve: Option<Reserve>) -> Reply<()> {
        let deadline = Instant::now() + RPC_TIMEOUT;
        self.start(move |connection| connection.reserve_until(account, reserve, deadline))
    }
}

impl Connection {
    pub fn set_account_default(&self, agent: AgentKind, choice: Choice) -> Result<()> {
        self.choose::<Choice>(Instant::now() + RPC_TIMEOUT, |api| api.set_default(agent, choice))
    }

    pub fn set_reserve(&self, account: AccountId, reserve: Option<Reserve>) -> Result<()> {
        self.reserve_until(account, reserve, Instant::now() + RPC_TIMEOUT)
    }

    fn reserve_until(&self, account: AccountId, reserve: Option<Reserve>, deadline: Instant) -> Result<()> {
        self.choose::<Reserve>(deadline, |api| api.set_reserve(account, reserve.map(Reserve::percent)))
    }

    fn choose<R>(
        &self,
        deadline: Instant,
        call: impl FnOnce(AgentAccountsClient) -> rrpc::Command<ChoiceOutcome>,
    ) -> Result<()> {
        if self.is_disconnected() {
            return Err(rrpc::Error::Disconnected.into());
        }
        let client = self.application_client().ok_or(rrpc::Error::Unsupported)?;
        let mut attempt = self.lasting().recorder.begin::<R>(false);
        let call = call(AgentAccountsClient::new(client.clone())).until(deadline);
        call.enqueue()
            .and_then(rrpc::CommandReply::wait)
            .map_err(ClientError::from)
            .and_then(|answer| match answer {
                ChoiceOutcome::Saved => Ok(()),
                ChoiceOutcome::Invalid(reason) => Err(ApiError::new(ErrorCode::InvalidRequest, reason).into()),
                ChoiceOutcome::Missing(reason) => Err(ApiError::new(ErrorCode::NotFound, reason).into()),
                ChoiceOutcome::Conflict(reason) => Err(ApiError::new(ErrorCode::Conflict, reason).into()),
            })
            .inspect_err(|error| {
                if let Some(attempt) = &mut attempt {
                    attempt.failed(error);
                }
            })
    }
}

#[cfg(test)]
#[test]
fn missing_methods_never_send_the_choice_on_the_control_connection() {
    use protocol::client::ClientRequest;
    use protocol::client::v7::ClientToHub;

    use super::queries::{Peer, control_pipe};

    let (connection, control) = control_pipe("phone");
    let check = || {
        let agent = AgentKind::Claude;
        for choice in [Choice::Automatic, Choice::Account("work".into())] {
            assert!(connection.set_account_default(agent, choice).unwrap_err().is_unsupported());
        }
        assert!(connection.set_reserve("work".into(), None).unwrap_err().is_unsupported());
    };
    check();
    let (send, requests) = flume::unbounded();
    let mut spec = ClientToHub::spec();
    spec.methods.retain(|m| !m.name.starts_with("AgentAccounts."));
    let client = rrpc::Client::new(spec, Peer(send));
    connection.use_client_seven(client, |_| panic!("unexpected read")).unwrap();
    check();
    assert!(requests.is_empty());
    assert!(control.try_iter().all(|r| matches!(r, ClientRequest::Hello(_))));
}
