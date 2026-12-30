use std::future::ready;

use protocol::model::{Branches, ChangeSummary};
use protocol::worker::worktree_watches::WorktreeWatches;
use protocol::worker::{SummarizeChanges, WatchBranches};
use rrpc::{Change, Context, Feed, Message, Result};

use super::super::worktrees;
use super::service::Service;
use crate::latest::Following;

impl WorktreeWatches for Service {
    fn changes(
        &self,
        _cx: Context,
        request: SummarizeChanges,
    ) -> impl Future<Output = Result<Feed<Option<ChangeSummary>, Option<ChangeSummary>>>> {
        let state = self.state.clone();
        ready(Ok(followed(async move { worktrees::watch_changes(&state, request).await })))
    }

    fn branches(
        &self,
        _cx: Context,
        request: WatchBranches,
    ) -> impl Future<Output = Result<Feed<Option<Branches>, Option<Branches>>>> {
        let state = self.state.clone();
        ready(Ok(followed(async move { worktrees::watch_branches(&state, request).await })))
    }
}

/// Starts the watch once the hub knows the worker has the request, since the watch can wait for a removal to end.
fn followed<T: Message + Clone + Sync>(start: impl Future<Output = Following<T>> + Send + 'static) -> Feed<T, T> {
    Feed::deferred_with(async move {
        let mut following = start.await;
        let (value, through) = following.next().await?;
        Ok((value, through, following))
    })
}

impl<T: Message + Clone + Sync> rrpc::FeedSource<T> for Following<T> {
    async fn next(&mut self) -> Result<Change<T>> {
        let (value, through) = Following::next(self).await?;
        Ok(Change::Value { value, through })
    }
}
