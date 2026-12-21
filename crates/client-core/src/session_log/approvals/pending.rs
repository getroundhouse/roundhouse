use std::collections::BTreeMap;
use std::sync::Arc;

use protocol::client::reader::{Body, Item};
use protocol::model::{ApprovalId, OpenApproval, Seq, Session};

use super::super::SessionLog;

/// `through` is the newest event the record had, so what's loaded after it says what has changed since.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecordedApprovals {
    pub open: Vec<OpenApproval>,
    pub through: Seq,
}

impl RecordedApprovals {
    pub fn of(session: &Session) -> Self {
        Self { open: session.open_approvals.clone(), through: session.last_seq }
    }
}

/// Only the requests the session says are still open can outlive the window.
#[derive(Clone, Debug, Default)]
pub(in super::super) struct Apart {
    wanted: BTreeMap<Seq, Request>,
}

#[derive(Clone, Debug, Default)]
struct Request {
    item: Option<Arc<Item>>,
    fetch: Fetch,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Fetch {
    #[default]
    IfMissing,
    Again,
    Asked,
}

impl Apart {
    pub(in super::super) fn keep_if_waiting(&mut self, item: &Arc<Item>) {
        if let Some(request) = self.wanted.get_mut(&item.order.id.seq) {
            request.item = Some(item.clone());
        }
    }
}

impl SessionLog {
    /// Oldest first: those `recorded` says are open, with the requests and answers loaded since.
    pub fn open_approvals(&self, recorded: &RecordedApprovals) -> Vec<&Item> {
        let mut open: Vec<&Item> = recorded
            .open
            .iter()
            .filter_map(|approval| {
                let seq = approval.seq;
                let item = self.item_of(seq).or_else(|| self.apart.wanted.get(&seq)?.item.as_deref())?;
                (item.approval.is_none() && asks(item, &approval.approval_id)).then_some(item)
            })
            .collect();
        // Prompts can move in display order. Requests and decisions stay in order.
        for item in self.items().iter().filter(|item| item.order.id.seq > recorded.through) {
            if let Body::ApprovalRequested { approval_id, .. } = &item.body
                && item.approval.is_none()
                && !open.iter().any(|request| asks(request, approval_id))
            {
                open.push(item);
            } else if let Body::ApprovalResolved { approval_id, .. } = &item.body {
                open.retain(|request| !asks(request, approval_id));
            }
        }
        open
    }

    pub(crate) fn waiting_on(&mut self, recorded: &RecordedApprovals) {
        self.apart.wanted.retain(|seq, _| recorded.open.iter().any(|open| open.seq == *seq));
        for approval in &recorded.open {
            let request = self.apart.wanted.entry(approval.seq).or_default();
            if let Some(item) = self.items.first(approval.seq) {
                request.item = Some(item.clone());
            }
        }
    }

    pub(crate) fn has_requests(&self) -> bool {
        !self.apart.wanted.is_empty()
    }

    pub(crate) fn reconnected(&mut self) {
        for request in self.apart.wanted.values_mut() {
            request.fetch = Fetch::Again;
        }
    }

    /// Marks those it returns as on their way.
    pub(crate) fn requests_to_fetch(&mut self) -> Vec<Seq> {
        let mut missing = Vec::new();
        for (&seq, request) in &mut self.apart.wanted {
            if request.fetch == Fetch::Again || (request.fetch == Fetch::IfMissing && request.item.is_none()) {
                request.fetch = Fetch::Asked;
                missing.push(seq);
            }
        }
        missing
    }

    /// A missing request waits for the next subscription. A visible request may already carry a linked decision.
    pub(crate) fn install_request(&mut self, seq: Seq, item: Option<Item>) {
        let Some(request) = self.apart.wanted.get_mut(&seq) else { return };
        let Some(item) =
            item.filter(|item| item.order.id.seq == seq && matches!(item.body, Body::ApprovalRequested { .. }))
        else {
            request.fetch = Fetch::Asked;
            return;
        };
        request.fetch = Fetch::IfMissing;
        if self.items.first(seq).is_none() && request.item.as_ref().is_none_or(|item| item.approval.is_none()) {
            request.item = Some(Arc::new(item));
        }
        self.changes.requests_fetched = true;
    }
}

fn asks(request: &Item, id: &ApprovalId) -> bool {
    matches!(&request.body, Body::ApprovalRequested { approval_id, .. } if approval_id == id)
}
