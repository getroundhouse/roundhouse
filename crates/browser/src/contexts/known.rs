use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use serde::Deserialize;
use tokio::sync::mpsc::{self, UnboundedReceiver, UnboundedSender};
use tokio::sync::{Mutex as AsyncMutex, watch};

use super::ids::{ContextId, TargetId};
use super::numbers::Numbers;
use super::page_state::{PageState, heard};
use crate::client::{Event, SessionId};

/// At most this many tabs in a context, since a page can open them, and each runs in a separate process. Every tab
/// counts, but only one a page opens is closed for it, before it loads, so each chat still gets its tab. *Unconfirmed:*
/// ten.
pub const TABS_AT_ONCE: usize = 10;

/// What the browser has said of the contexts opened here, and of the tabs in them.
#[derive(Default)]
pub(super) struct Known {
    contexts: HashSet<ContextId>,
    tabs: HashMap<TargetId, Followed>,
    /// Which tab each session the browser attached is.
    sessions: HashMap<SessionId, TargetId>,
    /// Tabs attached so far, so they're listed in the order they opened.
    attached: u64,
}

struct Followed {
    seen: Seen,
    /// Resumed, so its page runs, and only then listed.
    ready: bool,
    order: u64,
    listeners: Vec<UnboundedSender<Event>>,
    page: watch::Sender<PageState>,
    numbers: Numbers,
    /// Held by the one call acting on the tab, whichever chat's it is, since two calls acting at once undo each other.
    acting: Arc<AsyncMutex<()>>,
}

/// A tab as the browser said it attached it.
#[derive(Clone, Debug)]
pub(super) struct Seen {
    pub(super) target: TargetId,
    pub(super) context: ContextId,
    pub(super) session: SessionId,
    /// The tab whose page opened this one, if a page did.
    pub(super) opener: Option<TargetId>,
}

/// What's done with a target the browser attached to and holds until it's resumed.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Arrived {
    /// A tab in a context opened here, resumed once it's followed.
    Tab,
    /// A tab a page opened past [`TABS_AT_ONCE`], closed without running.
    PastTheLimit { waiting: Option<SessionId> },
    /// Anything else, such as a service worker or one of Chrome's pages, which only needs resuming.
    Other,
}

/// What a target says of itself in `Target.attachedToTarget`.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TargetInfo {
    pub(super) target_id: TargetId,
    #[serde(rename = "type")]
    pub(super) kind: String,
    pub(super) browser_context_id: Option<ContextId>,
    /// Set for a tab a page opened, `noopener` or not.
    pub(super) opener_id: Option<TargetId>,
    /// False for `noopener`, where the page that opened the tab doesn't wait for it.
    #[serde(default)]
    can_access_opener: bool,
}

impl Known {
    pub(super) fn opened(&mut self, context: ContextId) {
        self.contexts.insert(context);
    }

    /// Its tabs are forgotten with it, and their listeners end.
    pub(super) fn closed(&mut self, context: &ContextId) {
        self.contexts.remove(context);
        self.tabs.retain(|_, followed| followed.seen.context != *context);
        self.sessions.retain(|_, target| self.tabs.contains_key(target));
    }

    pub(super) fn is_open(&self, context: &ContextId) -> bool {
        self.contexts.contains(context)
    }

    pub(super) fn arrived(&mut self, session: SessionId, info: TargetInfo) -> Arrived {
        let Some(context) = info.browser_context_id.filter(|context| self.contexts.contains(context)) else {
            return Arrived::Other;
        };
        if info.kind != "page" {
            return Arrived::Other;
        }
        if let Some(opener) = &info.opener_id
            && self.tabs.values().filter(|followed| followed.seen.context == context).count() >= TABS_AT_ONCE
        {
            let waiting = self
                .tabs
                .get(opener)
                .filter(|tab| info.can_access_opener && tab.seen.context == context)
                .map(|tab| tab.seen.session.clone());
            return Arrived::PastTheLimit { waiting };
        }
        self.attached += 1;
        self.sessions.insert(session.clone(), info.target_id.clone());
        let seen = Seen { target: info.target_id.clone(), context, session, opener: info.opener_id };
        self.tabs.insert(
            info.target_id,
            Followed {
                seen,
                ready: false,
                order: self.attached,
                listeners: Vec::new(),
                page: watch::channel(PageState::default()).0,
                numbers: Numbers::default(),
                acting: Arc::default(),
            },
        );
        Arrived::Tab
    }

    /// Listed from now on, and counted as one its opener's page opened.
    pub(super) fn resumed(&mut self, target: &TargetId) {
        let Some(followed) = self.tabs.get_mut(target) else { return };
        followed.ready = true;
        let opener = followed.seen.opener.clone();
        if let Some(opener) = opener.and_then(|opener| self.tabs.get(&opener)) {
            opener.page.send_modify(|state| state.opened += 1);
        }
    }

    pub(super) fn detached(&mut self, session: &SessionId) {
        if let Some(target) = self.sessions.remove(session) {
            self.tabs.remove(&target);
        }
    }

    /// Keeps what a tab's event says of its page, and sends it to each of the tab's listeners still listening.
    pub(super) fn route(&mut self, event: &Event) {
        let Some(target) = event.session.as_ref().and_then(|session| self.sessions.get(session)) else { return };
        if let Some(followed) = self.tabs.get_mut(target) {
            followed.page.send_if_modified(|state| heard(state, target, event));
            followed.listeners.retain(|listener| listener.send(event.clone()).is_ok());
        }
    }

    /// What's known of the page the tab shows, as it changes, which ends once the tab has gone. `None` for a tab that
    /// isn't here.
    pub(super) fn page(&self, target: &TargetId) -> Option<watch::Receiver<PageState>> {
        self.tabs.get(target).map(|followed| followed.page.subscribe())
    }

    pub(super) fn forget_requests(&self, target: &TargetId) {
        if let Some(followed) = self.tabs.get(target) {
            followed.page.send_modify(|state| state.requests.clear());
        }
    }

    pub(super) fn acting(&self, target: &TargetId) -> Option<Arc<AsyncMutex<()>>> {
        self.tabs.get(target).map(|followed| Arc::clone(&followed.acting))
    }

    pub(super) fn numbers(&mut self, target: &TargetId) -> Option<&mut Numbers> {
        self.tabs.get_mut(target).map(|followed| &mut followed.numbers)
    }

    /// Ends at once for a tab that isn't here.
    pub(super) fn listen(&mut self, target: &TargetId) -> UnboundedReceiver<Event> {
        let (listener, events) = mpsc::unbounded_channel();
        if let Some(followed) = self.tabs.get_mut(target) {
            followed.listeners.push(listener);
        }
        events
    }

    pub(super) fn tab(&self, target: &TargetId) -> Option<Seen> {
        self.tabs.get(target).filter(|followed| followed.ready).map(|followed| followed.seen.clone())
    }

    /// In the order they opened.
    pub(super) fn tabs_in(&self, context: &ContextId) -> Vec<Seen> {
        let mut tabs: Vec<_> =
            self.tabs.values().filter(|followed| followed.ready && followed.seen.context == *context).collect();
        tabs.sort_by_key(|followed| followed.order);
        tabs.into_iter().map(|followed| followed.seen.clone()).collect()
    }

    /// Once the browser has gone.
    pub(super) fn forget_all(&mut self) {
        *self = Self::default();
    }
}
