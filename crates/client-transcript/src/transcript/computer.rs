//! The agent's requests to run commands on a connected computer. Only the oldest has a card, so answering it brings up
//! the next.

use std::cell::Cell;

use client_core::refusals;
use client_core::session_log::{Position, RecordedApprovals, SessionLog};
use client_ui::{CardLocation, CardReview, TranscriptCard};
use gpui_kit::assets::IconName;
use gpui_kit::component::Icon;
use gpui_kit::{App, Context, EntityId, IntoElement as _, Styled as _, Window};
use look::IconSizing as _;
use protocol::client::reader::{Body, Command, CommandState, Item};
use protocol::computer::{Answer, ComputerAccessClient};
use protocol::model::{ApprovalId, Seq};

use super::{Transcript, TranscriptEvent};
use crate::list::TranscriptList;
use crate::rows::computer::{self, Review};

#[derive(Default)]
pub(crate) struct ComputerRequests {
    /// Oldest first.
    waiting: Vec<Waiting>,
    /// The one whose answer is on its way.
    answering: Option<Seq>,
    away: Cell<Option<CardLocation>>,
    composer: Cell<Option<EntityId>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Waiting {
    seq: Seq,
    id: ApprovalId,
    // A pending request can arrive separately from the page that contains its card.
    row: usize,
    line: String,
}

impl Waiting {
    fn of(item: &Item) -> Option<Self> {
        let (id, line) = computer::in_a_line(&item.body)?;
        let row = Position::of_place(item.order.position).row()?;
        Some(Self { seq: item.order.id.seq, id: id.clone(), row, line })
    }
}

impl ComputerRequests {
    /// Takes what the log says is waiting, and answers with the rows that changes, if any.
    pub(crate) fn read(&mut self, log: &SessionLog, approvals: &RecordedApprovals) -> Option<Vec<Seq>> {
        let waiting: Vec<Waiting> = log.open_approvals(approvals).into_iter().filter_map(Waiting::of).collect();
        if self.waiting == waiting {
            return None;
        }
        let cards = [self.waiting.first(), waiting.first()].into_iter().flatten().map(|waiting| waiting.seq);
        let mut changed: Vec<Seq> = cards.collect();
        let before = std::mem::replace(&mut self.waiting, waiting);
        for item in log.items() {
            let Body::Command(command) = &item.body else { continue };
            if review(&before, command) != self.review(command) {
                changed.push(item.order.id.seq);
            }
        }
        self.answering = self.answering.filter(|seq| self.has_card(*seq));
        Some(changed)
    }

    pub(crate) fn has_card(&self, seq: Seq) -> bool {
        self.waiting.first().is_some_and(|waiting| waiting.seq == seq)
    }

    pub(crate) fn is_answering(&self, seq: Seq) -> bool {
        self.answering == Some(seq)
    }

    pub(crate) fn review(&self, command: &Command) -> Option<Review> {
        review(&self.waiting, command)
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

/// `None` once the person has answered, whether or not the command has said more since.
fn review(waiting: &[Waiting], command: &Command) -> Option<Review> {
    let CommandState::Asked { approval } = &command.state else { return None };
    let at = waiting.iter().position(|waiting| waiting.id == *approval)?;
    Some(if at == 0 { Review::Now } else { Review::Next })
}

impl Transcript {
    /// A card comes and goes with its request, and so does what its command says.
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

#[cfg(test)]
mod tests {
    use protocol::client::reader::Body;
    use protocol::computer::Answer;
    use protocol::event::{CommandEnd, EventBody};
    use protocol::fixtures::{decided, on_computer};
    use protocol::model::Seq;

    use crate::fixtures::{event, log};
    use crate::rows::computer::Review;
    use crate::transcript::Model;

    /// How each command stands with the person, by its place among `events`, and the rows that changed on the way.
    fn reviews(events: &[EventBody], before: usize) -> (Vec<Option<Review>>, Vec<u64>) {
        let up_to = |count| log((1..).zip(&events[..count]).map(|(seq, body)| event(Seq::new(seq), body.clone())));
        let mut m = Model::default();
        m.computers.read(&up_to(before), &m.approvals);
        let log = up_to(events.len());
        let changed = m.computers.read(&log, &m.approvals).unwrap_or_default();
        let commands = log.items().iter().filter_map(|item| {
            if let Body::Command(command) = &item.body { Some(m.computers.review(command)) } else { None }
        });
        let mut changed: Vec<u64> = changed.into_iter().map(Seq::get).collect();
        changed.sort_unstable();
        (commands.collect(), changed)
    }

    /// The same command in the same folder of the same computer, twice, can only be told apart by what the hub says.
    #[test]
    fn the_oldest_request_has_the_card_and_answering_it_brings_up_the_next() {
        let (first, second) = (on_computer("a", "Mac", "make"), on_computer("b", "Mac", "make"));
        let asked = [first.asked(), second.asked(), first.needs_approval("ask-a"), second.needs_approval("ask-b")];
        let answered = [&asked[..], &[decided("ask-a", Answer::RunOnce.decision())]].concat();
        let running = [&answered[..], &[first.started()]].concat();

        assert_eq!(reviews(&asked, 0), (vec![Some(Review::Now), Some(Review::Next)], vec![1, 2, 3]));
        assert_eq!(reviews(&answered, 4), (vec![None, Some(Review::Now)], vec![1, 2, 3, 4]));
        assert_eq!(reviews(&running, 5), (vec![None, Some(Review::Now)], vec![]), "its card stays where it was");
    }

    #[test]
    fn a_command_whose_computer_went_is_no_longer_waiting() {
        let command = on_computer("a", "Mac", "make");
        let withdrawn = protocol::fixtures::cancelled("ask");
        let ended = command.ended(CommandEnd::CalledOff);
        let events = [command.asked(), command.needs_approval("ask"), withdrawn, ended];

        assert_eq!(reviews(&events, 2).0, [None]);
    }
}
