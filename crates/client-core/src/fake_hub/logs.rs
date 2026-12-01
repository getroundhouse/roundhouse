use std::collections::HashMap;
use std::convert::Infallible;

use protocol::client::HubFrame;
use protocol::client::log::ReadLimit;
use protocol::event::SessionEvent;
use protocol::model::{Place, PromptLine, Seq, SessionId, SettledAt, SubagentId};

use super::world::World;

pub(super) fn log_from(world: &World, id: &SessionId, from_seq: Seq, subscription_id: u64) -> Vec<HubFrame> {
    let events = world.events_from(id, from_seq).map(|event| HubFrame::Event { subscription_id, event: event.clone() });
    let tail = HubFrame::Tail { subscription_id, tail: world.tails.get(id).cloned().unwrap_or_default() };
    events.chain(std::iter::once(tail)).collect()
}

pub(super) fn places_from(
    world: &World,
    id: &SessionId,
    subagent: Option<&SubagentId>,
    from: Place,
    subscription_id: u64,
) -> Vec<HubFrame> {
    let events =
        world.placed_from(id, subagent, from).map(|event| HubFrame::Event { subscription_id, event: event.clone() });
    let tail = world.tails.get(id).map_or_default(|tail| tail.of(subagent));
    events.chain(std::iter::once(HubFrame::Tail { subscription_id, tail })).collect()
}

/// Cut by what each takes in a hub's log: its body as JSON, and its raw line.
pub(super) fn read<'a>(limit: ReadLimit, events: impl Iterator<Item = &'a SessionEvent>) -> Vec<SessionEvent> {
    let sized = events.map(|event| {
        let size = serde_json::to_string(&event.body).unwrap().len() + event.raw.as_ref().map_or(0, String::len);
        Ok::<_, Infallible>((event.clone(), u64::try_from(size).unwrap()))
    });
    let Ok(sent) = limit.cut(sized);
    sent
}

/// Each is settled at the last event to settle it.
pub(super) fn prompt_lines(world: &World, id: &SessionId) -> Vec<PromptLine> {
    let settled: HashMap<Seq, SettledAt> = world.events_from(id, Seq::new(1)).filter_map(SettledAt::of).collect();
    let line = |line: PromptLine| match settled.get(&line.seq()) {
        Some(at) => line.settled_at(*at),
        None => line,
    };
    world.events_from(id, Seq::new(1)).filter_map(PromptLine::of).map(line).collect()
}
