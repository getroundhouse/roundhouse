//! The line an agent hears its limits in doesn't name the account, so the hub learns which it is as each run starts:
//! from its record of a login it gave, or else from the worker.

use std::sync::{Arc, Weak};
use std::time::Duration;

use parking_lot::Mutex;
use protocol::client::ApiError;
use protocol::model::{AccountId, AgentAccount, AgentKind, RunId};
use tracing::{Instrument as _, debug, error};

use crate::hub::{Hub, LimitsTold, SessionKey};
use crate::spans;
use crate::worker_link::WorkerLinkId;

/// The pauses before asking a worker again which account its agent runs under. Until the worker can say, the chat goes
/// on naming the account the last run was under, which is nearly always the same one.
const RETRIES: [Duration; 4] =
    [Duration::from_secs(1), Duration::from_secs(2), Duration::from_secs(4), Duration::from_secs(8)];

/// The account of the chat's current run, as far as it's known.
#[derive(Default)]
pub(super) struct RunAccount(Arc<Mutex<Option<Hearing>>>);

/// A known account follows the run across reconnects. An outstanding lookup belongs to one connection.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct ReportedRun {
    pub(super) id: RunId,
    pub(super) agent: AgentKind,
    pub(super) link: Option<WorkerLinkId>,
}

struct Heard {
    told: LimitsTold,
    at_ms: i64,
}

enum Hearing {
    /// Only the newest it has heard meanwhile waits here.
    Asking(ReportedRun, Option<Heard>),
    /// `None` for a login that can't be told from another, whose limits aren't kept.
    Known(RunId, Option<AccountId>),
}

impl RunAccount {
    /// Off the chat's task, since the worker's answer takes a call to the agent's CLI.
    pub(super) fn started(&self, hub: &Arc<Hub>, chat: &SessionKey, run: ReportedRun) {
        self.ask(hub, chat, run, None);
    }

    /// If the worker couldn't say which account it is, it's asked again now.
    pub(super) async fn limits(&self, hub: &Arc<Hub>, chat: &SessionKey, run: ReportedRun, told: LimitsTold) {
        let heard = Heard { told, at_ms: hub.now_ms() };
        let known = match &mut *self.0.lock() {
            Some(Hearing::Known(of, account)) if *of == run.id => Some(account.clone()),
            Some(Hearing::Asking(of, waiting)) if *of == run => {
                *waiting = Some(heard);
                return;
            }
            Some(_) | None => None,
        };
        match known {
            Some(Some(account)) => hub.hear_limits(account, heard.told, heard.at_ms).await,
            Some(None) => {}
            None => self.ask(hub, chat, run, Some(heard)),
        }
    }

    fn ask(&self, hub: &Arc<Hub>, chat: &SessionKey, run: ReportedRun, heard: Option<Heard>) {
        *self.0.lock() = Some(Hearing::Asking(run, heard));
        let learning = Learning { account: Arc::downgrade(&self.0), hub: Arc::downgrade(hub), chat: chat.clone(), run };
        let span = spans::session(&chat.workspace_id, &chat.session_id);
        tokio::spawn(learning.learn().instrument(span));
    }
}

/// Holds neither the chat nor the hub open.
struct Learning {
    account: Weak<Mutex<Option<Hearing>>>,
    hub: Weak<Hub>,
    chat: SessionKey,
    run: ReportedRun,
}

impl Learning {
    #[expect(
        clippy::disallowed_methods,
        reason = "the pause before a worker that couldn't say which account the agent runs under is asked again"
    )]
    async fn learn(self) {
        let mut retries = RETRIES.iter();
        while let Some(hub) = self.wanted() {
            let e = match self.learn_once(&hub).await {
                Ok(()) => return,
                Err(e) => e,
            };
            debug!(name: "session.account_unknown", error = %e, "Couldn't learn which account the agent runs under");
            drop(hub);
            let Some(wait) = retries.next() else { break };
            tokio::time::sleep(*wait).await;
        }
        self.settle(None);
    }

    /// `None` once another report has replaced this lookup, or the chat or the hub has gone.
    fn wanted(&self) -> Option<Arc<Hub>> {
        let account = self.account.upgrade()?;
        let asking = matches!(&*account.lock(), Some(Hearing::Asking(of, _)) if *of == self.run);
        self.hub.upgrade().filter(|_| asking)
    }

    /// The worker can identify only the machine's login. The hub knows which login it gave the run.
    async fn learn_once(&self, hub: &Arc<Hub>) -> Result<(), ApiError> {
        let (id, run) = (self.chat.session_id.clone(), self.run.id);
        if let Some(given) = hub.blocking(move |store| store.run_login(&id, run)).await? {
            self.known(hub, Some(given)).await;
        } else if let Some(link) = self.run.link
            && let Some(account) = hub.account_of(&self.chat.workspace_id, self.run.agent, link).await?
        {
            let id = account.logged_in_as().cloned();
            if self.wanted().is_some() {
                self.file(hub, account).await;
            }
            self.known(hub, id).await;
        } else {
            self.settle(None);
        }
        Ok(())
    }

    async fn file(&self, hub: &Hub, account: AgentAccount) {
        let id = &self.chat.session_id;
        let filed = match hub.launched_under(id, account, hub.now_ms()).await {
            Ok(launched) if launched.session => hub.announce_session(id.clone()).await.map(drop),
            filed => filed.map(drop),
        };
        if let Err(e) = filed {
            error!(name: "session.account_unrecorded", error = %e, "Couldn't record which account the agent runs under");
        }
    }

    async fn known(&self, hub: &Hub, account: Option<AccountId>) {
        let waiting = self.settle(Some(Hearing::Known(self.run.id, account.clone())));
        if let (Some(account), Some(Heard { told, at_ms })) = (account, waiting) {
            hub.hear_limits(account, told, at_ms).await;
        }
    }

    /// `None` has it learnt again when the agent next hears of a limit. Changes nothing for another run.
    fn settle(&self, now: Option<Hearing>) -> Option<Heard> {
        let account = self.account.upgrade()?;
        let mut account = account.lock();
        let waiting = match &mut *account {
            Some(Hearing::Asking(of, waiting)) if *of == self.run => waiting.take(),
            Some(_) | None => return None,
        };
        *account = now;
        waiting
    }
}

#[cfg(test)]
mod tests {
    use protocol::fixtures::limits::share;
    use protocol::model::limits::{A_WEEK, Amount};
    use protocol::worker::AccountFor;

    use super::*;
    use crate::hub::tests::hub_with_a_worker;
    use crate::store::Placed;

    async fn settled(account: &RunAccount) {
        waiting::task::wait("the lookup to finish", || !matches!(*account.0.lock(), Some(Hearing::Asking(..)))).await;
    }

    #[tokio::test]
    async fn a_limit_on_a_new_connection_can_identify_the_run_while_the_old_lookup_is_pending() {
        let dir = tempfile::tempdir().unwrap();
        let previous = WorkerLinkId::next();
        let (hub, link, worker) = hub_with_a_worker(dir.path()).await;
        let chat = SessionKey { workspace_id: "w".into(), session_id: "s".into() };
        let account = RunAccount::default();
        let old = ReportedRun { id: RunId::new(1), agent: AgentKind::Claude, link: Some(previous) };
        let current = ReportedRun { link: Some(link.id()), ..old };

        // No yield on this runtime until the report arrives, so the old lookup is still pending.
        account.started(&hub, &chat, old);
        account.limits(&hub, &chat, current, LimitsTold::some(vec![share(A_WEEK, 4, 4_102_444_800_000)])).await;
        settled(&account).await;

        assert_eq!(worker.asked::<AccountFor>().len(), 1);
        assert!(matches!(*account.0.lock(), Some(Hearing::Known(id, None)) if id == current.id));
        assert!(hub.limits_listed().await.unwrap().accounts.is_empty());
    }

    #[tokio::test]
    async fn a_stopping_workers_last_limits_count_only_for_a_known_account() {
        let dir = tempfile::tempdir().unwrap();
        let (hub, link, worker) = hub_with_a_worker(dir.path()).await;
        let chat = SessionKey { workspace_id: "w".into(), session_id: "s".into() };
        let given = AccountId::from("work");
        hub.store().account_made(&given).unwrap();
        hub.store().record_run_login(&chat.session_id, RunId::new(1), &given, Placed::ByDefault).unwrap();
        link.state().end();

        let account = RunAccount::default();
        let told = |used| LimitsTold::some(vec![share(A_WEEK, used, 4_102_444_800_000)]);
        let mut changes = hub.limit_changes();
        let first = ReportedRun { id: RunId::new(1), agent: AgentKind::Claude, link: None };
        account.limits(&hub, &chat, first, told(4)).await;
        waiting::task::for_signal("the recorded login's limits", changes.changed()).await.unwrap();

        let next = ReportedRun { id: RunId::new(2), link: Some(link.id()), ..first };
        account.limits(&hub, &chat, next, told(8)).await;
        settled(&account).await;

        assert!(worker.asked::<AccountFor>().is_empty());
        assert!(account.0.lock().is_none(), "the second run's account is unknown");
        let listed = hub.limits_listed().await.unwrap();
        assert_eq!(listed.accounts.len(), 1);
        assert_eq!(listed.accounts[0].account, given);
        assert_eq!(listed.accounts[0].limits[0].amount, Amount::Share { used_percent: 4 });
    }
}
