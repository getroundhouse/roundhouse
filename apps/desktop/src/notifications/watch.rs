use std::collections::{HashMap, HashSet};

use client_core::marking::waiting_on_you;
use protocol::model::{Seq, Session, SessionId, Title, WorkspaceId};

/// The Mac bundle's identifier, which Windows takes as the app's ID too. A Mac reads it from the bundle.
pub(crate) const APP_ID: &str = "dev.getroundhouse.desktop";

/// The most pressing first, which is the one said when a chat comes to several at once.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Why {
    WaitingOnYou,
    StoppedShort,
    Finished,
}

impl Why {
    pub(crate) fn said(self) -> &'static str {
        match self {
            Why::WaitingOnYou => "Waiting on you",
            Why::StoppedShort => "Stopped short",
            Why::Finished => "Finished",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Came {
    pub(crate) chat: SessionId,
    pub(crate) workspace: WorkspaceId,
    pub(crate) title: Option<Title>,
    pub(crate) why: Why,
}

#[derive(Debug, Default, PartialEq)]
pub(crate) struct Changes {
    pub(crate) came: Vec<Came>,
    /// Told of before, and no longer needing the person: read, answered, going again, closed, gone, or being read.
    pub(crate) went: Vec<SessionId>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Seen {
    pub(super) reply: Seq,
    pub(super) waiting: bool,
    pub(super) stopped: bool,
}

impl Seen {
    pub(super) fn of(session: &Session) -> Self {
        Self { reply: session.reply_seq, waiting: waiting_on_you([session]), stopped: session.stopped_short() }
    }
}

/// What the app has seen of each chat and told of, kept for as long as the app is open, across connections, so what
/// happened while the hub restarted is told of once the records are back.
#[derive(Debug, Default)]
pub(crate) struct Watch {
    pub(super) seen: HashMap<SessionId, Seen>,
    pub(super) told: HashSet<SessionId>,
    workspaces_needing: usize,
}

impl Watch {
    /// `reading` is the chat being read. A chat not seen before only takes note, so the first look, as the app opens,
    /// tells of nothing already waiting.
    pub(crate) fn look<'a>(
        &mut self,
        sessions: impl IntoIterator<Item = &'a Session>,
        reading: Option<&SessionId>,
    ) -> Changes {
        let open: Vec<&Session> = sessions.into_iter().filter(|s| s.is_open()).collect();
        let came: Vec<Came> = open
            .iter()
            .filter(|s| Some(&s.id) != reading)
            .filter_map(|s| Some((s, came_to_need(*self.seen.get(&s.id)?, s)?)))
            .map(|(s, why)| Came { chat: s.id.clone(), workspace: s.workspace_id.clone(), title: s.title.clone(), why })
            .collect();
        let needing = open.iter().filter(|s| needs_the_person(s));
        self.workspaces_needing = needing.clone().map(|s| &s.workspace_id).collect::<HashSet<_>>().len();
        // The system keeps a notification after the run of the app that posted it has gone, so one first seen needing
        // the person may have been told of.
        let fresh = needing.clone().filter(|s| !self.seen.contains_key(&s.id)).map(|s| s.id.clone());
        self.told.extend(fresh);
        let still: HashSet<&SessionId> = needing.filter(|s| Some(&s.id) != reading).map(|s| &s.id).collect();
        let went: Vec<SessionId> = self.told.iter().filter(|id| !still.contains(id)).cloned().collect();
        for id in &went {
            self.told.remove(id);
        }
        self.told.extend(came.iter().map(|came| came.chat.clone()));
        self.seen = open.iter().map(|s| (s.id.clone(), Seen::of(s))).collect();
        Changes { came, went }
    }

    /// Counts the chat being read while it still needs them, such as one waiting on an answer, since showing a chat
    /// reads its reply but answers nothing.
    pub(crate) fn workspaces_needing(&self) -> usize {
        self.workspaces_needing
    }
}

fn came_to_need(before: Seen, session: &Session) -> Option<Why> {
    let now = Seen::of(session);
    if now.waiting && !before.waiting {
        Some(Why::WaitingOnYou)
    } else if now.stopped && (!before.stopped || now.reply > before.reply) {
        // A turn that failed again, after one that failed before it, which a look between them didn't see start.
        Some(Why::StoppedShort)
    } else if now.reply > before.reply && session.unread() {
        Some(Why::Finished)
    } else {
        None
    }
}

/// Whether a chat needs the person: with a reply nobody has read, even while its agent works again, waiting on them, or
/// stopped short.
fn needs_the_person(session: &Session) -> bool {
    let now = Seen::of(session);
    now.waiting || now.stopped || session.unread()
}
