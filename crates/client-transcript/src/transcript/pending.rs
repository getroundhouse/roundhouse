use std::cell::Cell;
use std::rc::Rc;

use client_core::transcript_log::Position;
use client_ui::{CardLocation, CardVisibility, QuestionReview};
use gpui_kit::base::ScrollbarHandle as _;
use gpui_kit::{App, EntityId, Pixels, px};
use protocol::model::{Place, Seq};

/// The feed decides which cards are open and in what order. Keep their editors even when a row leaves the window.
pub(crate) struct PendingCards<T> {
    pub(super) cards: Vec<Pending<T>>,
    composer: Cell<Option<EntityId>>,
    reported: Cell<Option<QuestionReview>>,
    room: Cell<ReviewRoom>,
}

pub(super) struct Pending<T> {
    pub(super) seq: Seq,
    pub(super) state: T,
    count: usize,
    row: usize,
    pub(super) drawn: Rc<Cell<Option<CardVisibility>>>,
}

impl<T> Default for PendingCards<T> {
    fn default() -> Self {
        Self { cards: Vec::new(), composer: Cell::default(), reported: Cell::default(), room: Cell::default() }
    }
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

impl<T> PendingCards<T> {
    pub(crate) fn get(&self, seq: Seq) -> Option<&T> {
        self.cards.iter().find(|card| card.seq == seq).map(|card| &card.state)
    }

    /// Match by event, keeping the visibility handle the editor reports into. Return the removed editors.
    pub(super) fn sync<U>(
        &mut self,
        open: impl Iterator<Item = (Seq, Place, usize, U)>,
        mut update: impl FnMut(U, Option<T>, &App) -> T,
        cx: &mut App,
    ) -> Vec<Pending<T>> {
        let mut old = std::mem::take(&mut self.cards);
        let before = old.len();
        for (seq, place, count, source) in open {
            let Some(row) = Position::of_place(place).row() else { continue };
            let previous = old.iter().position(|c| c.seq == seq).map(|i| old.swap_remove(i));
            let (drawn, state) = previous.map_or_default(|c| (c.drawn, Some(c.state)));
            self.cards.push(Pending { seq, row, count, drawn, state: update(source, state, cx) });
        }
        if self.cards.len() != before || !old.is_empty() {
            self.notify(cx);
        }
        old
    }

    pub(super) fn target(&self, composer: EntityId) -> Option<(QuestionReview, usize, &T)> {
        self.composer.set(Some(composer));
        let review = self.reported.get()?;
        let card = self.cards.get(review.target)?;
        Some((review, card.row, &card.state))
    }

    pub(super) fn after_draw(&self, list: &crate::list::TranscriptList, recorded: usize, cx: &mut App) {
        let height = list.viewport_bounds().size.height;
        let reserved = self.room.get().reserved(height);
        // With another card outside the chat the shortcut stays in place anyway.
        let extra = if self.cards.len() < 2 { reserved } else { px(0.0) };
        let now = QuestionReview::next(self.cards.iter().map(|g| {
            let away = match g.drawn.take() {
                Some(shown) => location(shown, extra),
                // The request can arrive before its row. There is nowhere to jump until the log catches up.
                None if g.row >= recorded => None,
                None if list.below_view(g.row) => Some(CardLocation::Below),
                None => Some(CardLocation::Above),
            };
            (g.count, away)
        }));
        self.room.set(match (self.reported.get(), now) {
            (_, None) => ReviewRoom::Hidden,
            (None, Some(_)) => ReviewRoom::Adding(height),
            (Some(_), Some(_)) => ReviewRoom::Shown(reserved),
        });
        if self.reported.replace(now) != now {
            self.notify(cx);
        }
    }

    pub(super) fn notify(&self, cx: &mut App) {
        if let Some(id) = self.composer.get() {
            cx.defer(move |cx| cx.notify(id));
        }
    }
}
