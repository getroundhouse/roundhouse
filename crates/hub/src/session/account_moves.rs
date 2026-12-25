//! A running agent can't change its login, so one under another account is stopped, and the chat's next launch takes
//! the account it was moved to.

use protocol::client::{ApiError, HubNotice};
use protocol::model::{AccountId, Session};

use super::LiveSession;
use super::letting_go::LettingGo;
use crate::hub::Hub;
use crate::store::SessionLogin;

impl LiveSession {
    /// All under the lock a launch holds while it starts the agent, so a launch either starts first, and is stopped
    /// here, or after, under `account`. Saved only once the agent under another account has stopped, so a hub that goes
    /// in between leaves the chat as it was.
    pub(crate) async fn assign_account(&self, account: AccountId, force: bool) -> Result<Session, ApiError> {
        let _slot = self.reserve()?;
        let hub = self.hub()?;
        let _handing = self.handing.lock().await;
        let _starts = self.configuring.lock().await;
        hub.can_move_to(self.agent(), account.clone()).await?;
        let letting_go = self.decide_stopping(&hub, &account, force).await?;
        let stopped = self.let_go(letting_go).await;
        if let LettingGo::CutShort { .. } = letting_go {
            self.stop_hearing().await;
        }
        let (id, kept) = (self.id.clone(), account.clone());
        let moved = hub.blocking(move |store| store.move_session(&id, &kept)).await?;
        self.state.lock().execution.login = SessionLogin::Hub(account);
        if moved.forgot_cache {
            self.forget_cache().await;
        }
        if let Some(record) = moved.account {
            hub.notify(HubNotice::Account(record));
        }
        // An agent that only waits is started again at once under the new account, as one that carried on would, so it
        // hears however soon the wait ends. One whose queue is held for the person isn't.
        if letting_go == LettingGo::LetGo && self.state.lock().progress.status.is_active() {
            self.wake_agent();
        }
        let session = self.announce(&hub).await?;
        // As closing does, the record is announced whether or not the stop was answered, since a stop fails only with
        // the worker's connection, which takes the agent with it.
        stopped.map(|()| session)
    }

    /// Decides what moving the chat to `target` does to its agent, under the lock events are recorded under, as
    /// [`LiveSession::letting_go`] says. None is stopped when none is running, or the one running is under `target`.
    async fn decide_stopping(&self, hub: &Hub, target: &AccountId, force: bool) -> Result<LettingGo, ApiError> {
        let _in_order = self.recording.lock().await;
        let Some(agent) = self.state.lock().agent else {
            // What's being learnt of an agent that has gone isn't filed over the account the move names either.
            self.state.lock().hearing = None;
            return Ok(LettingGo::Nothing);
        };
        let (id, run) = (self.id.clone(), agent.run);
        let given = hub.blocking(move |store| store.run_login(&id, run)).await?;
        if given.as_ref() == Some(target) {
            return Ok(LettingGo::Nothing);
        }
        let why = "moving the chat to another account stops its agent, which is at work";
        let letting_go = self.letting_go(run, force, why)?;
        if letting_go == LettingGo::LetGo {
            // Which account the agent going is under is no longer the session's to learn, so what's learnt of it isn't
            // filed over the account the move names.
            self.state.lock().hearing = None;
        }
        Ok(letting_go)
    }

    /// Stops filing what's learnt of the agent, under the lock a lookup of its account files what it learnt under, so
    /// one already filing is done before the move names the new account, rather than filed over it.
    async fn stop_hearing(&self) {
        let _in_order = self.recording.lock().await;
        self.state.lock().hearing = None;
    }
}
