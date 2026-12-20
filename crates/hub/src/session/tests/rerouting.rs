use protocol::capability::output::{RerouteLasts, RerouteReason, Rerouted};
use protocol::capability::{Capabilities, Claimed, Report};
use protocol::event::{AgentRunState, EventBody, SessionEvent, TurnOutcome};
use protocol::fixtures::{started_claiming, turn_ended};
use protocol::model::{ModelName, RunId, Seq};

use super::super::{CarriedOver, Item, LiveSession, Starting};
use crate::hub::Hub;
use crate::hub::tests::{carried_on, flushed, hub_in, hub_in_again, stand_in_worker, store_of};

const RUN: RunId = RunId::new(2);
const RUNNING: EventBody = EventBody::AgentState { state: AgentRunState::Running };

fn start() -> EventBody {
    let mut claims = Capabilities::default();
    claims.output.rerouting = Some(Claimed {});
    started_claiming(claims)
}

async fn event(live: &LiveSession, body: EventBody) {
    live.send_item(Item::Event {
        run: RUN,
        body: Box::new(body),
        raw: None,
        attachments: Vec::new(),
        seq: None,
        timing: None,
    })
    .await;
}

async fn reroute(live: &LiveSession, run: RunId, seq: u64, to: &'static str) {
    let report = Report::Rerouted(Rerouted {
        from: ModelName::named("luna"),
        to: ModelName::named(to),
        after_models: 1,
        why: RerouteReason::Unknown,
        lasts: RerouteLasts::Turn,
    });
    live.send_item(Item::Report { run, report, seq: Some(seq), timing: None }).await;
}

fn history(hub: &Hub) -> Vec<SessionEvent> {
    store_of(hub).read_events(&"s".into(), Seq::FIRST, 100, u64::MAX, false).unwrap()
}

#[tokio::test]
async fn a_reroute_is_in_the_log_immediately_and_on_just_its_card_even_across_a_restart_and_replay() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let live = carried_on(&hub, &stand_in_worker(&hub), RUN);
    event(&live, start()).await;
    event(&live, RUNNING).await;
    reroute(&live, RUN, 3, "sol").await;
    flushed(&live).await;

    let before = history(&hub);
    let EventBody::ModelRerouted(first) = &before.last().unwrap().body else { panic!("missing live reroute") };
    assert_eq!(first.from, ModelName::named("luna"));
    assert_eq!(first.to, ModelName::named("sol"));
    assert_eq!(first.after_models, 1);
    assert!(first.after_ms.is_some());
    drop(live);
    drop(hub);

    let hub = hub_in_again(dir.path());
    let link = stand_in_worker(&hub);
    let store = store_of(&hub);
    let starting = Starting::read(store, &"s".into()).unwrap();
    let recorded = store.recorded_from_worker(&"s".into()).unwrap();
    assert_eq!(recorded, Some((RUN, 3)));
    let carried = CarriedOver { link: link.id, run: RUN, recorded, untaken: Vec::new() };
    let live = LiveSession::start(&hub, starting, Some(carried));
    reroute(&live, RUN, 3, "sol").await;
    reroute(&live, RUN, 4, "terra").await;
    event(&live, turn_ended(TurnOutcome::Success)).await;
    event(&live, RUNNING).await;
    event(&live, turn_ended(TurnOutcome::Success)).await;
    flushed(&live).await;

    let reopened = history(&hub_in_again(dir.path()));
    let bodies: Vec<_> = reopened.iter().skip(before.len()).map(|event| &event.body).collect();
    let [
        EventBody::ModelRerouted(second),
        EventBody::TurnEnded { reroutes, .. },
        EventBody::AgentState { .. },
        EventBody::TurnEnded { reroutes: next, .. },
    ] = bodies.as_slice()
    else {
        panic!("unexpected events after reconnecting: {bodies:?}")
    };
    assert_eq!(second.to, ModelName::named("terra"));
    assert_eq!(reroutes, &[first.clone(), second.clone()]);
    assert!(next.is_empty());
}

#[tokio::test]
async fn only_the_current_run_can_report_a_reroute_in_a_turn_it_claims_to_cover() {
    let dir = tempfile::tempdir().unwrap();
    let hub = hub_in(dir.path());
    let live = carried_on(&hub, &stand_in_worker(&hub), RUN);
    event(&live, started_claiming(Capabilities::default())).await;
    event(&live, RUNNING).await;
    reroute(&live, RUN, 1, "unclaimed").await;
    event(&live, turn_ended(TurnOutcome::Success)).await;
    event(&live, start()).await;
    reroute(&live, RUN, 2, "between").await;
    event(&live, RUNNING).await;
    reroute(&live, RunId::new(1), 3, "stale").await;
    flushed(&live).await;
    assert!(!history(&hub).iter().any(|event| matches!(event.body, EventBody::ModelRerouted(_))));
}
