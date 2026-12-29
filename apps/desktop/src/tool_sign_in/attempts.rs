//! One browser request can be active per project. Each failed draft belongs to its own server.

use client_core::Hub;
use client_core::records::Snapshot;
use gpui_kit::Context;
use protocol::model::{ProjectId, ToolServerId, ToolSignInId};

use super::{SignInTo, UnderWay};

#[derive(Default)]
pub(crate) struct ToolSigningIn {
    pub(super) hub: Option<Hub>,
    // The newest attempt is the only one that can still be active in its project.
    pub(super) attempts: Vec<(ProjectId, UnderWay)>,
}

impl ToolSigningIn {
    pub(crate) fn in_project<'a>(&'a self, project: &ProjectId) -> impl DoubleEndedIterator<Item = &'a UnderWay> {
        self.attempts.iter().filter_map(move |(owner, attempt)| (owner == project).then_some(attempt))
    }

    pub(crate) fn under_way(&self, project: &ProjectId) -> Option<&UnderWay> {
        self.in_project(project).next_back()
    }

    pub(super) fn find(&self, id: &ToolSignInId) -> Option<&UnderWay> {
        self.attempts.iter().find(|(_, u)| &u.id == id).map(|(_, u)| u)
    }

    pub(super) fn attempt(&mut self, id: &ToolSignInId) -> Option<&mut UnderWay> {
        self.attempts.iter_mut().find(|(_, u)| &u.id == id).map(|(_, u)| u)
    }

    // A late reply or an old menu must only act on the attempt it came from.
    pub(super) fn take(&mut self, id: &ToolSignInId) -> Option<(ProjectId, UnderWay)> {
        let index = self.attempts.iter().position(|(_, u)| &u.id == id)?;
        Some(self.attempts.remove(index))
    }

    pub(crate) fn pending(&self, id: &ToolSignInId) -> bool {
        self.find(id).is_some_and(|u| u.stands.may_wait())
    }

    pub(crate) fn blocking(&self, project: &ProjectId) -> Option<&UnderWay> {
        self.under_way(project).filter(|u| u.stands.may_wait())
    }

    pub(crate) fn blocking_for(&self, project: &ProjectId, server: &ToolServerId) -> Option<&UnderWay> {
        self.blocking(project).or_else(|| {
            self.in_project(project).find(|u| u.to.server_id() == server && !matches!(u.to, SignInTo::Again { .. }))
        })
    }

    pub(super) fn remember(&mut self, project: ProjectId, current: UnderWay) {
        // A new request replaces a saved server’s earlier failure but never another server’s draft.
        self.attempts.retain(|(owner, u)| owner != &project || u.to.server_id() != current.to.server_id());
        self.attempts.push((project, current));
    }

    /// A project or server removed elsewhere no longer has a page to cancel from.
    pub(crate) fn follow(&mut self, records: &Snapshot, cx: &mut Context<Self>) {
        let gone: Vec<_> = self
            .attempts
            .iter()
            .filter(|(project, current)| !current.belongs_to(project, records))
            .map(|(_, current)| current.id.clone())
            .collect();
        for id in gone {
            self.put_away(&id, cx);
        }
    }
}
