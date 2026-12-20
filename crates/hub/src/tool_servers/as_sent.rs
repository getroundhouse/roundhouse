//! What tells whether an agent has a server as it is now, with nothing of what it's known by but whether that's the
//! same.

use std::collections::{BTreeSet, HashMap};

use protocol::model::{ToolServerId, ToolServerPlace, ToolSignInId};
use protocol::worker::ProxiedServer;

/// It has no key and no token in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ServersAsSent(HashMap<ToolServerId, ServerAsSent>);

/// A rename leaves it the same, and so does its URL spelled otherwise.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ServerAsSent {
    place: ToolServerPlace,
    query: Option<String>,
    known_by: KnownBy,
    /// The last change of it that the person saved though the hub couldn't use the server.
    saved_anyway: Option<Change>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum KnownBy {
    /// Renewing it leaves it the same.
    SignIn(ToolSignInId),
    NeedsSignIn,
    Header(Change),
}

/// Each higher than the one before, for as long as this hub runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct Change(u64);

impl Change {
    fn next(&mut self) -> Change {
        self.0 += 1;
        *self
    }
}

impl ServersAsSent {
    /// `None` for one workers aren't sent, and one that needs signing in to.
    pub(crate) fn of(&self, id: &ToolServerId) -> Option<&ServerAsSent> {
        self.0.get(id).filter(|server| server.known_by != KnownBy::NeedsSignIn)
    }

    /// Every one workers are sent, one that needs signing in to too, since a worker serves it.
    pub(crate) fn ids(&self) -> BTreeSet<ToolServerId> {
        self.0.keys().cloned().collect()
    }

    pub(crate) fn set(&mut self, id: ToolServerId, server: ServerAsSent) {
        self.0.insert(id, server);
    }

    pub(super) fn of_only<'a>(&self, ids: impl IntoIterator<Item = &'a ToolServerId>) -> Self {
        let kept = ids.into_iter().filter_map(|id| Some((id.clone(), self.0.get(id)?.clone())));
        Self(kept.collect())
    }

    /// `saved_anyway` is whether the person saved what has changed though the hub couldn't use it.
    pub(super) fn after(
        &self,
        was: Option<&ProxiedServer>,
        now: &ProxiedServer,
        signed_in_by: Option<ToolSignInId>,
        saved_anyway: bool,
        last: &mut Change,
    ) -> ServerAsSent {
        let before = self.0.get(&now.id);
        let known_by = match (signed_in_by, now.sign_in) {
            (Some(by), _) => KnownBy::SignIn(by),
            (None, Some(_)) => KnownBy::NeedsSignIn,
            (None, None) => match before.map(|before| &before.known_by) {
                Some(KnownBy::Header(since)) if was.is_some_and(|was| was.header == now.header) => {
                    KnownBy::Header(*since)
                }
                Some(KnownBy::Header(_) | KnownBy::SignIn(_) | KnownBy::NeedsSignIn) | None => {
                    KnownBy::Header(last.next())
                }
            },
        };
        let saved_before = before.and_then(|before| before.saved_anyway);
        let query = now.url.query().map(str::to_owned);
        let now = ServerAsSent { place: now.url.place(), query, known_by, saved_anyway: saved_before };
        if saved_anyway && before != Some(&now) {
            return ServerAsSent { saved_anyway: Some(last.next()), ..now };
        }
        now
    }
}

impl ServerAsSent {
    /// What it's known by changes none of its tools, and goes with the agent's next call.
    pub(crate) fn lists_other_tools_than(&self, had: &ServerAsSent) -> bool {
        self.place != had.place || self.query != had.query || self.saved_anyway > had.saved_anyway
    }
}
