//! Local context for turn starts, spoken replies and mode changes. Distances are in rows, including filtered places.

use std::sync::Arc;

use client_core::session_log::{Position, SessionLog};
use protocol::capability::approvals::ApprovalMode;
use protocol::client::reader::{Body, Item};
use protocol::model::Seq;

use super::NEAR;

pub(super) fn after<'a>(log: &'a SessionLog, item: &Item, reach: usize) -> impl Iterator<Item = &'a Item> + use<'a> {
    let position = item.order.position;
    let first = log.items().partition_point(|i| i.order.position <= position);
    let last = position.get().saturating_add(u64::try_from(reach).unwrap_or(u64::MAX));
    log.items()[first..].iter().take_while(move |i| i.order.position.get() <= last).map(Arc::as_ref)
}

pub(super) fn before<'a>(log: &'a SessionLog, item: &Item, reach: usize) -> impl Iterator<Item = &'a Item> + use<'a> {
    let position = item.order.position;
    let end = log.items().partition_point(|i| i.order.position < position);
    let first = position.get().saturating_sub(u64::try_from(reach).unwrap_or(u64::MAX));
    let mut next = Position::of_place(position).row().unwrap_or(0);
    log.items()[..end].iter().rev().map_while(move |i| {
        let row = Position::of_place(i.order.position).row()?;
        if i.order.position.get() < first || !log.holds(row + 1..next) {
            return None;
        }
        next = row;
        Some(i.as_ref())
    })
}

/// The hub checks the same changes in `can_retry_fresh` even if this client hasn't seen them yet.
pub(super) fn moved_on_after(log: &SessionLog, seq: Seq) -> bool {
    let Some(item) = log.item_of(seq) else { return false };
    after(log, item, usize::MAX).any(|item| {
        matches!(item.body, Body::UserPrompt { .. } | Body::AgentChanged { .. } | Body::CompactionAsked { .. })
    })
}

pub(super) fn mode_before(log: &SessionLog, item: &Item) -> Option<ApprovalMode> {
    before(log, item, usize::MAX).find_map(|previous| {
        if let Body::AgentMode { mode } = &previous.body {
            return Some(*mode);
        }
        let Body::AgentInit { mode, .. } = &previous.body else { return None };
        *mode
    })
}

pub(super) fn failed_request_ending(log: &SessionLog, end: Seq) -> Option<Seq> {
    let ended = log.item_of(end)?;
    if !matches!(ended.body, Body::TurnEnded { request_failed: true, .. }) {
        return None;
    }
    before(log, ended, NEAR)
        .take_while(|item| !matches!(item.body, Body::TurnEnded { .. } | Body::UserPrompt { .. }))
        .find(|item| matches!(item.body, Body::RequestFailed { .. }))
        .map(|item| item.order.id.seq)
}

#[cfg(test)]
mod tests {
    use protocol::capability::approvals::ApprovalMode;
    use protocol::event::{EventBody, TurnOutcome};
    use protocol::fixtures::{full_access, plan_mode};
    use protocol::model::Seq;

    use super::{Item, SessionLog, after, before, failed_request_ending};
    use crate::fixtures::{calls, event, failed_request, log, prompt, result, turn_ended};

    fn mode_before(log: &SessionLog, seq: Seq) -> Option<ApprovalMode> {
        super::mode_before(log, log.item_of(seq)?)
    }

    fn changed_to(mode: ApprovalMode) -> EventBody {
        EventBody::AgentMode { mode }
    }

    #[test]
    fn nearby_events_go_as_far_as_their_reach() {
        let log = log((1..=5).map(|seq| event(Seq::new(seq), result("x"))));
        let seqs = |items: Vec<&Item>| items.iter().map(|i| i.order.id.seq.get()).collect::<Vec<u64>>();
        let at = |n| log.item_of(Seq::new(n)).unwrap();

        assert_eq!(seqs(after(&log, at(2), 2).collect()), [3, 4]);
        assert_eq!(seqs(after(&log, at(4), 10).collect()), [5], "to the end of the log");
        assert_eq!(seqs(before(&log, at(4), 2).collect()), [3, 2], "nearest first");
        assert_eq!(seqs(before(&log, at(2), 10).collect()), [1], "to the start of the log");
    }

    #[test]
    fn a_result_names_the_member_it_answers() {
        let log = log([
            event(Seq::new(1), calls(&["a"])),
            event(Seq::new(2), calls(&["b", "c"])),
            event(Seq::new(3), result("c")),
        ]);

        let call = log.item_of(Seq::new(3)).unwrap().paired.unwrap();
        assert_eq!((call.seq, call.member), (Seq::new(2), 1));
        assert!(log.item_of(Seq::FIRST).unwrap().reply.is_none());
        assert!(log.item_of(Seq::new(2)).unwrap().reply.is_none());
    }

    #[test]
    fn the_mode_before_is_the_last_one_the_agent_reported() {
        let log = log([
            event(Seq::new(1), protocol::fixtures::turn_init(Some(plan_mode()))),
            event(Seq::new(2), changed_to(full_access())),
            event(Seq::new(3), result("a")),
            event(Seq::new(4), changed_to(plan_mode())),
        ]);

        assert_eq!(mode_before(&log, Seq::new(1)), None);
        assert_eq!(mode_before(&log, Seq::new(2)), Some(plan_mode()), "as a turn started");
        assert_eq!(mode_before(&log, Seq::new(4)), Some(full_access()));
    }

    #[test]
    fn the_initial_mode_survives_filtered_places_between_reports() {
        use protocol::client::reader::{Body, Document};
        use protocol::fixtures::item;

        let document = Document { chat: "chat".into(), child: None };
        let init = Body::AgentInit { mode: Some(plan_mode()), launch_only: false, recovered: false };
        let changed = item(Seq::new(100_000), Body::AgentMode { mode: full_access() });
        let log = client_core::session_log::SessionLog::from_items(&document, vec![item(Seq::FIRST, init), changed]);

        assert_eq!(mode_before(&log, Seq::new(100_000)), Some(plan_mode()));
    }

    #[test]
    fn the_mode_before_isnt_guessed_past_what_isnt_loaded() {
        let log = log([event(Seq::new(1), changed_to(plan_mode())), event(Seq::new(3), changed_to(full_access()))]);

        assert_eq!(mode_before(&log, Seq::new(3)), None);
    }

    #[test]
    fn an_agent_other_event_does_not_hide_the_mode_before_it() {
        let log = log([
            event(Seq::new(1), changed_to(plan_mode())),
            event(Seq::new(2), EventBody::AgentOther { kind: "future/event".into(), subagent: None }),
            event(Seq::new(3), changed_to(full_access())),
        ]);

        assert_eq!(mode_before(&log, Seq::new(3)), Some(plan_mode()));
    }

    #[test]
    fn the_failed_request_a_turn_ended_on_is_the_agents_newest_failure_in_that_turn() {
        // A chat document excludes the child's failure.
        let chat = |events: Vec<protocol::event::SessionEvent>| {
            log(events
                .into_iter()
                .filter(|e| !matches!(e.body, EventBody::RequestFailed { subagent: Some(_), .. }))
                .zip(1..)
                .map(|(mut event, place)| {
                    event.place = protocol::model::Place::new(place);
                    event
                }))
        };
        let ended = chat(vec![
            event(Seq::new(1), prompt("Go on")),
            event(Seq::new(2), failed_request(None)),
            event(Seq::new(3), failed_request(Some("call-1"))),
            event(Seq::new(4), turn_ended()),
        ]);
        let a_subagents = chat(vec![
            event(Seq::new(1), prompt("Go on")),
            event(Seq::new(2), failed_request(Some("call-1"))),
            event(Seq::new(3), turn_ended()),
        ]);
        let earlier = log([
            event(Seq::new(1), failed_request(None)),
            event(Seq::new(2), turn_ended()),
            event(Seq::new(3), prompt("Go on")),
            event(Seq::new(4), turn_ended()),
        ]);
        let went_past = log([
            event(Seq::new(1), failed_request(None)),
            event(Seq::new(2), protocol::fixtures::turn_ended(TurnOutcome::Error)),
        ]);

        assert_eq!(failed_request_ending(&ended, Seq::new(4)), Some(Seq::new(2)), "not the subagent's after it");
        assert_eq!(failed_request_ending(&a_subagents, Seq::new(3)), None, "a subagent's leaves the agent going");
        assert_eq!(failed_request_ending(&earlier, Seq::new(4)), None, "an earlier turn's");
        assert_eq!(failed_request_ending(&went_past, Seq::new(2)), None, "a turn whose end says why it failed itself");
    }
}
