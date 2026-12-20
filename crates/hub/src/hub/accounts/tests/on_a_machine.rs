use std::sync::Arc;

use parking_lot::Mutex;
use protocol::capability::Report;
use protocol::client::ApiError;
use protocol::fixtures::limits::share;
use protocol::model::limits::{A_WEEK, Limit};
use protocol::model::{AccountId, AgentAccount, SessionId, WorkspaceId};
use protocol::prompt::Prompt;

use crate::hub::Hub;
use crate::hub::observations::{AccountIdentity, AccountLimits};
use crate::hub::stand_in_workers::{Asked, TIMEOUT, a_turn, logged_in, the_agent_reports};

pub(super) type Machine = Arc<Mutex<Result<AgentAccount, ApiError>>>;

pub(super) fn on_a_machine(hub: &Hub, workspace: &WorkspaceId, asked: &Arc<Asked>, who: AgentAccount) -> Machine {
    let machine = Arc::new(Mutex::new(Ok(who)));
    let reads = machine.clone();
    logged_in(hub, workspace, asked, move |_| reads.lock().clone());
    machine
}

pub(super) fn the_week() -> Limit {
    share(A_WEEK, 4, 4_102_444_800_000)
}

pub(super) fn without_when(limits: &[Limit]) -> Vec<Limit> {
    limits.iter().map(|limit| Limit { heard_at_ms: None, ..limit.clone() }).collect()
}

pub(super) async fn a_turn_hearing(hub: &Arc<Hub>, asked: &Asked, chat: &SessionId, limits: Vec<Limit>) {
    a_turn(hub, asked, chat, Prompt::new("go"), None).await;
    if !limits.is_empty() {
        the_agent_reports(hub, asked, chat, Report::AccountLimits { limits, complete: false, gone: Vec::new() }).await;
    }
}

#[derive(Debug)]
pub(super) struct Observed {
    pub(super) id: AccountId,
    pub(super) identity: protocol::model::AccountIdentity,
    pub(super) limits: Vec<Limit>,
}

pub(super) fn observed(hub: &Hub, id: &AccountId) -> Observed {
    let identity = hub.observations.value_of::<AccountIdentity>(id).unwrap_or_default();
    let limits = hub.observations.value_of::<AccountLimits>(id).unwrap_or_default();
    Observed { id: id.clone(), identity, limits }
}

pub(super) async fn named(hub: &Hub, chat: &SessionId, holds: impl Fn(&Observed) -> bool) -> Observed {
    let named = || {
        let named = hub.store.get_session(chat).unwrap().session.account;
        let recorded = named.as_ref().filter(|id| hub.store.account(id).unwrap().is_some());
        let account = recorded.map(|id| observed(hub, id));
        account.filter(&holds).ok_or_else(|| format!("the chat names {named:?}"))
    };
    waiting::task::until_ok(TIMEOUT, named).await
}
