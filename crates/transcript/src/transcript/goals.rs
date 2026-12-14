//! A blocked goal follows its reply until resumed or cleared. Completed goals are ordinary transcript events.

use std::cell::Cell;
use std::rc::Rc;

use client_core::session_log::{Position, SessionLog};
use client_ui::CardLocation;
use client_ui::goals::{Action, Bar, Blocked};
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, EntityId, IntoElement, ParentElement as _, Styled as _, Window, div,
};
use look::Space;
use protocol::event::{ContentBlock, EventBody};
use protocol::model::MessageId;

use super::Transcript;

type Press = Rc<dyn Fn(Action, &mut Window, &mut App)>;

#[derive(Clone)]
pub(crate) struct GoalInChat {
    reply: MessageId,
    card: Blocked,
    press: Press,
    composer: EntityId,
    row: Option<usize>,
    visibility: Rc<Visibility>,
}

#[derive(Default)]
struct Visibility {
    drawn: Cell<bool>,
    away: Cell<Option<CardLocation>>,
}

impl Transcript {
    /// Both clients draw the heading here so there is only one place to decide between it and a transcript card.
    pub fn goal_heading<T: 'static>(
        this: &Entity<Self>,
        bar: &Bar,
        text: &str,
        connected: bool,
        press: impl Fn(Action, &mut Window, &mut App) + Clone + 'static,
        window: &Window,
        cx: &mut Context<T>,
    ) -> Option<AnyElement> {
        let next = if connected { bar.blocked_card() } else { None };
        let current = this.read(cx).goal.as_ref().map(|g| (&g.reply, &g.card));
        if current != next.as_ref().map(|(reply, card)| (*reply, card)) {
            let composer = cx.entity_id();
            this.update(cx, |chat, cx| chat.set_goal_card(next, Rc::new(press.clone()), composer, cx));
        }
        let Some(placed) = this.read(cx).goal.as_ref().filter(|g| g.row.is_some()) else {
            return bar.heading(text, connected, press, window, cx);
        };
        let review = placed.card.review(placed.visibility.away.get()?, window, cx);
        let weak = this.downgrade();
        let review = review.on_review(move |_, cx| {
            let _ = weak.update(cx, Self::review_goal);
        });
        Some(div().w_full().flex_none().px(Space::Large).py(Space::Small).child(review.in_card()).into_any_element())
    }

    fn set_goal_card(
        &mut self,
        next: Option<(&MessageId, Blocked)>,
        press: Press,
        composer: EntityId,
        cx: &mut Context<Self>,
    ) {
        let old = self.goal.take();
        if let Some(row) = old.as_ref().and_then(|g| g.row) {
            self.list.out_of_date(row..row + 1);
        }
        self.goal = next.map(|(reply, card)| {
            // A usage or button update keeps the card in place, even if the reply has since left the loaded pages.
            if let Some(previous) = old.filter(|g| &g.reply == reply) {
                return GoalInChat { card, press, composer, ..previous };
            }
            let row = after_reply(&self.log, reply);
            if let Some(row) = row {
                self.list.out_of_date(row..row + 1);
            }
            GoalInChat { reply: reply.clone(), card, press, composer, row, visibility: Rc::default() }
        });
        // The parent is drawing. Invalidate the cached transcript once this frame has finished.
        let transcript = cx.entity_id();
        cx.defer(move |cx| cx.notify(transcript));
    }

    pub(super) fn locate_goal(&mut self, cx: &mut Context<Self>) {
        let Some(goal) = &mut self.goal else { return };
        if goal.row.is_some() {
            return;
        }
        let Some(row) = after_reply(&self.log, &goal.reply) else { return };
        goal.row = Some(row);
        App::notify(cx, goal.composer);
        self.remeasure_row(row, cx);
    }

    pub fn review_goal(&mut self, cx: &mut Context<Self>) {
        if let Some(row) = self.goal.as_ref().and_then(|g| g.row) {
            // At the last turn, keep following the work when the person resumes the goal.
            if row + 1 >= self.log.row_count() {
                self.list.go_to_latest();
            } else {
                self.list.go_to_row_at_bottom(row);
            }
            cx.notify();
        }
    }

    pub(super) fn follow_goal(&self, chat: Div) -> Div {
        let Some(goal) = &self.goal else { return chat };
        let Some(row) = goal.row else { return chat };
        let list = self.list.clone();
        let (visibility, composer) = (goal.visibility.clone(), goal.composer);
        chat.on_children_prepainted(move |_, _, cx| {
            let away = if visibility.drawn.take() {
                None
            } else if list.below_view(row) {
                Some(CardLocation::Below)
            } else {
                Some(CardLocation::Above)
            };
            if visibility.away.replace(away) != away {
                // The composer has already been laid out. Schedule its update after this frame.
                cx.defer(move |cx| cx.notify(composer));
            }
        })
    }
}

impl GoalInChat {
    pub(crate) fn in_row(&self, row: usize, window: &Window, cx: &App) -> Option<Div> {
        if self.row != Some(row) {
            return None;
        }
        let press = self.press.clone();
        let card = self.card.draw(move |action, window, cx| press(action, window, cx), window, cx);
        let visibility = self.visibility.clone();
        let card = div().w_full().pb(Space::Large).child(card).on_children_prepainted(move |bounds, window, _| {
            visibility.drawn.set(bounds.first().is_some_and(|card| card.intersects(&window.content_mask().bounds)));
        });
        Some(card)
    }
}

// Start the row after the reply with the card. Review can then show the card even for a reply taller than the window.
fn after_reply(log: &SessionLog, reply: &MessageId) -> Option<usize> {
    let event = log.loaded().find(|e| {
        matches!(&e.body, EventBody::Assistant { message_id: Some(id), subagent: None, blocks, .. }
            if id == reply && blocks.iter().any(|b| matches!(b, ContentBlock::Text { text, .. } if !text.trim().is_empty())))
    })?;
    Position::of(event).next().row()
}
