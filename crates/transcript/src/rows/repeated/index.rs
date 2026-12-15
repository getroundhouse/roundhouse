//! A call stays in its own log row. Appending a call can extend only the last run, even when that run
//! hasn't reached three calls yet. Members look up the current count when drawn.

use std::collections::HashMap;
use std::ops::Range;

use client_core::calls::{Only, Recorded, ToolCall, in_the_background};
use client_core::session_log::{Changes, Position, SessionLog};
use protocol::capability::calls::{Call, CallKind};
use protocol::capability::setup::ServerName;
use protocol::event::{ContentBlock, EventBody};
use protocol::model::ToolUseId;

use super::super::around::{block_key, blocks_of, drawn_with_its_call};
use super::super::message::visible_call;
use super::super::rendering::drawn_in_row;
use crate::TranscriptList;
use crate::folds::Fold;
use crate::item_key::ItemKey;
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
    fn of(call: &Call, background: bool) -> Self {
        let mut tool = Self { kind: call.kind(), server: None, name: None };
        if let Call::Mcp { server, tool: name, .. } = call {
            tool.server = Some(server.clone());
            tool.name = Some(name.clone());
        } else if let Call::Other { tool: name, .. } = call {
            tool.name = Some(name.clone());
        } else if !background
            && let Call::Command(_) = call
            && let ToolCall::Command(command) = ToolCall::read(Recorded::Typed(call))
        {
            tool.kind = match command.only {
                Some(Only::Reads(_)) => CallKind::Read,
                Some(Only::Searches(_)) => CallKind::Search,
                None => CallKind::Command,
            };
        }
        tool
    }
}

enum Revision {
    Separate,
    Background,
}

/// Only these outcomes can change a call that's already on screen.
fn revisions(log: &SessionLog, first: usize) -> HashMap<&ToolUseId, Revision> {
    let mut changed = HashMap::new();
    for event in log.loaded_from(first) {
        if let EventBody::ToolCallDropped { tool_use_id } = &event.body {
            changed.insert(tool_use_id, Revision::Separate);
        }
        for block in blocks_of(&event.body) {
            let ContentBlock::CallResult { tool_use_id, is_error, denied, output, .. } = block else { continue };
            if *is_error || denied.is_some() {
                changed.insert(tool_use_id, Revision::Separate);
            } else if in_the_background(output) && drawn_with_its_call(log, event.seq, tool_use_id).is_some() {
                changed.entry(tool_use_id).or_insert(Revision::Background);
            }
        }
    }
    changed
}

impl Groups {
    pub(in crate::rows) fn member(&self, key: &ItemKey) -> Option<Member> {
        let &(run, index) = self.positions.get(key)?;
        let group = &self.runs[run];
        (group.count >= MIN_CALLS).then(|| Member { group: group.clone(), index })
    }

    pub(crate) fn read(log: &SessionLog, proposal: impl Fn(&ToolUseId) -> bool) -> Self {
        let mut groups = Self::default();
        groups.extend(log, 0, &revisions(log, 0), proposal);
        groups
    }

    fn extend(
        &mut self,
        log: &SessionLog,
        first: usize,
        changes: &HashMap<&ToolUseId, Revision>,
        proposal: impl Fn(&ToolUseId) -> bool,
    ) {
        let mut next = first;
        for event in log.loaded_from(first) {
            let Some(row) = Position::of(event).row() else { continue };
            if row != next {
                self.last = None;
            }
            next = row + 1;
            let Some(event) = drawn_in_row(log, event) else { continue };
            let (EventBody::Assistant { blocks, .. } | EventBody::AgentUser { blocks, .. }) = &event.body else {
                self.last = None;
                continue;
            };
            for (block, content) in blocks.iter().enumerate() {
                match content {
                    ContentBlock::Call { .. } if visible_call(content).is_none() => {}
                    ContentBlock::Call { id, call } => {
                        let revision = changes.get(id);
                        if proposal(id) || matches!(call, Call::Unknown) || matches!(revision, Some(Revision::Separate))
                        {
                            self.last = None;
                            continue;
                        }
                        let tool = Tool::of(call, matches!(revision, Some(Revision::Background)));
                        self.push_call(block_key(event.seq, &event.body, block), row, tool);
                    }
                    ContentBlock::CallResult { tool_use_id, .. }
                        if drawn_with_its_call(log, event.seq, tool_use_id).is_some() => {}
                    ContentBlock::Unknown => {}
                    ContentBlock::Thinking { text } if text.is_empty() => {}
                    ContentBlock::Text { .. }
                    | ContentBlock::Thinking { .. }
                    | ContentBlock::Image { .. }
                    | ContentBlock::CallResult { .. } => self.last = None,
                }
            }
        }
        if next != log.row_count() {
            self.last = None;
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
        if first == 0 || !revisions(log, first).is_empty() {
            let new = Self::read(log, proposal);
            self.changed_from(&new, &mut redraw);
            new.changed_from(self, &mut redraw);
            *self = new;
            return;
        }
        let last = self.runs.last().map(|run| (self.runs.len() - 1, run.rows.clone()));
        self.extend(log, first, &HashMap::new(), proposal);
        let Some((i, rows)) = last else { return };
        if self.runs[i].count >= MIN_CALLS && self.runs[i].rows.end > rows.end {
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
    /// A page can leave memory without a row changing. Rebuild when the loaded history changes under us.
    pub(crate) fn update_groups(
        &mut self,
        before: &SessionLog,
        log: &SessionLog,
        changes: &Changes,
        list: &TranscriptList,
    ) {
        let first = before.row_count();
        let added = log.row_count().saturating_sub(first);
        if changes.rows.as_ref().is_some_and(|rows| rows.start < first)
            || log.loaded_events() != before.loaded_events() + added
        {
            self.regroup(log, 0, list);
        } else if added > 0 {
            self.regroup(log, first, list);
        }
    }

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
