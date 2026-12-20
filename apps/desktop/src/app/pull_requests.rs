//! The selected workspace is followed at its own level, so its changed files and its pull request's bar come. The hub
//! reads them as often as that needs and sends what changes, so the app asks nothing again on a timer.

use client_core::{FollowedWorkspace, RecordsFeed};

use super::AppView;

pub(super) struct Shown {
    feed: RecordsFeed,
    in_full: Option<FollowedWorkspace>,
}

impl AppView {
    pub(super) fn start_showing(&mut self, feed: &RecordsFeed) {
        self.shown = Some(Shown { feed: feed.clone(), in_full: None });
        self.say_what_shows();
    }

    /// The hub then sends the selected workspace's changed files and its pull request's checks, history and stack,
    /// reads its pull request more often, and has its worker watch its files.
    pub(super) fn say_what_shows(&mut self) {
        let Some(shown) = &mut self.shown else { return };
        let selected = self.selection.workspace().filter(|_| self.archived.is_none());
        if shown.in_full.as_ref().map(FollowedWorkspace::workspace) != selected {
            shown.in_full = selected.map(|id| shown.feed.follow_workspace(id));
        }
    }
}
