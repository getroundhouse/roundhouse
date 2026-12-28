//! An approval that the hub's settings answer, so nobody is asked.

use protocol::event::EventBody;
use protocol::fixtures::{allow_once, approval_request, to_run};
use protocol::model::{RunId, SessionStatus};
use protocol::worker::sessions::{ControlOutcome, Execution, Foreground, Said, WorkerEvent};
use test_worker::SessionCommand;

use super::super::Answered;
use super::bench::{Bench, busy};
use crate::lifecycle::Work;

#[tokio::test]
async fn an_approval_the_settings_allow_is_owed_to_the_agent_until_it_hears_even_across_a_restart() {
    let mut bench = Bench::running_a().await;
    let allow = "UPDATE hub_settings SET allow_asked_in_full_access = 1";
    bench.store.holding_writes().execute_batch(allow).unwrap();
    let run = RunId::new(1);
    let body = EventBody::from(approval_request("ls", to_run("ls")));
    let said = Box::new(Said { body, timing: None, raw: None, files: Vec::new() });
    bench.report(WorkerEvent::Said { run, said });
    bench.runs(Execution { foreground: Foreground::WaitingApproval { turn: None }, ..busy() });
    let SessionCommand::Control(told) = bench.commanded().await.command else { panic!("not told") };
    assert_eq!(told.run, run);
    bench.settled().await;
    let record = bench.store.get_session(&"s".into()).unwrap().session;
    assert_eq!(record.status, SessionStatus::Running, "nobody is told it waits");
    let risks = bench.store.work_at_risk(&record.workspace_id, &bench.owners.fresh()).unwrap();
    assert_eq!(risks, [(record.id, Work::Turn)]);

    let mut bench = bench.restart_the_hub().await;
    assert_eq!(bench.saved().answered, [Answered { run, approval: "ls".into(), decision: allow_once() }]);
    assert!(bench.store.open_approvals(&"s".into()).unwrap().is_empty());

    bench.connect().await;
    bench.report(WorkerEvent::ControlCompleted {
        id: told.id,
        run,
        control: told.control,
        outcome: ControlOutcome::Done,
    });
    bench.settled().await;
    assert!(bench.saved().answered.is_empty());
}
