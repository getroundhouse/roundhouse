//! Tests and dictation evaluations can supply a stretch of recorded events without opening a hub.
//! Use the hub's item builder for those inputs. Real readers only accept items.

use std::borrow::Borrow;
use std::sync::Arc;

use hub_transcript::reader::{Input, Link, apply, full_item, member_count};
use hub_transcript::{Role, placement};
use protocol::client::reader::{Body, Document, Item, ItemId, Order, Request};
use protocol::client::window::{CallGroup, Window};
use protocol::event::{About, ContentBlock, EventBody, SessionEvent};
use protocol::model::{PromptFrom, PromptLine, Seq, SettledAt, ToolUseId};
use transcript::calls::repeated::{Groups, in_group};

use super::log::Fill;
use super::{Position, SessionLog};

pub const MAX_LOADED_EVENTS: usize = 2000;

impl SessionLog {
    /// A page in display order, including any gaps left by filtering.
    pub fn from_items(document: &Document, items: Vec<Item>) -> Self {
        let mut log = Self::new(items.last().map_or_default(|i| i.order.position));
        log.window = Some(Window::LATEST);
        log.fill = Fill::Complete;
        log.install(document, items.into_iter().map(Arc::new).collect());
        log.find_groups();
        log
    }

    /// Supply the events of one document, in recording order.
    pub fn apply_event(&mut self, event: impl Borrow<SessionEvent>) {
        let event = event.borrow();
        let position = Position::of_place(event.place);
        let Some(row) = position.row() else { return };
        let seq = event.seq;
        if seq <= self.through && self.item_of(seq).is_some() {
            return;
        }
        self.through = self.through.max(seq);
        self.last = self.last.max(position);
        self.touched(row..self.row_count() + 1);
        Arc::make_mut(&mut self.tail).on_event(seq, event.run, &event.body);
        if matches!(event.body, EventBody::TurnEnded { .. }) {
            self.changes.turns_ended += 1;
        }
        let settlement = SettledAt::of(event);
        if let Some((prompt, at)) = settlement {
            self.settle_fixture(prompt, at);
        }
        if settlement.is_none_or(|(prompt, _)| self.item_of(prompt).is_none()) {
            for member in 0..member_count(&event.body) {
                let Some(mut item) = recorded(event, member) else { continue };
                self.recorded(&item);
                self.outline.saw(&item);
                self.link_fixture(&event.body, &mut item);
                let items = Arc::make_mut(&mut self.items).edit();
                let index = items.partition_point(|prior| prior.order < item.order);
                items.insert(index, Arc::new(item));
            }
        }
        self.place_prompts();
        let items = Arc::make_mut(&mut self.items).edit();
        items.drain(..items.len().saturating_sub(MAX_LOADED_EVENTS));
        self.find_groups();
    }

    pub fn loaded_items(&self) -> &[Arc<Item>] {
        self.items()
    }

    /// As a hub that has more of the chat says them.
    #[must_use]
    pub fn with_groups(self, groups: Vec<CallGroup>) -> Self {
        Self { groups: groups.into(), ..self }
    }

    /// As the hub would of these items.
    fn find_groups(&mut self) {
        let (Some(first), Some(last)) = (self.items().first(), self.items().last()) else { return };
        let mut groups = Groups::within(first.order..=last.order);
        for item in self.items() {
            let _ = groups.push(item.order, in_group(item));
        }
        self.groups = groups.finish().into();
    }

    fn settle_fixture(&mut self, seq: Seq, at: SettledAt) {
        if let Some(previous) = self.outline.line(seq).and_then(PromptLine::settled_place) {
            let row = Self::row_at(previous);
            self.touched(row..row + 1);
        }
        self.outline.settle(seq, at);
        let Some(item) = self.item_of(seq) else { return };
        let row = Self::row_at(item.order.position.min(item.place));
        if let Body::UserPrompt { from: PromptFrom::QuestionReply { asked, .. }, .. } = &item.body {
            self.settle_answer(*asked, seq, at);
        }
        self.touched(row..row + 1);
    }

    /// A later answer or withdrawal supersedes this one, even if this prompt is taken late.
    fn settle_answer(&mut self, asked: Seq, seq: Seq, at: SettledAt) {
        let items = Arc::make_mut(&mut self.items).edit();
        let Some(last) = items.iter().rev().find(|item| {
            matches!(item.body, Body::UserPrompt { from: PromptFrom::QuestionReply { asked: id, .. }, .. } if id == asked)
        }) else { return };
        let source = last.order.id;
        if source.seq != seq {
            return;
        }
        let Body::UserPrompt { client_msg_id, prompt, from } = last.body.clone() else { return };
        let event = EventBody::UserPrompt { client_msg_id, prompt, from };
        let settled = at.how.map(|how| (at.seq, how));
        let answer =
            Link { role: Role::Answer, source, event: &event, task: None, child: None, preview: None, settled };
        if let Some(question) = items.iter_mut().find(|item| item.order.id.seq == asked)
            && matches!(question.body, Body::QuestionAsked { withdrawn: None, .. })
        {
            apply(Arc::make_mut(question), &[answer]);
        }
    }

    fn place_prompts(&mut self) {
        let items = Arc::make_mut(&mut self.items).edit();
        for item in &mut *items {
            let Body::UserPrompt { from, .. } = &item.body else { continue };
            let seq = item.order.id.seq;
            let line = self.outline.line(seq).filter(|line| line.settled().is_some_and(|at| at.seq <= self.through));
            let settled = line.and_then(PromptLine::settled).and_then(|at| Some((at.seq, at.how?)));
            let delivery = placement::delivery(settled);
            let unconfirmed = placement::unconfirmed(settled);
            let position = if let PromptFrom::QuestionReply { asked_at, .. } = from {
                *asked_at
            } else {
                line.and_then(PromptLine::settled_place).unwrap_or_else(|| self.last.next().place())
            };
            if item.order.position != position || item.delivery != delivery || item.unconfirmed != unconfirmed {
                let item = Arc::make_mut(item);
                item.order.position = position;
                item.delivery = delivery;
                item.unconfirmed = unconfirmed;
                self.outline.rows_moved();
            }
        }
        items.sort_by_key(|item| item.order);
    }

    fn link_fixture(&mut self, body: &EventBody, item: &mut Item) {
        let source = item.order.id;
        let link = |role| Link { role, source, event: body, task: None, child: None, preview: None, settled: None };
        let mut changed = None;
        let items = Arc::make_mut(&mut self.items).edit();
        if let Body::ApprovalResolved { approval_id, .. } = &item.body
            && let Some(asked) = items.iter_mut().find(|i| {
                matches!(&i.body,
                Body::ApprovalRequested { approval_id: id, .. } if approval_id == id)
            })
            && let Body::ApprovalRequested { request, asked_by, .. } = &asked.body
        {
            item.request =
                Some(Box::new(Request { asks: request.asks.clone(), asked_by: asked_by.clone(), denial_shown: false }));
            changed = Some(asked.order.position);
            apply(Arc::make_mut(asked), &[link(Role::Resolution)]);
        }
        if let Some(ContentBlock::CallResult { tool_use_id, denied, .. }) = item.block() {
            if denied.is_some() {
                denial(items, tool_use_id, link(Role::Denial));
            }
            if let Some(call) = call(items, tool_use_id) {
                changed = Some(call.order.position);
                apply(call, &[link(Role::Result)]);
                item.paired = Some(call.order.id);
            }
        }
        if let Body::ToolCallDropped { tool_use_id } = &item.body
            && let Some(call) = call(items, tool_use_id)
        {
            changed = Some(call.order.position);
            apply(call, &[link(Role::Dropped)]);
        }
        if let Some(command) = command_of(items, body) {
            changed = Some(command.order.position);
            apply(command, &[link(Role::Command)]);
        }
        if let Some(position) = changed {
            let row = Self::row_at(position);
            self.touched(row..row + 1);
            return;
        }
        let (target, role) = if let Body::GoalResolved { blocked, .. } = item.body {
            (blocked, Role::Goal)
        } else if let Body::QuestionWithdrawn { asked, .. }
        | Body::UserPrompt { from: PromptFrom::QuestionReply { asked, .. }, .. } = item.body
        {
            (asked, Role::Answer)
        } else if let Body::RequestFailed { again: Some(again), .. } = item.body {
            (again.previous, Role::SaidIn)
        } else {
            return;
        };
        if let Some(prior) = Arc::make_mut(&mut self.items).edit().iter_mut().find(|i| i.order.id.seq == target) {
            let row = Self::row_at(prior.order.position);
            apply(Arc::make_mut(prior), &[link(role)]);
            self.touched(row..row + 1);
        }
    }
}

/// The command on another computer that an event says something about.
fn command_of<'a>(items: &'a mut [Arc<Item>], body: &EventBody) -> Option<&'a mut Item> {
    let (EventBody::ApprovalRequested { about: About::Command(id), .. }
    | EventBody::CommandStarted { id, .. }
    | EventBody::CommandEnded { id, .. }) = body
    else {
        return None;
    };
    items.iter_mut().find(|i| matches!(&i.body, Body::Command(command) if command.id == *id)).map(Arc::make_mut)
}

pub(super) fn recorded(event: &SessionEvent, member: usize) -> Option<Item> {
    let id = ItemId { seq: event.seq, member: u32::try_from(member).ok()? };
    let position = if let Some(placement::Fact::Prompt(Some(asked))) = placement::Fact::of(&event.body) {
        asked
    } else {
        event.place
    };
    let input = Input {
        event: &event.body,
        order: Order { position, id },
        run: event.run,
        recorded_at_ms: event.ts_ms,
        timing: event.timing,
        interaction: event.interaction,
        agent: event.answered_by,
        place: event.place,
        settled: None,
        preview: None,
        paired: None,
    };
    full_item(input, &[])
}

fn call<'a>(items: &'a mut [Arc<Item>], tool: &ToolUseId) -> Option<&'a mut Item> {
    items
        .iter_mut()
        .rev()
        .find(|i| matches!(i.block(), Some(ContentBlock::Call { id, .. }) if id == tool))
        .map(Arc::make_mut)
}

fn denial(items: &mut [Arc<Item>], tool: &ToolUseId, link: Link<'_>) {
    let Some(source) = items.iter().find_map(|item| {
        let Body::ApprovalRequested { tool_use_id: Some(id), .. } = &item.body else { return None };
        (id == tool).then_some(item.approval.as_ref()?.source)
    }) else {
        return;
    };
    if let Some(closed) = items.iter_mut().find(|item| item.order.id == source) {
        apply(Arc::make_mut(closed), &[link]);
    }
}
