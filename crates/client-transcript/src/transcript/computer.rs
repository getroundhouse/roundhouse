//! The agent's requests to run commands on a connected computer. Only the oldest has a card, so answering it brings up
//! the next.

use std::cell::Cell;
use std::collections::HashMap;

use client_core::refusals;
use client_core::session_log::{Position, RecordedApprovals, SessionLog};
use client_ui::{CardLocation, CardReview, TranscriptCard};
use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::{App, Context, EntityId, IntoElement as _, Styled as _, Window};
use look::IconSizing as _;
use protocol::client::reader::Item;
use protocol::computer::{Answer, Asked, ComputerAccessClient};
use protocol::model::{ApprovalId, Seq, ToolUseId};

use super::{Transcript, TranscriptEvent};
use crate::list::TranscriptList;
use crate::rows::computer::{self, Awaiting, Review};

#[derive(Default)]
pub(crate) struct ComputerRequests {
    /// Oldest first.
    waiting: Vec<Waiting>,
    /// The one whose answer is on its way.
    answering: Option<Seq>,
    /// The steps the person could be asked about, while a request is waiting.
    steps: HashMap<ToolUseId, (Seq, Option<Review>)>,
    away: Cell<Option<CardLocation>>,
    composer: Cell<Option<EntityId>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Waiting {
    seq: Seq,
    // A pending request can arrive separately from the page that contains its card.
    row: usize,
    asked: Asked,
    line: String,
}

impl Waiting {
    fn of(item: &Item) -> Option<Self> {
        let (asked, line) = (computer::asked(&item.body)?.clone(), computer::in_a_line(&item.body)?);
        Some(Self { seq: item.order.id.seq, row: Position::of_place(item.order.position).row()?, asked, line })
    }
}

impl ComputerRequests {
    /// Takes what the log says is waiting, and answers with the rows that changes, if any.
    pub(crate) fn read(&mut self, log: &SessionLog, approvals: &RecordedApprovals) -> Option<Vec<Seq>> {
        let waiting: Vec<Waiting> = log.open_approvals(approvals).into_iter().filter_map(Waiting::of).collect();
        let steps = if waiting.is_empty() { HashMap::new() } else { reviewed(log, &waiting) };
        if (&self.waiting, &self.steps) == (&waiting, &steps) {
            return None;
        }
        let cards = [self.waiting.first(), waiting.first()].into_iter().flatten().map(|waiting| waiting.seq);
        let changed = cards.chain(self.steps.values().chain(steps.values()).map(|(seq, _)| *seq)).collect();
        (self.waiting, self.steps) = (waiting, steps);
        self.answering = self.answering.filter(|seq| self.has_card(*seq));
        Some(changed)
    }

    pub(crate) fn has_card(&self, seq: Seq) -> bool {
        self.waiting.first().is_some_and(|waiting| waiting.seq == seq)
    }

    pub(crate) fn is_answering(&self, seq: Seq) -> bool {
        self.answering == Some(seq)
    }

    pub(crate) fn review(&self, step: &ToolUseId) -> Option<Review> {
        self.steps.get(step).and_then(|(_, review)| *review)
    }

    fn reminder(&self, composer: EntityId, window: &Window, cx: &App) -> Option<(CardReview, usize)> {
        self.composer.set(Some(composer));
        let (oldest, location) = (self.waiting.first()?, self.away.get()?);
        let mark = Icon::new(IconName::MessageCircleQuestionMark)
            .sized(look::IconSize::Regular, window)
            .text_color(look::colors(cx).needs_you)
            .into_any_element();
        let waiting = ::transcript::calls::count(self.waiting.len(), "request waiting", "requests waiting");
        Some((TranscriptCard::review("computer-request", mark, waiting, oldest.line.clone(), location), oldest.row))
    }

    pub(super) fn after_draw(&self, list: &TranscriptList, cx: &mut App) {
        let away = self.waiting.first().and_then(|oldest| {
            let row = oldest.row;
            let side = if list.below_view(row) { CardLocation::Below } else { CardLocation::Above };
            (!list.shows(row)).then_some(side)
        });
        if self.away.replace(away) != away {
            self.notify(cx);
        }
    }

    fn notify(&self, cx: &mut App) {
        if let Some(id) = self.composer.get() {
            cx.defer(move |cx| cx.notify(id));
        }
    }
}

fn reviewed(log: &SessionLog, waiting: &[Waiting]) -> HashMap<ToolUseId, (Seq, Option<Review>)> {
    let waiting: Vec<&Asked> = waiting.iter().map(|waiting| &waiting.asked).collect();
    let steps: Vec<Awaiting> = log.items().iter().filter_map(|item| Awaiting::of(item)).collect();
    steps.iter().map(|step| (step.id.clone(), (step.seq, step.review(&waiting, &steps)))).collect()
}

impl Transcript {
    /// A card comes and goes with its request, and so does what the step that asked says.
    pub(super) fn follow_computer_requests(&mut self, cx: &mut Context<Self>) {
        let changed: Vec<Seq> = {
            let mut m = self.model.borrow_mut();
            let m = &mut *m;
            let Some(changed) = m.computers.read(&self.log, &m.approvals) else { return };
            m.computers.notify(cx);
            changed
        };
        for seq in changed {
            self.remeasure(seq, cx);
        }
    }

    pub(crate) fn answer_computer(&mut self, seq: Seq, id: ApprovalId, answer: Answer, cx: &mut Context<Self>) {
        if self.read_only || self.model.borrow().computers.answering.is_some() {
            return;
        }
        self.set_answering(seq, Some(seq), cx);
        let answered = self.hub.client::<ComputerAccessClient>().decide(self.session_id.clone(), id, answer).enqueue();
        cx.spawn(async move |this, cx| {
            let result = match answered {
                Ok(reply) => reply.await,
                Err(error) => Err(error),
            };
            let Err(why) = refusals::worded("answer that", result) else { return };
            let _ = this.update(cx, |t, cx| {
                if !t.model.borrow().computers.is_answering(seq) {
                    return;
                }
                t.set_answering(seq, None, cx);
                cx.emit(TranscriptEvent::Error(why));
            });
        })
        .detach();
    }

    fn set_answering(&mut self, seq: Seq, answering: Option<Seq>, cx: &mut Context<Self>) {
        self.model.borrow_mut().computers.answering = answering;
        self.remeasure(seq, cx);
    }

    /// The oldest request's reminder, while its card is out of view.
    pub(super) fn computer_reminder(
        &self,
        composer: EntityId,
        window: &Window,
        cx: &Context<Self>,
    ) -> Option<CardReview> {
        let m = self.model.borrow();
        let (review, row) = m.computers.reminder(composer, window, cx)?;
        let this = cx.weak_entity();
        Some(review.on_review(move |_, cx| {
            let _ = this.update(cx, |t, cx| {
                t.request_line(row);
                t.list.go_to_row_with_margin(row);
                cx.notify();
            });
        }))
    }
}
