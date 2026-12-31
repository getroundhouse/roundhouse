use client_core::{ClientError, refusals};
use gpui_kit::Context;
use protocol::client::Outcome;
use protocol::client::workspaces::WorkspacesClient;
use protocol::comparison::{Compared, DiffRange};
use protocol::model::CommitId;
use rrpc::Query;

use super::{Review, ReviewEvent};
use crate::{QueryTask, replace_query};

pub(super) struct Comparison {
    range: DiffRange,
    query: Query<Outcome<Compared>>,
    task: Option<QueryTask>,
    result: Option<Result<Compared, String>>,
}

impl Comparison {
    pub(super) fn needs_refresh(&self) -> bool {
        let historical = self.range.tip.is_some() && matches!(self.result, Some(Ok(_)));
        self.reconnected() || (!historical && self.task.is_none())
    }

    pub(super) fn reconnected(&self) -> bool {
        self.query.needs_refresh()
    }
}

impl Review {
    /// A hub can offer comparisons while retaining a worker that predates them.
    pub(super) fn unsupported(&self) -> bool {
        self.unsupported == Some(self.hub.round())
    }

    pub(super) fn use_watched_changes(&mut self, cx: &mut Context<Self>) {
        self.unsupported = Some(self.hub.round());
        if self.comparison.is_some() {
            self.compare(None, cx);
        }
        cx.notify();
    }

    /// Select a range for this view. Returning to the default uses the latest watched summary immediately.
    pub fn compare(&mut self, range: Option<DiffRange>, cx: &mut Context<Self>) {
        if self.comparison() == range.as_ref() {
            self.refresh(cx);
            return;
        }
        self.comparison = range.map(|range| {
            let api: WorkspacesClient = self.hub.client();
            let query = api.compare(self.workspace_id.clone(), range.clone());
            Comparison { range, query, task: None, result: None }
        });
        self.clear_file(cx);
        self.list_again(cx);
        self.read_comparison(cx);
    }

    /// A branch can move even when the tip is a commit and a read of the old base is still pending.
    /// The default list follows the workspace subscription.
    pub fn refresh_after_base_change(&mut self, cx: &mut Context<Self>) {
        self.read_comparison(cx);
    }

    pub fn comparison(&self) -> Option<&DiffRange> {
        self.comparison.as_ref().map(|comparison| &comparison.range)
    }

    pub fn comparison_error(&self) -> Option<&str> {
        let Err(message) = self.comparison.as_ref()?.result.as_ref()? else { return None };
        Some(message)
    }

    /// The resolved commit on the new side. Check the selected range while the list is loading.
    pub fn tip_commit(&self) -> Option<&CommitId> {
        self.compared()?.tip.as_ref()
    }

    pub(super) fn compared(&self) -> Option<&Compared> {
        let Ok(compared) = self.comparison.as_ref()?.result.as_ref()? else { return None };
        Some(compared)
    }

    /// A worktree change supersedes even a pending read. Drop its task before admitting the replacement.
    pub(super) fn read_comparison(&mut self, cx: &mut Context<Self>) {
        let Some(comparison) = &mut self.comparison else { return };
        if !self.worktree_readable {
            return;
        }
        let reset = comparison.reconnected() || matches!(comparison.result, Some(Err(_)));
        replace_query(&mut comparison.task, &mut comparison.query, cx, Self::received_comparison);
        if reset && comparison.result.take().is_some() {
            self.clear_file(cx);
            self.list_again(cx);
        }
    }

    fn received_comparison(&mut self, answer: rrpc::Result<Outcome<Compared>>, cx: &mut Context<Self>) {
        let Some(comparison) = &mut self.comparison else { return };
        comparison.task = None;
        if comparison.reconnected() {
            self.read_comparison(cx);
            return;
        }
        let result = answer.map_err(ClientError::from).and_then(|outcome| outcome.into_result().map_err(Into::into));
        if result.as_ref().is_err_and(ClientError::is_unsupported) {
            self.use_watched_changes(cx);
            return;
        }
        comparison.result = Some(result.map_err(|error| refusals::couldnt("compare changes", &error)));
        if self.comparison_error().is_some() {
            self.clear_file(cx);
        }
        self.list_again(cx);
    }

    fn clear_file(&mut self, cx: &mut Context<Self>) {
        self.file = None;
        if self.diffed.is_some() {
            cx.emit(ReviewEvent::Loaded);
        }
    }
}
