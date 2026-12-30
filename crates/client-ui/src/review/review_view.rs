use std::collections::HashSet;

use client_core::Hub;
use gpui_kit::{Context, EventEmitter};
use protocol::model::{ChangeSummary, CommentId, DiffComment, Observed, WorkspaceId};

use super::comparison::Comparison;
use super::listing::{ChangedEntry, Listing};
use super::one_file::OneFile;

#[derive(Clone, Debug)]
pub enum ReviewEvent {
    Error(String),
    Loaded,
    /// How many files the workspace changes, told as the summary is taken in, and at each moment that reads the
    /// changes again.
    Counted(usize),
}

pub struct Review {
    pub(super) hub: Hub,
    pub(super) workspace_id: WorkspaceId,
    /// A custom range can be closed before another observation arrives.
    pub(super) watched: Option<Observed<ChangeSummary>>,
    pub(super) comparison: Option<Comparison>,
    pub(super) unsupported: Option<client_core::Round>,
    pub(super) listing: Option<Listing>,
    pub(super) diffed: Option<ChangedEntry>,
    pub(super) file: Option<OneFile>,
    /// Client-core's copy, less what's being deleted here.
    pub comments: Vec<DiffComment>,
    pub(super) held: Vec<DiffComment>,
    /// Comments being deleted, still in client-core's copy until the feed says they've gone.
    pub(super) deleting: HashSet<CommentId>,
    /// Whether the worktree can be read. While it can't, as once the workspace is being archived, nothing is read, and
    /// what was read stays.
    pub(super) worktree_readable: bool,
}

impl EventEmitter<ReviewEvent> for Review {}

impl Review {
    /// Nothing is read: [`Self::take_summary`] lists what client-core holds of the changed files.
    pub fn new(
        hub: Hub,
        workspace_id: WorkspaceId,
        held: Vec<DiffComment>,
        worktree_readable: bool,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut this = Self {
            hub,
            workspace_id,
            watched: None,
            comparison: None,
            unsupported: None,
            listing: None,
            diffed: None,
            file: None,
            comments: Vec::new(),
            held: Vec::new(),
            deleting: HashSet::new(),
            worktree_readable,
        };
        this.set_comments(held, cx);
        this
    }

    /// A reconnect mustn't start a worker for every pane. Only an explicit comparison needs a separate list.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        self.say_what_changes(cx);
        if self.comparison.as_ref().is_some_and(Comparison::needs_refresh) {
            self.read_comparison(cx);
        } else {
            self.read_the_file_again_if_it_moved(cx);
        }
    }

    pub(super) fn say_what_changes(&self, cx: &mut Context<Self>) {
        if let Some(listing) = &self.listing {
            cx.emit(ReviewEvent::Counted(listing.changed()));
        }
    }

    /// Nothing is read while it can't, so a file clicked then says it couldn't be read.
    pub fn set_worktree_readable(&mut self, readable: bool, cx: &mut Context<Self>) {
        if self.worktree_readable != readable {
            self.worktree_readable = readable;
            if readable && self.comparison.is_some() {
                self.refresh(cx);
            }
            cx.notify();
        }
    }

    pub fn worktree_readable(&self) -> bool {
        self.worktree_readable
    }

    pub fn source(&self) -> (Hub, WorkspaceId) {
        (self.hub.clone(), self.workspace_id.clone())
    }

    /// Hide totals until the selected comparison or the watched workspace has a usable summary.
    pub fn summary_unknown(&self) -> bool {
        (self.comparison.is_some() || self.watched.is_some()) && self.summary().is_none()
    }

    pub fn has_no_changes(&self) -> bool {
        !self.summary_unknown() && self.listing.as_ref().is_some_and(|listing| listing.changed() == 0)
    }

    pub fn comment(&self, id: &CommentId) -> Option<&DiffComment> {
        self.comments.iter().find(|c| &c.id == id)
    }
}
