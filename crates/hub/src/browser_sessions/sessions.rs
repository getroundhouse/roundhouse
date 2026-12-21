use std::sync::Arc;
use std::time::Duration;

use browser::{CommandError, Contexts, StartError, Tab, TabError, TargetId, UpdateError};
use parking_lot::Mutex;
use protocol::model::{SessionId, WorkspaceId};
use tokio::sync::{Mutex as AsyncMutex, Notify, oneshot};
use tokio::task::JoinHandle;
use tokio::time::Instant;

use super::answered::Answered;
use super::builds::{HubBrowser, HubChrome};
use super::table::{Closed, Table};

/// Each workspace's private session in the hub's browser, with a tab for each of its chats, as
/// `docs/decisions/hub-runs-its-own-browser.md` says. The browser runs while a session is open: it starts as the first
/// opens, and stops as the last closes, and nothing of either is stored. No session opens while the hub's setting has
/// the browser off, which it is until a person turns it on.
pub(crate) struct BrowserSessions {
    /// `None` for a hub that runs no browser, as where Chrome for Testing has no build for its machine.
    pub(super) chrome: Option<HubChrome>,
    /// How often the hub looks for a newer Stable build while the browser is on.
    pub(super) look_every: Duration,
    pub(super) state: Arc<Mutex<State>>,
    /// Held while the browser starts and a session opens, which only those asking for a tab wait on. Closing a
    /// session, and the hub stopping, never do, since a start can wait on a download.
    pub(super) one_at_a_time: AsyncMutex<()>,
    /// The keyed calls of each chat, so one asked again isn't done twice.
    pub(super) answered: Answered,
}

#[derive(Default)]
pub(super) struct State {
    pub(super) table: Table,
    pub(super) running: Option<Running>,
    /// The task that keeps the browser running, or stopping, which the next start waits for, since the two share the
    /// profile.
    pub(super) keeper: Option<JoinHandle<()>>,
    /// The workspace whose session is opening, which is one at a time, with whether it was closed meanwhile, as by
    /// archiving.
    pub(super) opening: Option<(WorkspaceId, bool)>,
    pub(super) stopped: bool,
    /// Whether the hub's setting has the browser on.
    pub(super) on: bool,
    /// The task that looks for a newer build while the browser is on.
    pub(super) looking: Option<JoinHandle<()>>,
    #[cfg(test)]
    pub(super) looks_started: usize,
    #[cfg(test)]
    pub(super) looks_ticks: usize,
    #[cfg(test)]
    pub(super) looks_completed: usize,
    #[cfg(test)]
    pub(super) keeper_checks: usize,
}

/// The browser that runs, which its keeper stops once this is dropped.
pub(super) struct Running {
    pub(super) contexts: Contexts,
    pub(super) _keep: oneshot::Sender<()>,
    /// Has the keeper look again at whether a session is open.
    pub(super) nudge: Arc<Notify>,
}

/// The tab a chat acts on, in its workspace's session.
#[derive(Debug)]
pub(crate) struct ChatTab {
    pub(crate) tab: Tab,
    /// Why the session the chat last had a tab in closed, when this is a new one.
    pub(crate) closed_before: Option<Closed>,
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum BrowserError {
    #[error("the hub's browser is off, until a person turns it on in Roundhouse's Settings")]
    Off,
    #[error("Chrome for Testing has no build for this machine")]
    NoBuild,
    #[error("couldn't download Chrome: {0}")]
    Download(#[from] UpdateError),
    #[error(transparent)]
    Start(#[from] StartError),
    #[error(transparent)]
    Command(#[from] CommandError),
    #[error(transparent)]
    Tab(#[from] TabError),
    #[error("the hub is stopping")]
    Stopping,
    #[error("the workspace's session was closed as it opened")]
    ClosedAsItOpened,
    #[error("the workspace's session has no such tab")]
    NoSuchTab,
}

impl BrowserSessions {
    pub(crate) fn new(chrome: Option<HubChrome>, look_every: Duration) -> Self {
        Self {
            chrome,
            look_every,
            state: Arc::default(),
            one_at_a_time: AsyncMutex::new(()),
            answered: Answered::default(),
        }
    }

    /// Turns the browser on or off, as the hub's setting says. Turned on, it looks for a build at once, so the first
    /// session doesn't wait for a download, and then every [`BrowserSessions::look_every`]. Turned off, every session
    /// closes, the browser stops, and nothing more is asked of Google. Called again with what it is, it does nothing.
    /// A hub that can't run one keeps it off, whatever its setting says.
    pub(crate) fn turn(&self, on: bool) {
        let on = on && self.chrome.is_some();
        let mut state = self.state.lock();
        if state.on == on || state.stopped {
            return;
        }
        state.on = on;
        if on {
            State::note_look_started(&mut state);
            state.looking = self.looks().map(tokio::spawn);
        } else {
            if let Some(looking) = state.looking.take() {
                looking.abort();
            }
            // Its keeper stops the browser once this is dropped, and the next start waits for that.
            state.running = None;
            state.table.close_all(Closed::TurnedOff);
            if let Some((_, closed_meanwhile)) = &mut state.opening {
                *closed_meanwhile = true;
            }
        }
    }

    pub(crate) fn can_run(&self) -> HubBrowser {
        HubBrowser::of(self.chrome.as_ref())
    }

    /// Whether the hub's setting has the browser on, which an agent launched now is told, so it has the browser's
    /// tools. Never on a hub that can't run one.
    pub(crate) fn is_on(&self) -> bool {
        let state = self.state.lock();
        self.chrome.is_some() && state.on && !state.stopped
    }

    /// The tab the chat acts on in its workspace's session, opening the session, and starting the browser, if need be.
    /// The first on a hub with no build waits for one to download.
    pub(crate) async fn chat_tab(&self, workspace: &WorkspaceId, chat: &SessionId) -> Result<ChatTab, BrowserError> {
        let (contexts, context) = match self.open_already(workspace) {
            Some(open) => open,
            None => self.open_session(workspace).await?,
        };
        let chats = |state: &State| state.table.tabs_of(workspace, chat).iter().find_map(|target| contexts.tab(target));
        let found = chats(&self.state.lock());
        let tab = if let Some(tab) = found {
            tab
        } else {
            let opened = contexts.open_tab(&context).await?;
            let theirs = {
                let mut state = self.state.lock();
                // Another of the chat's calls may have opened its tab meanwhile, which is the one it keeps.
                let theirs = chats(&state);
                if theirs.is_none() {
                    state.table.tab_opened(workspace, &context, chat, opened.target().clone());
                }
                theirs
            };
            match theirs {
                Some(theirs) => {
                    let _ = opened.close().await;
                    theirs
                }
                None => opened,
            }
        };
        Ok(ChatTab { tab, closed_before: self.state.lock().table.told(workspace, chat) })
    }

    /// The workspace's tabs, those its pages opened included, in the order they opened. None while it has no session.
    pub(crate) fn tabs(&self, workspace: &WorkspaceId) -> Vec<Tab> {
        self.open_already(workspace).map_or_default(|(contexts, context)| contexts.tabs(&context))
    }

    /// Has the chat act on another of its workspace's tabs.
    pub(crate) fn switch(&self, workspace: &WorkspaceId, chat: &SessionId, to: &TargetId) -> Result<Tab, BrowserError> {
        let (contexts, context) = self.open_already(workspace).ok_or(BrowserError::NoSuchTab)?;
        let tab = contexts.tab(to).filter(|tab| *tab.context() == context).ok_or(BrowserError::NoSuchTab)?;
        self.state.lock().table.switched(workspace, chat, to.clone());
        Ok(tab)
    }

    /// Closes the workspace's session, as its workspace is archived, and the browser with it if it was the last.
    pub(crate) async fn close(&self, workspace: &WorkspaceId) {
        let closing = {
            let mut state = self.state.lock();
            if let Some((_, closed_meanwhile)) = state.opening.as_mut().filter(|(opening, _)| opening == workspace) {
                *closed_meanwhile = true;
            }
            let context = state.table.archived(workspace);
            let running = state.running.as_ref().map(|running| (running.contexts.clone(), Arc::clone(&running.nudge)));
            context.zip(running)
        };
        if let Some((context, (contexts, nudge))) = closing {
            // One the browser doesn't close stays in it, unused, until the browser stops.
            let _ = contexts.close(&context).await;
            nudge.notify_one();
        }
    }

    /// Stops the browser, as the hub stops, and opens no session after.
    pub(crate) async fn stop(&self) {
        let keeper = {
            let mut state = self.state.lock();
            state.stopped = true;
            state.running = None;
            if let Some(looking) = state.looking.take() {
                looking.abort();
            }
            state.keeper.take()
        };
        if let Some(keeper) = keeper {
            let _ = keeper.await;
        }
    }

    #[cfg(test)]
    pub(crate) fn browser_runs(&self) -> bool {
        self.state.lock().running.is_some()
    }

    #[cfg(test)]
    pub(crate) fn is_looking(&self) -> bool {
        self.state.lock().looking.is_some()
    }

    #[cfg(test)]
    pub(crate) fn looks_started(&self) -> usize {
        self.state.lock().looks_started
    }

    #[cfg(test)]
    pub(crate) fn looks_ticks(&self) -> usize {
        self.state.lock().looks_ticks
    }

    #[cfg(test)]
    pub(crate) fn looks_completed(&self) -> usize {
        self.state.lock().looks_completed
    }

    #[cfg(test)]
    pub(crate) async fn sync_keeper(&self) {
        tokio::task::yield_now().await;
        let (before, nudge) = {
            let state = self.state.lock();
            (state.keeper_checks, state.running.as_ref().map(|running| Arc::clone(&running.nudge)))
        };
        if let Some(nudge) = nudge {
            nudge.notify_one();
            waiting::task::wait("browser keeper to check timers", || {
                let state = self.state.lock();
                state.keeper_checks > before || state.running.is_none()
            })
            .await;
        }
    }

    /// The workspace's open session, counting this as a use of it.
    fn open_already(&self, workspace: &WorkspaceId) -> Option<(Contexts, browser::ContextId)> {
        let mut state = self.state.lock();
        let contexts = state.running.as_ref()?.contexts.clone();
        let context = state.table.used(workspace, Instant::now())?;
        Some((contexts, context))
    }

    /// The one place a session opens, and the browser starts, which is refused while the browser is off, so nothing a
    /// worker asks gets past the setting.
    async fn open_session(&self, workspace: &WorkspaceId) -> Result<(Contexts, browser::ContextId), BrowserError> {
        let _one_at_a_time = self.one_at_a_time.lock().await;
        if let Some(open) = self.open_already(workspace) {
            return Ok(open);
        }
        let opening = Opening::mark(&self.state, workspace);
        let contexts = self.running_browser().await?;
        let longest_ago = self.state.lock().table.make_room();
        if let Some(context) = longest_ago {
            let _ = contexts.close(&context).await;
        }
        let context = contexts.open().await?;
        if !opening.opened(context.clone()) {
            let _ = contexts.close(&context).await;
            let on = self.state.lock().on;
            return Err(if on { BrowserError::ClosedAsItOpened } else { BrowserError::Off });
        }
        Ok((contexts, context))
    }
}

impl State {
    #[cfg(test)]
    pub(super) fn note_look_started(state: &mut Self) {
        state.looks_started += 1;
    }

    #[cfg(not(test))]
    pub(super) fn note_look_started(_state: &mut Self) {}

    #[cfg(test)]
    pub(super) fn note_look_tick(state: &mut Self) {
        state.looks_ticks += 1;
    }

    #[cfg(not(test))]
    pub(super) fn note_look_tick(_state: &mut Self) {}

    #[cfg(test)]
    pub(super) fn note_look_completed(state: &mut Self) {
        state.looks_completed += 1;
    }

    #[cfg(not(test))]
    pub(super) fn note_look_completed(_state: &mut Self) {}

    #[cfg(test)]
    pub(super) fn note_keeper_checked(state: &mut Self) {
        state.keeper_checks += 1;
    }

    #[cfg(not(test))]
    pub(super) fn note_keeper_checked(_state: &mut Self) {}
}

/// A workspace whose session is opening, so the browser isn't stopped under it, until this is dropped.
struct Opening<'a> {
    state: &'a Mutex<State>,
    workspace: &'a WorkspaceId,
}

impl<'a> Opening<'a> {
    fn mark(state: &'a Mutex<State>, workspace: &'a WorkspaceId) -> Self {
        state.lock().opening = Some((workspace.clone(), false));
        Self { state, workspace }
    }

    /// Whether the session is kept as the workspace's, which it isn't if it was closed meanwhile.
    fn opened(&self, context: browser::ContextId) -> bool {
        let mut state = self.state.lock();
        let closed_meanwhile = state.opening.as_ref().is_some_and(|(_, closed_meanwhile)| *closed_meanwhile);
        if !closed_meanwhile {
            state.table.opened(self.workspace.clone(), context, Instant::now());
        }
        !closed_meanwhile
    }
}

impl Drop for Opening<'_> {
    /// The browser's keeper looks again, since a session that didn't open can leave none.
    fn drop(&mut self) {
        let mut state = self.state.lock();
        state.opening = None;
        if let Some(running) = &state.running {
            running.nudge.notify_one();
        }
    }
}
