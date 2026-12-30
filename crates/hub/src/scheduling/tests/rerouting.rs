use protocol::capability::output::{RerouteLasts, RerouteReason, Rerouted};
use protocol::capability::{Capabilities, Claimed, Report};
use protocol::event::{EventBody, ModelReroute, TurnOutcome};
use protocol::model::{ModelName, RunId};
use protocol::worker::executions::{AgentRun, Execution, WorkerEvent};

use super::bench::{Bench, idle, running};

/// Run 1, whose agent says it reports each reroute.
fn claiming(execution: Execution) -> Execution {
    let mut claims = Capabilities::default();
    claims.output.rerouting = Some(Claimed {});
    let run = execution.run.map(|run| AgentRun { capabilities: Some(claims), ..run });
    Execution { run, ..execution }
}

impl Bench {
    fn reroutes(&self, run: u64, to: &'static str) {
        let report = Report::Rerouted(Rerouted {
            from: ModelName::named("luna"),
            to: ModelName::named(to),
            after_models: 1,
            why: RerouteReason::Unknown,
            lasts: RerouteLasts::Turn,
        });
        self.report(WorkerEvent::Reported { run: RunId::new(run), report: Box::new(report) });
    }

    fn logged_reroutes(&self) -> Vec<ModelReroute> {
        let bodies = self.bodies().into_iter();
        bodies.filter_map(|body| if let EventBody::ModelRerouted(route) = body { Some(route) } else { None }).collect()
    }

    /// On each turn's card.
    fn cards(&self) -> Vec<Vec<ModelReroute>> {
        let bodies = self.bodies().into_iter();
        let cards = bodies
            .filter_map(|body| if let EventBody::TurnEnded { reroutes, .. } = body { Some(reroutes) } else { None });
        cards.collect()
    }
}

#[tokio::test]
async fn a_reroute_is_logged_before_its_turn_ends_and_is_on_only_that_turns_card_even_across_a_restart() {
    let bench = Bench::running_a().await;
    bench.runs(claiming(running()));
    bench.reroutes(1, "sol");
    bench.settled().await;
    let first = bench.logged_reroutes();
    assert_eq!(first.iter().map(|route| &route.to).collect::<Vec<_>>(), [&ModelName::named("sol")]);
    assert_eq!((&first[0].from, first[0].after_models), (&ModelName::named("luna"), 1));
    assert!(first[0].after_ms.is_some());

    let mut bench = bench.restart_the_hub().await;
    bench.connect().await;
    bench.caught_up().await;
    bench.reroutes(1, "terra");
    bench.turn_ends(TurnOutcome::Success);
    bench.runs(claiming(idle()));
    bench.runs(claiming(super::bench::running_turn(2)));
    bench.turn_ends_on(1, 2, TurnOutcome::Success);
    bench.settled().await;

    let logged = bench.logged_reroutes();
    assert_eq!((logged.len(), &logged[1].to), (2, &ModelName::named("terra")));
    assert_eq!(bench.cards(), [logged, Vec::new()]);
}

#[tokio::test]
async fn only_the_current_run_can_report_a_reroute_in_a_turn_it_claims_to_cover() {
    let bench = Bench::running_a().await;
    bench.reroutes(1, "unclaimed");
    bench.runs(claiming(running()));
    bench.reroutes(2, "another-run");
    bench.turn_ends(TurnOutcome::Success);
    bench.runs(claiming(idle()));
    bench.reroutes(1, "between-turns");
    bench.settled().await;

    assert_eq!(bench.logged_reroutes(), []);
}
