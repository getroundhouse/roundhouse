//! Which of the hub's groups a call is in.

use std::ops::Range;
use std::sync::Arc;

use ::transcript::calls::repeated::tool;
use client_core::session_log::{Position, SessionLog};
use protocol::capability::calls::CallKind;
use protocol::client::reader::{Item, Order};
use protocol::client::window::CallGroup;
use protocol::event::ContentBlock;

use crate::TranscriptList;
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::transcript::Model;

/// As the list was last told of them.
#[derive(Default)]
pub(crate) struct CallGroups(Arc<[CallGroup]>);

pub(in crate::rows) struct Member {
    pub(super) group: CallGroup,
    at: Order,
    pub(super) kind: CallKind,
}

impl Member {
    pub(in crate::rows) fn key(&self) -> ItemKey {
        ItemKey::of_group(&self.group)
    }

    /// Its row has the group's line.
    pub(super) fn is_head(&self) -> bool {
        self.at == self.group.head
    }

    pub(in crate::rows) fn is_last(&self) -> bool {
        self.at == self.group.last
    }
}

impl CallGroups {
    pub(crate) fn of(log: &SessionLog) -> Self {
        Self(Arc::clone(log.groups()))
    }

    pub(in crate::rows) fn member(&self, item: &Item) -> Option<Member> {
        let ContentBlock::Call { call, .. } = item.block()? else { return None };
        let at = item.order;
        let group = *self.0.get(self.0.partition_point(|group| group.last < at))?;
        (group.head <= at).then(|| Member { group, at, kind: tool(item).map_or(call.kind(), |tool| tool.kind) })
    }

    /// A group is measured again where it starts and ends, or all through if it's new or gone.
    pub(crate) fn update(&mut self, log: &SessionLog, mut redraw: impl FnMut(Range<usize>)) {
        if Arc::ptr_eq(&self.0, log.groups()) {
            return;
        }
        let before = std::mem::replace(self, Self::of(log));
        let same = |groups: &Self, group: &CallGroup| groups.0.iter().find(|other| other.first == group.first).copied();
        for group in before.0.iter().filter(|group| same(self, group).is_none()) {
            redraw(rows(group.head, group.last));
        }
        for group in &*self.0 {
            let Some(old) = same(&before, group) else {
                redraw(rows(group.head, group.last));
                continue;
            };
            if old.calls != group.calls || old.head != group.head {
                redraw(rows(old.head, group.head));
            }
            if old.last != group.last {
                redraw(rows(old.last, group.last));
            }
        }
    }
}

fn rows(a: Order, b: Order) -> Range<usize> {
    let row = |order: Order| Position::of_place(order.position).row().unwrap_or(0);
    let (a, b) = (row(a), row(b));
    a.min(b)..a.max(b) + 1
}

impl Model {
    /// A click and Find can each change the height of more than the one row they act on.
    pub(crate) fn choose_fold(&mut self, key: ItemKey, fold: Fold, open: bool, list: &TranscriptList) {
        if fold == Fold::Calls
            && self.folds.is_open(&key, fold) != open
            && let Some(group) = self.call_groups.0.iter().find(|group| ItemKey::of_group(group) == key)
        {
            list.out_of_date(rows(group.head, group.last));
        }
        self.folds.choose(key, fold, open);
    }
}
