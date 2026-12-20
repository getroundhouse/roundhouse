use std::ops::Range;

use client_core::session_log::{Row, SessionLog};
use protocol::event::{EventBody, TurnOutcome};
use protocol::model::Seq;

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
    pub(in crate::rows) fn read(log: &SessionLog, folds: &Folds, seq: Seq, body: &EventBody) -> Self {
        if let EventBody::RequestFailed { subagent: None, again, .. } = body {
            if repeated_later(log, seq) {
                return Failures::InALaterCard;
            }
            return Failures::Card(Tries::read(log, seq, *again, folds));
        }
        let came_to_nothing =
            matches!(body, EventBody::TurnEnded { outcome: TurnOutcome::Success, request_failed: false, .. });
        let own_turn = matches!(body, EventBody::OwnTurn(_));
        let in_a_card =
            (own_turn && refused_first(log, seq)) || ((own_turn || came_to_nothing) && inside_a_row(log, seq));
        if in_a_card { Failures::InALaterCard } else { Failures::Unrelated }
    }

    pub(in crate::rows) fn in_a_later_card(&self) -> bool {
        matches!(self, Failures::InALaterCard)
    }

    pub(in crate::rows) fn card(&self) -> Option<&Tries> {
        if let Failures::Card(tries) = self { Some(tries) } else { None }
    }
}

/// Whether a later failure of the agent's, not a subagent's, says it repeats the one at `seq`, within [`NEAR`] rows.
fn repeated_later(log: &SessionLog, seq: Seq) -> bool {
    nearby::events_after(log, seq, NEAR).any(|event| {
        matches!(&event.body, EventBody::RequestFailed { subagent: None, again: Some(again), .. }
            if again.previous == seq)
    })
}

/// The agent's next failure, not a subagent's, reads where its try started from it, so its line is in that failure's
/// card.
fn refused_first(log: &SessionLog, seq: Seq) -> bool {
    let next = nearby::events_after(log, seq, NEAR).find(|event| is_the_agents_own_failure(&event.body));
    next.and_then(|next| start_of(log, next.seq)).is_some_and(|start| start.from.seq == seq)
}

fn is_the_agents_own_failure(body: &EventBody) -> bool {
    matches!(body, EventBody::RequestFailed { subagent: None, .. })
}

/// Whether the failure at `seq` is inside a row of them, as the next failure after it says, which the hub says only
/// when nothing between them ended the row.
fn inside_a_row(log: &SessionLog, seq: Seq) -> bool {
    let next = nearby::events_after(log, seq, NEAR).find(|event| is_the_agents_own_failure(&event.body));
    next.is_some_and(
        |next| matches!(&next.body, EventBody::RequestFailed { again: Some(again), .. } if again.previous < seq),
    )
}

/// The rows to redraw when the rows `changed` change, from as far as [`NEAR`] rows before them when they hold a failure
/// the agent had rather than a subagent, which hosts the card that says what's before it. A page that loads puts
/// every row out of date already.
pub(crate) fn redrawn_with(log: &SessionLog, changed: Range<usize>) -> Range<usize> {
    let loaded = changed.start..changed.end.min(log.row_count());
    let fails =
        loaded.into_iter().any(|ix| matches!(log.row(ix), Row::Event(event) if is_the_agents_own_failure(&event.body)));
    if !fails {
        return changed;
    }
    changed.start.saturating_sub(NEAR)..changed.end
}
