use std::sync::Arc;

use parking_lot::Mutex;
use protocol::capability::Report;
use protocol::capability::account::Limit;
use protocol::client::ApiError;
use protocol::model::{AccountId, AgentAccount, LimitWindow, SessionId, UsageLimit, WorkspaceId};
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

pub(super) fn the_week() -> UsageLimit {
    UsageLimit {
        window: LimitWindow::SevenDays,
        model: None,
        used_percent: 4,
        resets_at_ms: Some(4_102_444_800_000),
        heard_at_ms: None,
    }
}

pub(super) fn without_when(limits: &[UsageLimit]) -> Vec<UsageLimit> {
    limits.iter().map(|limit| UsageLimit { heard_at_ms: None, ..limit.clone() }).collect()
}

pub(super) async fn a_turn_hearing(hub: &Arc<Hub>, asked: &Asked, chat: &SessionId, limits: Vec<UsageLimit>) {
    a_turn(hub, asked, chat, Prompt::new("go"), None).await;
    if !limits.is_empty() {
        let limits = limits.iter().map(Limit::of).collect();
        the_agent_reports(hub, asked, chat, Report::Limits { limits, every_models_week: false }).await;
    }
}

#[derive(Debug)]
pub(super) struct Observed {
    pub(super) id: AccountId,
    pub(super) identity: protocol::model::AccountIdentity,
    pub(super) limits: Vec<UsageLimit>,
}

pub(super) fn observed(hub: &Hub, id: &AccountId) -> Observed {
    let identity = hub.observations.value_of::<AccountIdentity>(id).unwrap_or_default();
    let kept = hub.observations.value_of::<AccountLimits>(id).unwrap_or_default();
    let limits = kept.iter().filter_map(crate::hub::accounts::for_the_records_feed).collect();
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
