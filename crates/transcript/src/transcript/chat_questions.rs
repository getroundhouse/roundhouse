//! Keep one editor per open group. A page leaving the viewport doesn't take the user's typing with it.

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use client_core::records::Snapshot;
use client_core::session_log::Position;
use client_core::{DraftChange, Drafts, KeptDraft};
use client_ui::{CardLocation, CardVisibility, FrontReminder, QuestionReview};
use gpui_kit::base::ScrollbarHandle as _;
use gpui_kit::{App, AppContext as _, Context, Entity, EntityId, Pixels, Window, px};
use protocol::client::drafts::ChatQuestionAnswers;
use protocol::model::{OpenQuestion, QuestionReply, Seq, Session};

use super::{Transcript, TranscriptEvent};
use crate::{QuestionCard, QuestionEdit, QuestionPages};

#[derive(Default)]
pub(crate) struct ChatQuestions {
    groups: Vec<Group>,
    composer: Cell<Option<EntityId>>,
    reported: Cell<Option<QuestionReview>>,
    room: Cell<ReviewRoom>,
    pub(super) front: Cell<FrontReminder>,
}

pub(crate) struct Group {
    open: Arc<OpenQuestion>,
    pub(crate) queued: Option<QuestionReply>,
    pub(crate) card: Option<Entity<QuestionCard>>,
    row: usize,
    drawn: Rc<Cell<Option<CardVisibility>>>,
    away: Cell<Option<CardLocation>>,
    showing: usize,
}

// Review shortens the chat. If that alone made a tall card fill it, Review would disappear and reappear every frame.
#[derive(Clone, Copy, Default)]
enum ReviewRoom {
    #[default]
    Hidden,
    Adding(Pixels),
    Shown(Pixels),
}

impl ReviewRoom {
    fn reserved(self, height: Pixels) -> Pixels {
        match self {
            Self::Hidden => px(0.0),
            Self::Adding(before) => (before - height).max(px(0.0)),
            Self::Shown(space) => space,
        }
    }
}

fn location(shown: CardVisibility, reserved: Pixels) -> Option<CardLocation> {
    let CardVisibility { card, view, .. } = shown;
    let bottom = view.bottom() + reserved;
    // A jump leaves the chat's usual gap above the card.
    if card.top() <= view.top() + crate::list::EDGE.size() && card.bottom() >= bottom {
        None
    } else if card.top() < view.top() {
        Some(CardLocation::Above)
    } else if card.bottom() > bottom {
        Some(CardLocation::Below)
    } else {
        None
    }
}

impl ChatQuestions {
    pub(crate) fn group(&self, seq: Seq) -> Option<&Group> {
        self.groups.iter().find(|g| g.open.seq == seq)
    }

    fn pending(&self) -> impl Iterator<Item = &Group> {
        self.groups.iter().filter(|g| g.queued.is_none())
    }

    pub(super) fn reminder(&self, composer: EntityId) -> Option<(QuestionReview, usize, String)> {
        self.composer.set(Some(composer));
        let review = QuestionReview::next(self.pending().map(|g| (g.open.questions.len(), g.away.get())))?;
        let group = self.pending().nth(review.target)?;
        Some((review, group.row, group.open.questions.first()?.question.text.clone()))
    }

    pub(super) fn after_draw(&self, list: &crate::list::TranscriptList, recorded: usize, cx: &mut App) {
        let height = list.viewport_bounds().size.height;
        let reserved = self.room.get().reserved(height);
        // With another question outside the chat the shortcut stays in place anyway.
        let extra = if self.pending().nth(1).is_none() { reserved } else { px(0.0) };
        for g in self.pending() {
            g.away.set(match g.drawn.take() {
                Some(shown) => location(shown, extra),
                // The question can arrive before its row. There is nowhere to jump until the log catches up.
                None if g.row >= recorded => None,
                None if list.below_view(g.row) => Some(CardLocation::Below),
                None => Some(CardLocation::Above),
            });
        }
        let now = QuestionReview::next(self.pending().map(|g| (g.open.questions.len(), g.away.get())));
        self.room.set(match (self.reported.get(), now) {
            (_, None) => ReviewRoom::Hidden,
            (None, Some(_)) => ReviewRoom::Adding(height),
            (Some(_), Some(_)) => ReviewRoom::Shown(reserved),
        });
        if self.reported.replace(now) != now {
            self.notify(cx);
        }
    }

    fn notify(&self, cx: &mut App) {
        if let Some(id) = self.composer.get() {
            cx.defer(move |cx| cx.notify(id));
        }
    }

    fn sync(&mut self, records: &Snapshot, session: &Session, drafts: &Drafts, cx: &mut App) -> Vec<Seq> {
        let mut old = std::mem::take(&mut self.groups);
        let mut changed = Vec::new();
        if session.is_open() {
            for q in records.open_questions(&session.id) {
                let Some(row) = Position::of_place(q.place).row() else { continue };
                let queued = q.queued_reply(&session.queued);
                let previous = old.iter().position(|g| g.open.seq == q.seq).map(|i| old.swap_remove(i));
                if let Some(mut group) = previous {
                    let kept = KeptDraft::question(q);
                    if group.queued.as_ref() != queued || drafts.from_elsewhere(&kept) {
                        changed.push(q.seq);
                        if let Some(card) = group.card.take() {
                            group.showing = card.read(cx).draft(cx).0;
                        }
                        group.queued = queued.cloned();
                        drafts.took(kept);
                    }
                    group.open = q.clone();
                    self.groups.push(group);
                } else {
                    changed.push(q.seq);
                    drafts.took(KeptDraft::question(q));
                    self.groups.push(Group {
                        open: q.clone(),
                        queued: queued.cloned(),
                        card: None,
                        row,
                        // Measure first. Reserving space for Review can itself push the card out of view.
                        drawn: Rc::default(),
                        away: Cell::default(),
                        showing: 0,
                    });
                }
            }
        }
        for removed in old {
            drafts.forget_question(&removed.open);
            changed.push(removed.open.seq);
        }
        if !changed.is_empty() {
            self.notify(cx);
        }
        changed
    }
}

impl Transcript {
    pub fn for_each_drafted_question(&self, cx: &App, mut visit: impl FnMut(&protocol::model::ApprovalId)) {
        for group in self.model.borrow().questions.pending() {
            if group.card.as_ref().is_some_and(|card| card.read(cx).has_answer(cx)) {
                visit(&group.open.question_id);
            }
        }
    }

    pub(super) fn sync_questions(&mut self, records: &Snapshot, session: &Session, cx: &mut Context<Self>) {
        if self.read_only || self.model.borrow().alone.is_some() {
            return;
        }
        let changed = self.model.borrow_mut().questions.sync(records, session, &self.hub.drafts(), cx);
        for seq in changed {
            self.remeasure(seq, cx);
            cx.notify();
        }
    }

    pub(super) fn make_cards(&self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let mut m = self.model.borrow_mut();
        for group in &mut m.questions.groups {
            if group.queued.is_some() || group.card.is_some() {
                continue;
            }
            let q = &group.open;
            let draft = self.hub.drafts().take_question(q);
            let Ok(pages) = QuestionPages::new(q.questions.clone(), &draft) else { continue };
            let card = cx.new(|cx| {
                let mut card = QuestionCard::new(pages, group.showing, window, cx);
                card.in_chat(this.clone(), group.drawn.clone());
                card
            });
            let seq = q.seq;
            cx.observe(&card, move |t, _, cx| t.remeasure(seq, cx)).detach();
            cx.subscribe(&card, move |t, card, event, cx| t.edit_question(seq, &card, event, cx)).detach();
            group.card = Some(card);
        }
    }

    fn edit_question(&mut self, seq: Seq, card: &Entity<QuestionCard>, event: &QuestionEdit, cx: &mut Context<Self>) {
        let model = self.model.borrow();
        let Some(g) = model.questions.groups.iter().find(|g| g.open.seq == seq && g.card.as_ref() == Some(card)) else {
            return;
        };
        let change = |answers| ChatQuestionAnswers {
            id: self.session_id.clone(),
            question_id: g.open.question_id.clone(),
            answers,
        };
        match event {
            QuestionEdit::Changed => {
                let (_, answers) = card.read(cx).draft(cx);
                self.hub.drafts().typed(DraftChange::Question(change(answers)));
            }
            QuestionEdit::Submit(answers) => {
                let sending = self.hub.ask_once_kept(change(answers.clone()));
                let card = card.downgrade();
                cx.spawn(async move |this, cx| {
                    let result = sending.recv().await;
                    // The feed can coalesce a held reply and its removal, leaving this same card on screen.
                    let _ = card.update(cx, |card, cx| card.set_sending(false, cx));
                    if let Err(e) = result {
                        let _ = this.update(cx, |_, cx| {
                            cx.emit(TranscriptEvent::Error(client_core::refusals::couldnt("send that answer", &e)));
                        });
                    }
                })
                .detach();
            }
            QuestionEdit::Error(error) => cx.emit(TranscriptEvent::Error(error.clone())),
        }
    }
}
