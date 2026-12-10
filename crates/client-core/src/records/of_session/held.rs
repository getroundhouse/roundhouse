use std::cell::OnceCell;
use std::collections::HashMap;
use std::sync::Arc;

use protocol::model::{Level, Rev, SessionId};

use super::super::Taken;
use super::super::by_revision::ByRevision;
use super::super::snapshot::SessionsListed;
use super::OfSession;

#[derive(Debug)]
pub(crate) struct BySession<R: OfSession> {
    held: ByRevision<R>,
    /// How many subscriptions follow each session whose records are kept.
    wanted: HashMap<SessionId, usize>,
    taken: Taken,
    shown: OnceCell<Arc<SessionsListed<R>>>,
}

impl<R: OfSession> Default for BySession<R> {
    fn default() -> Self {
        BySession {
            held: ByRevision::default(),
            wanted: HashMap::new(),
            taken: Taken::default(),
            shown: OnceCell::new(),
        }
    }
}

impl<R: OfSession> BySession<R> {
    pub(crate) fn apply(&mut self, record: R) -> bool {
        if !self.wanted.contains_key(record.session()) {
            return false;
        }
        self.changed(|held, taken| held.apply(record, taken))
    }

    pub(crate) fn apply_list(&mut self, session: &SessionId, list: Vec<R>, at: Rev) -> bool {
        if !self.wanted.contains_key(session) {
            return false;
        }
        let list = list.into_iter().filter(|record| record.session() == session);
        let level = Level::Session { id: session.clone() };
        self.changed(|held, taken| held.apply_list(&level, at, list, taken))
    }

    pub(crate) fn remove(&mut self, session: &SessionId, id: R::Id, rev: Rev) -> bool {
        if !self.wanted.contains_key(session) {
            return false;
        }
        self.changed(|held, taken| held.remove(&(session.clone(), id), rev, taken))
    }

    pub(crate) fn want(&mut self, session: SessionId) {
        *self.wanted.entry(session).or_default() += 1;
    }

    pub(crate) fn forget(&mut self, session: &SessionId) -> bool {
        let Some(wanted) = self.wanted.get_mut(session) else { return false };
        *wanted -= 1;
        if *wanted > 0 {
            return false;
        }
        self.wanted.remove(session);
        self.changed(|held, _| held.let_go(&Level::Session { id: session.clone() }))
    }

    pub(crate) fn follows(&self, session: &SessionId) -> bool {
        self.wanted.contains_key(session)
    }

    pub(crate) fn connected_again(&mut self) {
        self.held.connected_again(&mut self.taken);
    }

    pub(in super::super) fn listed(&self) -> Arc<SessionsListed<R>> {
        let listed = self.shown.get_or_init(|| {
            let mut sessions: HashMap<&SessionId, Vec<(Arc<R>, Taken)>> = HashMap::new();
            for ((session, _), held) in &self.held.held {
                sessions.entry(session).or_default().push((held.copy.clone(), held.taken));
            }
            Arc::new(SessionsListed::of(sessions.into_iter()))
        });
        listed.clone()
    }

    #[cfg(any(test, feature = "testing"))]
    pub(in super::super) fn max_rev(&self) -> Rev {
        self.held.max_rev()
    }

    fn changed(&mut self, change: impl FnOnce(&mut ByRevision<R>, &mut Taken) -> bool) -> bool {
        let changed = change(&mut self.held, &mut self.taken);
        if changed {
            self.shown.take();
        }
        changed
    }
}
