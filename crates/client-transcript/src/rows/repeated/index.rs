//! A call stays in its own log row. Appending a call can extend only the last run, even when that run
//! hasn't reached three calls yet. Members look up the current count when drawn.

use std::collections::HashMap;
use std::ops::Range;

use ::transcript::calls::{in_the_background, shown_by_another_item, typed};
use ::transcript::visible_call;
use client_core::session_log::{Position, SessionLog};
use protocol::capability::calls::{Call, CallKind};
use protocol::capability::setup::ServerName;
use protocol::client::reader::Item;
use protocol::event::ContentBlock;
use protocol::model::ToolUseId;

use super::super::rendering::drawn_in_row;
use crate::TranscriptList;
use crate::folds::Fold;
use crate::item_key::ItemKey;
use crate::rows::key_of;
use crate::transcript::Model;

pub(crate) const MIN_CALLS: usize = 3;

#[derive(Default)]
pub(crate) struct Groups {
    runs: Vec<Group>,
    /// Run and place within it, both zero-based.
    positions: HashMap<ItemKey, (usize, usize)>,
    last: Option<Tool>,
}

pub(in crate::rows) struct Member {
    pub(super) group: Group,
    pub(super) index: usize,
}

#[derive(Clone, PartialEq, Eq)]
pub(super) struct Group {
    key: ItemKey,
    rows: Range<usize>,
    pub(super) count: usize,
    pub(super) kind: CallKind,
}

impl Member {
    pub(in crate::rows) fn key(&self) -> &ItemKey {
        &self.group.key
    }
}

/// Use identifiers, since different tools can have the same displayed name.
#[derive(PartialEq, Eq)]
struct Tool {
    kind: CallKind,
    server: Option<ServerName>,
    name: Option<String>,
}

impl Tool {
    fn of(item: &Item, call: &Call) -> Option<Self> {
        if matches!(call, Call::Unknown)
            || item.reply.as_ref().map_or(item.dropped.is_some(), |r| r.is_error || r.denied.is_some())
        {
            return None;
        }
        let background = item.background.is_some() || item.reply.as_ref().is_some_and(|r| in_the_background(&r.output));
        let kind = typed::group_kind(call, background, ::transcript::chunked(item))?;
        let mut tool = Self { kind, server: None, name: None };
        if let Call::Mcp { server, tool: name, .. } = call {
            tool.server = Some(server.clone());
            tool.name = Some(name.clone());
        } else if let Call::Other { tool: name, .. } = call {
            tool.name = Some(name.clone());
        }
        Some(tool)
    }
}

impl Groups {
    pub(in crate::rows) fn member(&self, key: &ItemKey) -> Option<Member> {
        let &(run, index) = self.positions.get(key)?;
        let group = &self.runs[run];
        (group.count >= MIN_CALLS).then(|| Member { group: group.clone(), index })
    }

    pub(crate) fn read(log: &SessionLog, proposal: impl Fn(&ToolUseId) -> bool) -> Self {
        let mut groups = Self::default();
        groups.extend(log, 0, proposal);
        groups
    }

    /// A patch can change a result without moving its call. Only a shared prefix can keep its groups.
    pub(crate) fn unchanged_prefix(before: &SessionLog, log: &SessionLog) -> usize {
        let previous = before.items();
        if previous.len() <= log.items().len()
            && previous.iter().zip(log.items()).all(|(a, b)| std::sync::Arc::ptr_eq(a, b))
        {
            previous.len()
        } else {
            0
        }
    }

    fn extend(&mut self, log: &SessionLog, first: usize, proposal: impl Fn(&ToolUseId) -> bool) {
        let items = log.items();
        let mut next =
            items[..first].last().and_then(|i| Position::of_place(i.order.position).row()).map_or(0, |row| row + 1);
        for item in &items[first..] {
            let Some(row) = Position::of_place(item.order.position).row() else { continue };
            if row > next && !log.holds(next..row) {
                self.last = None;
            }
            next = row + 1;
            if !drawn_in_row(item) {
                continue;
            }
            let Some(content) = item.block() else {
                self.last = None;
                continue;
            };
            match content {
                ContentBlock::Call { .. } if visible_call(content).is_none() => {}
                ContentBlock::Call { call, .. } if shown_by_another_item(call, item.reply.as_deref()) => {}
                ContentBlock::Call { id, call } => {
                    if !proposal(id)
                        && let Some(tool) = Tool::of(item, call)
                    {
                        self.push_call(key_of(item), row, tool);
                    } else {
                        self.last = None;
                    }
                }
                ContentBlock::CallResult { .. } if item.paired.is_some() => {}
                ContentBlock::Unknown => {}
                ContentBlock::Thinking { text } if text.is_empty() => {}
                ContentBlock::Text { .. }
                | ContentBlock::Thinking { .. }
                | ContentBlock::Image { .. }
                | ContentBlock::CallResult { .. } => self.last = None,
            }
        }
    }

    fn push_call(&mut self, key: ItemKey, row: usize, tool: Tool) {
        if self.last.as_ref() != Some(&tool) {
            self.runs.push(Group { key: key.clone(), rows: row..row + 1, count: 0, kind: tool.kind });
            self.last = Some(tool);
        }
        let run = self.runs.len() - 1;
        let group = &mut self.runs[run];
        self.positions.insert(key, (run, group.count));
        group.count += 1;
        group.rows.end = row + 1;
    }

    /// Only the previous header and the previous last call can change when a run grows.
    pub(super) fn update(
        &mut self,
        log: &SessionLog,
        first: usize,
        proposal: impl Fn(&ToolUseId) -> bool,
        mut redraw: impl FnMut(Range<usize>),
    ) {
        if first == 0 {
            let new = Self::read(log, proposal);
            self.changed_from(&new, &mut redraw);
            new.changed_from(self, &mut redraw);
            *self = new;
            return;
        }
        let last = self.runs.last().map(|run| (self.runs.len() - 1, run.rows.clone(), run.count));
        self.extend(log, first, proposal);
        let Some((i, rows, count)) = last else { return };
        if self.runs[i].count >= MIN_CALLS && self.runs[i].count > count {
            redraw(rows.start..rows.start + 1);
            if rows.len() > 1 {
                redraw(rows.end - 1..rows.end);
            }
        }
    }

    fn changed_from(&self, before: &Self, redraw: &mut impl FnMut(Range<usize>)) {
        for run in self.runs.iter().filter(|run| run.count >= MIN_CALLS) {
            if !before.member(&run.key).is_some_and(|old| old.group == *run) {
                redraw(run.rows.clone());
            }
        }
    }
}

impl Model {
    pub(crate) fn regroup(&mut self, log: &SessionLog, first: usize, list: &TranscriptList) {
        self.groups.update(log, first, |id| self.proposals.contains_key(id), |rows| list.out_of_date(rows));
    }

    /// A click and Find can each change the height of more than the one row they act on.
    pub(crate) fn choose_fold(&mut self, key: ItemKey, fold: Fold, open: bool, list: &TranscriptList) {
        if fold == Fold::Calls
            && self.folds.is_open(&key, fold) != open
            && let Some(member) = self.groups.member(&key)
        {
            list.out_of_date(member.group.rows);
        }
        self.folds.choose(key, fold, open);
    }
}
