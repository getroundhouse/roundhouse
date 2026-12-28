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

/// The pauses before asking a worker again which account its agent runs under. Until the worker can say, the chat goes
/// on naming the account the last run was under, which is nearly always the same one.
const RETRIES: [Duration; 4] =
    [Duration::from_secs(1), Duration::from_secs(2), Duration::from_secs(4), Duration::from_secs(8)];

/// The account of the chat's current run, as far as it's known.
#[derive(Default)]
pub(super) struct RunAccount(Arc<Mutex<Option<(RunId, Hearing)>>>);

struct Heard {
    told: LimitsTold,
    at_ms: i64,
}

enum Hearing {
    /// Only the newest it has heard meanwhile waits here.
    Asking(Option<Heard>),
    /// `None` for a login that can't be told from another, whose limits aren't kept.
    Known(Option<AccountId>),
}

impl RunAccount {
    /// Off the chat's task, since the worker's answer takes a call to the agent's CLI.
    pub(super) fn started(&self, hub: &Arc<Hub>, chat: &SessionKey, run: RunId, agent: AgentKind) {
        self.ask(hub, chat, run, agent, None);
    }

    /// If the worker couldn't say which account it is, it's asked again now.
    pub(super) async fn limits(
        &self,
        hub: &Arc<Hub>,
        chat: &SessionKey,
        (run, agent): (RunId, AgentKind),
        told: LimitsTold,
    ) {
        let heard = Heard { told, at_ms: hub.now_ms() };
        let known = match &mut *self.0.lock() {
            Some((of, Hearing::Known(account))) if *of == run => Some(account.clone()),
            Some((of, Hearing::Asking(waiting))) if *of == run => {
                *waiting = Some(heard);
                return;
            }
            Some(_) | None => None,
        };
        match known {
            Some(Some(account)) => hub.hear_limits(account, heard.told, heard.at_ms).await,
            Some(None) => {}
            None => self.ask(hub, chat, run, agent, Some(heard)),
        }
    }

    fn ask(&self, hub: &Arc<Hub>, chat: &SessionKey, run: RunId, agent: AgentKind, heard: Option<Heard>) {
        *self.0.lock() = Some((run, Hearing::Asking(heard)));
        let learning =
            Learning { account: Arc::downgrade(&self.0), hub: Arc::downgrade(hub), chat: chat.clone(), run, agent };
        let span = spans::session(&chat.workspace_id, &chat.session_id);
        tokio::spawn(learning.learn().instrument(span));
    }
}

/// Holds neither the chat nor the hub open.
struct Learning {
    account: Weak<Mutex<Option<(RunId, Hearing)>>>,
    hub: Weak<Hub>,
    chat: SessionKey,
    run: RunId,
    agent: AgentKind,
}

impl Learning {
    #[expect(
        clippy::disallowed_methods,
        reason = "the pause before a worker that couldn't say which account the agent runs under is asked again"
    )]
    async fn learn(self) {
        let mut retries = RETRIES.iter();
        while let Some(hub) = self.wanted() {
            let e = match self.account(&hub).await {
                Ok(account) => return self.known(&hub, account).await,
                Err(e) => e,
            };
            debug!(name: "session.account_unknown", error = %e, "Couldn't learn which account the agent runs under");
            drop(hub);
            let Some(wait) = retries.next() else { break };
            tokio::time::sleep(*wait).await;
        }
        self.settle(None);
    }

    /// `None` once another run has taken its place, or the chat or the hub has gone.
    fn wanted(&self) -> Option<Arc<Hub>> {
        let account = self.account.upgrade()?;
        let asking = matches!(&*account.lock(), Some((of, Hearing::Asking(_))) if *of == self.run);
        self.hub.upgrade().filter(|_| asking)
    }

    /// The worker isn't told whose a login it's given is, and its machine's own login is another account.
    async fn account(&self, hub: &Arc<Hub>) -> Result<Option<AccountId>, ApiError> {
        let (id, run) = (self.chat.session_id.clone(), self.run);
        if let Some(given) = hub.blocking(move |store| store.run_login(&id, run)).await? {
            return Ok(Some(given));
        }
        let account = hub.account_of(&self.chat.workspace_id, self.agent).await?;
        let id = account.logged_in_as().cloned();
        if self.wanted().is_some() {
            self.file(hub, account).await;
        }
        Ok(id)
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
        let waiting = self.settle(Some(Hearing::Known(account.clone())));
        if let (Some(account), Some(Heard { told, at_ms })) = (account, waiting) {
            hub.hear_limits(account, told, at_ms).await;
        }
    }

    /// `None` has it learnt again when the agent next hears of a limit. Changes nothing for another run.
    fn settle(&self, now: Option<Hearing>) -> Option<Heard> {
        let account = self.account.upgrade()?;
        let mut account = account.lock();
        let waiting = match &mut *account {
            Some((of, Hearing::Asking(waiting))) if *of == self.run => waiting.take(),
            Some(_) | None => return None,
        };
        *account = now.map(|now| (self.run, now));
        waiting
    }
}
