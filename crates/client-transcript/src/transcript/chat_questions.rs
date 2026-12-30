//! Keep one editor per open group. A page leaving the viewport doesn't take the user's typing with it.

use std::sync::Arc;

use client_core::records::Snapshot;
use client_core::{DraftChange, Drafts, KeptDraft};
use client_ui::QuestionReview;
use gpui_kit::{App, AppContext as _, Context, Entity, EntityId, Window};
use protocol::client::chats::ChatMeta;
use protocol::client::drafts::ChatQuestionAnswers;
use protocol::model::{OpenQuestion, Seq};

use super::pending::PendingCards;
use super::{Transcript, TranscriptEvent};
use crate::{QuestionCard, QuestionEdit, QuestionPages};

pub(crate) type ChatQuestions = PendingCards<Group>;

pub(crate) struct Group {
    open: Arc<OpenQuestion>,
    pub(crate) card: Option<Entity<QuestionCard>>,
    showing: usize,
}

impl ChatQuestions {
    pub(super) fn reminder(&self, composer: EntityId) -> Option<(QuestionReview, usize, String)> {
        let (review, row, group) = self.target(composer)?;
        Some((review, row, group.open.questions.first()?.question.text.clone()))
    }

    fn read(&mut self, records: &Snapshot, chat: &ChatMeta, drafts: &Drafts, cx: &mut App) -> Vec<Seq> {
        let mut changed = Vec::new();
        let open = if chat.is_open() { records.open_questions(&chat.id) } else { &[] };
        let groups = open.iter().map(|q| (q.seq, q.place, q.questions.len(), q));
        let removed = self.sync(
            groups,
            |q, previous, cx| {
                let kept = KeptDraft::question(q);
                let showing = if let Some(mut group) = previous {
                    if !drafts.from_elsewhere(&kept) {
                        group.open.clone_from(q);
                        return group;
                    }
                    group.card.map_or(group.showing, |card| card.read(cx).draft(cx).0)
                } else {
                    0
                };
                changed.push(q.seq);
                drafts.took(kept);
                Group { open: q.clone(), card: None, showing }
            },
            cx,
        );
        for removed in removed {
            drafts.forget_question(&removed.state.open);
            changed.push(removed.seq);
        }
        changed
    }
}

impl Transcript {
    pub fn for_each_drafted_question(&self, cx: &App, mut visit: impl FnMut(&protocol::model::ApprovalId)) {
        for pending in &self.model.borrow().questions.cards {
            let group = &pending.state;
            if group.card.as_ref().is_some_and(|card| card.read(cx).has_answer(cx)) {
                visit(&group.open.question_id);
            }
        }
    }

    pub(super) fn sync_questions(&mut self, records: &Snapshot, chat: &ChatMeta, cx: &mut Context<Self>) {
        if self.read_only || self.model.borrow().alone.is_some() {
            return;
        }
        let changed = self.model.borrow_mut().questions.read(records, chat, &self.hub.drafts(), cx);
        for seq in changed {
            self.redraw(seq, cx);
        }
    }

    pub(super) fn make_cards(&self, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.weak_entity();
        let mut m = self.model.borrow_mut();
        for pending in &mut m.questions.cards {
            let group = &mut pending.state;
            if group.card.is_some() {
                continue;
            }
            let q = &group.open;
            let draft = self.hub.drafts().take_question(q);
            let Ok(pages) = QuestionPages::new(q.questions.clone(), &draft) else { continue };
            let card = cx.new(|cx| {
                let mut card = QuestionCard::new(pages, group.showing, window, cx);
                card.in_chat(this.clone(), pending.drawn.clone());
                card
            });
            let seq = q.seq;
            cx.observe(&card, move |t, _, cx| t.redraw(seq, cx)).detach();
            cx.subscribe(&card, move |t, card, event, cx| t.edit_question(seq, &card, event, cx)).detach();
            group.card = Some(card);
        }
    }

    fn edit_question(&mut self, seq: Seq, card: &Entity<QuestionCard>, event: &QuestionEdit, cx: &mut Context<Self>) {
        let model = self.model.borrow();
        let Some(g) = model.questions.get(seq).filter(|g| g.card.as_ref() == Some(card)) else {
            return;
        };
        let change = |answers| ChatQuestionAnswers {
            id: self.chat_id.clone(),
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
