use std::ops::Range;

use client_core::session_log::{Position, SessionLog};
use protocol::client::reader::{Body, Item};
use protocol::event::TurnOutcome;

use super::super::{NEAR, nearby};
use super::tries::{Tries, start_of};
use crate::folds::Folds;

pub(in crate::rows) enum Failures {
    Unrelated,
    /// An earlier failure of the row, the line of a turn the agent started by itself that was refused before it did
    /// anything, or what came to nothing between two failures.
    InALaterCard,
    /// The newest of its row.
    Card(Tries),
}

impl Failures {
    pub(in crate::rows) fn read(log: &SessionLog, folds: &Folds, item: &Item) -> Self {
        if let Body::RequestFailed { again, .. } = item.body {
            if item.repeated_by.is_some() {
                return Self::InALaterCard;
            }
            return Self::Card(Tries::read(log, item, again, folds));
        }
        let empty_turn =
            matches!(item.body, Body::TurnEnded { outcome: TurnOutcome::Success, request_failed: false, .. });
        let own_turn = matches!(item.body, Body::OwnTurn(_));
        if !own_turn && !empty_turn {
            return Self::Unrelated;
        }
        let Some(next) = nearby::after(log, item, NEAR).find(|i| matches!(i.body, Body::RequestFailed { .. })) else {
            return Self::Unrelated;
        };
        let seq = item.order.id.seq;
        let between = matches!(&next.body, Body::RequestFailed { again: Some(again), .. } if again.previous < seq);
        let refused = own_turn && start_of(log, next).is_some_and(|start| start.from == seq);
        if between || refused { Self::InALaterCard } else { Self::Unrelated }
    }

    pub(in crate::rows) fn in_a_later_card(&self) -> bool {
        matches!(self, Failures::InALaterCard)
    }

    pub(in crate::rows) fn card(&self) -> Option<&Tries> {
        if let Failures::Card(tries) = self { Some(tries) } else { None }
    }
}

/// A failed request can absorb the lines of earlier turns. The hub updates repeated failures separately.
pub(crate) fn redrawn_with(log: &SessionLog, changed: Range<usize>) -> Range<usize> {
    let positions = Position::of_rows(changed.clone());
    let start = log.items().partition_point(|i| i.order.position < positions.start.place());
    let fails = log.items()[start..]
        .iter()
        .take_while(|i| i.order.position < positions.end.place())
        .any(|i| matches!(i.body, Body::RequestFailed { .. }));
    if fails { changed.start.saturating_sub(NEAR)..changed.end } else { changed }
}
