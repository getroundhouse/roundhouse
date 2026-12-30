//! Only the active block has controls. Past stops and completed goals are transcript events.

use std::cell::Cell;
use std::rc::Rc;

use client_core::transcript_log::Position;
use client_ui::CardLocation;
use client_ui::goals::{Action, Bar, Blocked, above_composer};
use gpui_kit::component::v_flex;
use gpui_kit::{
    AnyElement, App, Context, Div, Entity, EntityId, IntoElement, ParentElement as _, Styled as _, Window, div,
};
use look::Space;
use protocol::model::Place;

use super::Transcript;

type Press = Rc<dyn Fn(Action, &mut Window, &mut App)>;

#[derive(Clone)]
pub(crate) struct GoalInChat {
    at: Place,
    card: Blocked,
    press: Press,
    composer: EntityId,
    row: usize,
    visibility: Rc<Visibility>,
}

#[derive(Default)]
struct Visibility {
    drawn: Cell<Option<Placement>>,
    away: Cell<Option<CardLocation>>,
}

#[derive(Clone, Copy)]
enum Placement {
    Here,
    Away(CardLocation),
}

#[derive(Default)]
pub struct Headings {
    pub above: Option<AnyElement>,
    pub tray: Option<AnyElement>,
}

impl Transcript {
    /// Both clients draw the heading here so there is only one place to decide between it and a transcript card.
    pub fn headings<T: 'static>(
        this: &Entity<Self>,
        bar: &Bar,
        text: &str,
        connected: bool,
        press: impl Fn(Action, &mut Window, &mut App) + Clone + 'static,
        window: &Window,
        cx: &mut Context<T>,
    ) -> Headings {
        let composer = cx.entity_id();
        let (computer, server) = {
            let m = this.read(cx).model.borrow();
            (m.computers.reminder(composer, window, cx), m.servers.reminder(composer, cx))
        };
        let mut headings = Self::questions_and_goal(this, bar, text, connected, press, window, cx);
        // The agent waits on it, so it goes first.
        for (review, row) in computer.into_iter().chain(server) {
            let weak = this.downgrade();
            let request = review.on_review(move |_, cx| {
                let _ = weak.update(cx, |t, cx| {
                    t.request_line(row);
                    t.list.go_to_row_with_margin(row);
                    cx.notify();
                });
            });
            let above = v_flex().w_full().child(above_composer(request.in_card(), window)).children(headings.above);
            headings.above = Some(above.into_any_element());
        }
        headings
    }

    fn questions_and_goal<T: 'static>(
        this: &Entity<Self>,
        bar: &Bar,
        text: &str,
        connected: bool,
        press: impl Fn(Action, &mut Window, &mut App) + Clone + 'static,
        window: &Window,
        cx: &mut Context<T>,
    ) -> Headings {
        Self::sync_goal(this, bar, connected, &press, cx);
        let model = this.read(cx).model.clone();
        let composer = cx.entity_id();
        let reminder = model.borrow().questions.reminder(composer);
        let goal = this.read(cx).goal.as_ref();
        let blocked = goal.and_then(|placed| {
            let review = placed.card.away(placed.visibility.away.get()?, press.clone(), window, cx);
            let weak = this.downgrade();
            Some(review.on_review(move |_, cx| {
                let _ = weak.update(cx, Self::review_goal);
            }))
        });
        let mut heading = if goal.is_none() { bar.heading(text, connected, press, window, cx) } else { None };
        let mut result = Headings::default();
        if bar.in_tray(window) {
            result.tray = heading.take();
        }
        let Some((review, row, preview)) = reminder else {
            result.above = blocked.map(|b| above_composer(b.in_card(), window).into_any_element()).or(heading);
            return result;
        };
        let weak = this.downgrade();
        let jump = move |_: &mut Window, cx: &mut App| {
            let _ = weak.update(cx, |t, cx| {
                t.list.go_to_row_with_margin(row);
                cx.notify();
            });
        };
        result.above = Some(
            if bar.running()
                && let Some(active) = heading.take()
            {
                review.beside_running_goal(active, jump, window, cx).into_any_element()
            } else {
                let questions = review.row(preview, window, cx).on_review(jump);
                let card = if let Some(goal) = blocked {
                    let front = model.borrow().front_reminder.get();
                    questions.with_blocked_goal(
                        goal,
                        front,
                        move |front, cx| {
                            model.borrow().front_reminder.set(front);
                            cx.notify(composer);
                        },
                        window,
                        cx,
                    )
                } else {
                    questions.in_card().into_any_element()
                };
                let card = above_composer(card, window);
                if let Some(other) = heading {
                    v_flex().w_full().child(card).child(other).into_any_element()
                } else {
                    card.into_any_element()
                }
            },
        );
        result
    }

    fn sync_goal<T: 'static>(
        this: &Entity<Self>,
        bar: &Bar,
        connected: bool,
        press: &(impl Fn(Action, &mut Window, &mut App) + Clone + 'static),
        cx: &mut Context<T>,
    ) {
        let current = this.read(cx).goal.as_ref();
        let next = if connected { bar.blocked_card(current.map(|g| g.at)) } else { None };
        if current.map(|g| (g.at, &g.card)) != next.as_ref().map(|(at, card)| (*at, card)) {
            let composer = cx.entity_id();
            this.update(cx, |chat, cx| chat.set_goal_card(next, Rc::new(press.clone()), composer, cx));
        }
    }

    fn set_goal_card(
        &mut self,
        next: Option<(Place, Blocked)>,
        press: Press,
        composer: EntityId,
        cx: &mut Context<Self>,
    ) {
        let old = self.goal.take();
        if let Some(old) = &old {
            self.list.out_of_date(old.row..old.row + 1);
        }
        self.goal = next.and_then(|(at, card)| {
            // A usage or button update keeps the card in place.
            if let Some(previous) = old.filter(|g| g.at == at) {
                return Some(GoalInChat { card, press, composer, ..previous });
            }
            let row = Position::of_place(at).row()?;
            self.list.out_of_date(row..row + 1);
            Some(GoalInChat { at, card, press, composer, row, visibility: Rc::default() })
        });
        // The parent is drawing. Invalidate the cached transcript once this frame has finished.
        let transcript = cx.entity_id();
        cx.defer(move |cx| cx.notify(transcript));
    }

    pub fn review_goal(&mut self, cx: &mut Context<Self>) {
        if let Some(row) = self.goal.as_ref().map(|g| g.row) {
            // At the last turn, keep following the work when the person resumes the goal.
            if row + 1 >= self.log.row_count() {
                self.list.go_to_latest();
            } else {
                self.list.go_to_row_at_bottom(row);
            }
            cx.notify();
        }
    }
}

impl GoalInChat {
    pub(super) fn after_draw(&self, list: &crate::list::TranscriptList, cx: &mut App) {
        let away = match self.visibility.drawn.take() {
            Some(Placement::Here) => None,
            Some(Placement::Away(side)) => Some(side),
            None if list.below_view(self.row) => Some(CardLocation::Below),
            None => Some(CardLocation::Above),
        };
        if self.visibility.away.replace(away) != away {
            let composer = self.composer;
            cx.defer(move |cx| cx.notify(composer));
        }
    }

    pub(crate) fn in_row(&self, row: usize, window: &Window, cx: &App) -> Option<Div> {
        if self.row != row {
            return None;
        }
        let press = self.press.clone();
        let visibility = self.visibility.clone();
        let card = self.card.draw(
            move |action, window, cx| press(action, window, cx),
            move |away| visibility.drawn.set(Some(away.map_or(Placement::Here, Placement::Away))),
            window,
            cx,
        );
        Some(div().w_full().pb(Space::Large).child(card))
    }
}
