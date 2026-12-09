use std::collections::HashMap;
use std::time::Duration;

use browser::{ContextId, TargetId};
use protocol::model::{SessionId, WorkspaceId};
use tokio::time::Instant;

/// At most this many sessions open at once, since each holds about 300 MB with a page open. *Unconfirmed:* eight.
pub(super) const AT_ONCE: usize = 8;
/// How long a session stays open with nothing using it. *Unconfirmed:* 30 minutes.
pub(super) const UNUSED_FOR: Duration = Duration::from_mins(30);

/// Why a workspace's session closed under its chats, which each chat that had a tab in it is told as it next asks for
/// its tab, so it doesn't carry on as if the session's cookies and tabs were still there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Closed {
    /// Another workspace's session opened with [`AT_ONCE`] open, and this was the one used longest ago.
    AtTheLimit,
    /// Nothing used it for [`UNUSED_FOR`].
    Unused,
    /// The browser exited, and was started again.
    BrowserExited,
    /// A person turned the browser off, and on again.
    TurnedOff,
}

/// What the hub decides by itself of the workspaces' sessions: which is open, each chat's tab, which closes, and what
/// a chat is told. Each session is in memory only, as the browser's context is, so a hub that starts has none.
#[derive(Default)]
pub(super) struct Table {
    open: HashMap<WorkspaceId, Open>,
    /// Each chat that had a tab in a session closed under it, until it's told.
    closed_under: HashMap<(WorkspaceId, SessionId), Closed>,
    /// Uses so far, so the one used longest ago is the one with the lowest.
    uses: u64,
}

struct Open {
    context: ContextId,
    /// The tab opened for each chat.
    own: HashMap<SessionId, TargetId>,
    /// Another of the session's tabs a chat switched to, which it acts on rather than the one opened for it.
    switched: HashMap<SessionId, TargetId>,
    last_used: Instant,
    use_number: u64,
}

impl Table {
    /// The workspace's session's context, counting this as a use of it. `None` while it has no session.
    pub(super) fn used(&mut self, workspace: &WorkspaceId, now: Instant) -> Option<ContextId> {
        let open = self.open.get_mut(workspace)?;
        self.uses += 1;
        (open.last_used, open.use_number) = (now, self.uses);
        Some(open.context.clone())
    }

    /// The context of the session that closes so another can open, if [`AT_ONCE`] are open: the one used longest ago.
    pub(super) fn make_room(&mut self) -> Option<ContextId> {
        if self.open.len() < AT_ONCE {
            return None;
        }
        let longest_ago =
            self.open.iter().min_by_key(|(_, open)| open.use_number).map(|(workspace, _)| workspace.clone());
        self.close(&longest_ago?, Closed::AtTheLimit)
    }

    pub(super) fn opened(&mut self, workspace: WorkspaceId, context: ContextId, now: Instant) {
        let (own, switched) = (HashMap::new(), HashMap::new());
        self.uses += 1;
        self.open.insert(workspace, Open { context, own, switched, last_used: now, use_number: self.uses });
    }

    /// The tab the chat acts on, first: the one it switched to, then the one opened for it.
    pub(super) fn tabs_of(&self, workspace: &WorkspaceId, chat: &SessionId) -> Vec<TargetId> {
        let Some(open) = self.open.get(workspace) else { return Vec::new() };
        [open.switched.get(chat), open.own.get(chat)].into_iter().flatten().cloned().collect()
    }

    /// The chat's own tab, which it acts on from now on. Only in the session whose context it's in, which another may
    /// have replaced while it opened.
    pub(super) fn tab_opened(&mut self, workspace: &WorkspaceId, context: &ContextId, chat: &SessionId, tab: TargetId) {
        let Some(open) = self.open.get_mut(workspace).filter(|open| open.context == *context) else { return };
        open.switched.remove(chat);
        open.own.insert(chat.clone(), tab);
    }

    pub(super) fn switched(&mut self, workspace: &WorkspaceId, chat: &SessionId, tab: TargetId) {
        if let Some(open) = self.open.get_mut(workspace) {
            open.switched.insert(chat.clone(), tab);
        }
    }

    /// What the chat hasn't been told of the session it had a tab in, which it's told once.
    pub(super) fn told(&mut self, workspace: &WorkspaceId, chat: &SessionId) -> Option<Closed> {
        self.closed_under.remove(&(workspace.clone(), chat.clone()))
    }

    /// Closes the workspace's session for `why`, which each chat with a tab in it is told.
    fn close(&mut self, workspace: &WorkspaceId, why: Closed) -> Option<ContextId> {
        let open = self.open.remove(workspace)?;
        for chat in open.own.into_keys().chain(open.switched.into_keys()) {
            self.closed_under.insert((workspace.clone(), chat), why);
        }
        Some(open.context)
    }

    /// The workspace has gone, so nothing of it is kept, and no chat of it is told.
    pub(super) fn archived(&mut self, workspace: &WorkspaceId) -> Option<ContextId> {
        self.closed_under.retain(|(of, _), _| of != workspace);
        self.open.remove(workspace).map(|open| open.context)
    }

    /// Closes each session nothing has used for [`UNUSED_FOR`], and returns their contexts.
    pub(super) fn close_unused(&mut self, now: Instant) -> Vec<ContextId> {
        let unused: Vec<_> =
            self.open.iter().filter(|(_, open)| open.last_used + UNUSED_FOR <= now).map(|(id, _)| id.clone()).collect();
        unused.iter().filter_map(|workspace| self.close(workspace, Closed::Unused)).collect()
    }

    /// When the next session is due to close as unused, which only moves later as sessions are used.
    pub(super) fn next_unused_at(&self) -> Option<Instant> {
        self.open.values().map(|open| open.last_used + UNUSED_FOR).min()
    }

    /// Every session closed with the browser, for `why`.
    pub(super) fn close_all(&mut self, why: Closed) {
        let workspaces: Vec<_> = self.open.keys().cloned().collect();
        for workspace in workspaces {
            self.close(&workspace, why);
        }
    }

    pub(super) fn is_empty(&self) -> bool {
        self.open.is_empty()
    }
}
