//! The line an agent hears its limits in doesn't name the account, so the session learns which it is as each launch
//! starts: from the hub's record of a login it gave, or else from the worker.

use std::sync::Arc;
use std::time::Duration;

use protocol::model::limits::Limit;
use protocol::model::{AccountId, AgentAccount, RunId};
use tracing::{Instrument as _, debug, error};

use super::LiveSession;
use crate::hub::Hub;
use crate::store::SessionLogin;

/// The pauses before asking a worker again which account its agent runs under. Until the worker can say, the session
/// goes on naming the account the last launch ran under, which is nearly always the same one.
const RETRIES: [Duration; 4] =
    [Duration::from_secs(1), Duration::from_secs(2), Duration::from_secs(4), Duration::from_secs(8)];

/// Only the newest [`Heard`].
type Waiting = Option<Heard>;

pub(super) struct Heard {
    limits: Vec<Limit>,
    /// Whether `limits` holds every model's week, so any other the hub knows of has gone.
    every_models_week: bool,
    at_ms: i64,
}

impl Heard {
    async fn keep(self, hub: &Hub, account: AccountId) {
        hub.hear_limits(account, self.limits, self.every_models_week, self.at_ms).await;
    }
}

pub(super) enum Hearing {
    /// What the agent hears meanwhile waits here.
    Asking(Waiting),
    /// `None` for a login that can't be told from another, whose limits aren't kept.
    Known(Option<AccountId>),
}

impl LiveSession {
    /// Off this task, so the session's record says whose account it is before the agent has heard of any limit.
    pub(super) fn launched(self: &Arc<Self>, run: RunId) {
        {
            let mut state = self.state.lock();
            let this_launch = state.hearing.as_ref().is_some_and(|(of, _)| *of == run);
            if state.agent.is_none_or(|agent| agent.run != run) || this_launch {
                return;
            }
            state.hearing = Some((run, Hearing::Asking(None)));
        }
        tokio::spawn(self.clone().learn_account(run).instrument(self.span()));
    }

    /// Only the agent going speaks for the session. While the account is being learnt they wait, and if the worker
    /// couldn't say, it's asked again now, off this task, since the answer takes a call to the agent's CLI.
    pub(super) fn heard_limits(
        self: &Arc<Self>,
        run: RunId,
        limits: Vec<Limit>,
        every_models_week: bool,
        heard_at_ms: i64,
    ) {
        let heard = Heard { limits, every_models_week, at_ms: heard_at_ms };
        let account = {
            let mut state = self.state.lock();
            if state.agent.is_none_or(|agent| agent.run != run) {
                return;
            }
            match &mut state.hearing {
                Some((of, Hearing::Known(account))) if *of == run => account.clone(),
                Some((of, Hearing::Asking(waiting))) if *of == run => {
                    *waiting = Some(heard);
                    return;
                }
                // Nothing is known of this launch's account, whatever was of the last one's.
                Some(_) | None => {
                    state.hearing = Some((run, Hearing::Asking(Some(heard))));
                    tokio::spawn(self.clone().learn_account(run).instrument(self.span()));
                    return;
                }
            }
        };
        let (Some(account), Ok(hub)) = (account, self.hub()) else { return };
        tokio::spawn(async move { heard.keep(&hub, account).await }.instrument(self.span()));
    }

    /// A worker that can't say is asked again a few times. If it still can't, it's asked again when the agent next
    /// hears of a limit.
    #[expect(
        clippy::disallowed_methods,
        reason = "the pause before a worker that couldn't say which account the agent runs under is asked again"
    )]
    async fn learn_account(self: Arc<Self>, run: RunId) {
        let Ok(hub) = self.hub() else { return };
        let Filing::AskTheWorker = self.file_given_login(&hub, run).await else { return };
        let mut retries = RETRIES.iter();
        let account = loop {
            let e = match hub.account_of(&self.workspace_id, self.agent()).await {
                Ok(account) => break (account, hub.now_ms()),
                Err(e) => e,
            };
            debug!(
                name: "session.account_unknown",
                session_id = %self.id,
                error = %e,
                "Couldn't learn which account the agent runs under"
            );
            let Some(wait) = retries.next() else {
                self.stop_asking(run);
                return;
            };
            tokio::select! {
                () = tokio::time::sleep(*wait) => {}
                () = self.until_ended() => return,
            }
            if !asking_for(self.state.lock().hearing.as_ref(), run) {
                return;
            }
        };
        let (account, read_at_ms) = account;
        let id = account.logged_in_as().cloned();
        let waiting = {
            // Held as events are recorded, from making sure this is still the launch going until the session's record
            // says so and has been announced. So a launch that replaced it can't file its own account in between and
            // be overwritten, and the feed hears each copy of the record in the order they were made.
            let _in_order = self.recording.lock().await;
            let Some(waiting) = self.known(run, id.clone()) else { return };
            self.file_account(&hub, account, read_at_ms).await;
            waiting
        };
        if let (Some(id), Some(heard)) = (id, waiting) {
            heard.keep(&hub, id).await;
        }
    }

    /// Files the run's account from the hub's own record of the login it gave the run, since the worker isn't told
    /// whose a token is, and its machine's own login is another account. Under the lock events are recorded under.
    async fn file_given_login(&self, hub: &Hub, run: RunId) -> Filing {
        let (account, waiting) = {
            let _in_order = self.recording.lock().await;
            if !asking_for(self.state.lock().hearing.as_ref(), run) {
                return Filing::Done;
            }
            let id = self.id.clone();
            let filed = match hub.blocking(move |store| store.file_run_login(&id, run)).await {
                Ok(filed) => filed,
                Err(e) => {
                    error!(
                        name: "session.login_unread",
                        session_id = %self.id,
                        error = e.message,
                        "Couldn't read which login the agent was launched under"
                    );
                    self.stop_asking(run);
                    return Filing::Done;
                }
            };
            if filed.session_changed
                && let Err(e) = self.announce(hub).await
            {
                error!(
                    name: "session.account_untold",
                    session_id = %self.id,
                    error = %e,
                    "Couldn't announce which account the agent runs under"
                );
            }
            let Some(account) = filed.account else { return Filing::AskTheWorker };
            let Some(waiting) = self.known(run, Some(account.clone())) else { return Filing::Done };
            (account, waiting)
        };
        if let Some(heard) = waiting {
            heard.keep(hub, account).await;
        }
        Filing::Done
    }

    /// `None` once another launch has taken its place.
    fn known(&self, run: RunId, account: Option<AccountId>) -> Option<Waiting> {
        let mut state = self.state.lock();
        let waiting = match &mut state.hearing {
            Some((of, Hearing::Asking(waiting))) if *of == run => waiting.take(),
            Some(_) | None => return None,
        };
        state.hearing = Some((run, Hearing::Known(account)));
        Some(waiting)
    }

    /// Stops asking which account the run is on, so it's learnt again when the agent next hears of a limit, unless
    /// another launch has taken its place.
    fn stop_asking(&self, run: RunId) {
        let mut state = self.state.lock();
        if asking_for(state.hearing.as_ref(), run) {
            state.hearing = None;
        }
    }

    /// The session's copy follows the record onto the ambient login, as the store puts a session on none there once the
    /// worker says whose login it is.
    async fn file_account(&self, hub: &Hub, account: AgentAccount, read_at_ms: i64) {
        match hub.launched_under(&self.id, account, read_at_ms).await {
            Ok(launched) => {
                if launched.ambient {
                    self.state.lock().login = SessionLogin::Ambient;
                }
                if launched.session
                    && let Err(e) = self.announce(hub).await
                {
                    error!(
                        name: "session.account_untold",
                        session_id = %self.id,
                        error = %e,
                        "Couldn't announce which account the agent runs under"
                    );
                }
            }
            Err(e) => {
                error!(
                    name: "session.account_unrecorded",
                    session_id = %self.id,
                    error = %e,
                    "Couldn't record which account the agent runs under"
                );
            }
        }
    }
}

enum Filing {
    /// It's filed, or another launch has taken its place, or the record couldn't be read, and then it's learnt again
    /// when the agent next hears of a limit.
    Done,
    /// The hub gave the run no login, so its worker is asked.
    AskTheWorker,
}

fn asking_for(hearing: Option<&(RunId, Hearing)>, run: RunId) -> bool {
    matches!(hearing, Some((of, Hearing::Asking(_))) if *of == run)
}
