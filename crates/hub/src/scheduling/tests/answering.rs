//! Answers to approvals. The log has one as answered once the agent takes it, or at once if the agent can't be reached.

use protocol::capability::Claimed;
use protocol::capability::approvals::{Decision, DecisionPart, Requests};
use protocol::capability::asking::{Question, QuestionAnswer, TypedAnswer};
use protocol::event::EventBody;
use protocol::fixtures::{allow_once, approval_request, asking, deny, question, to_run};
use protocol::model::{ApprovalId, StoppedBy};
use protocol::worker::executions::{ControlOutcome, Execution, Foreground, WorkerEvent};

use super::super::{Answered, ControlError};
use super::bench::{Bench, idle, running};
use super::controlling::{Asking, RUN, answer};

impl Bench {
    /// `a` has asked whether it can go on.
    async fn asking(body: impl Into<EventBody>) -> Self {
        let bench = Self::running_a().await;
        let mut waiting = running();
        let claims = waiting.run.as_mut().unwrap().capabilities.as_mut().unwrap();
        claims.approvals.requests = Some(Requests { parts: vec![DecisionPart::Words], kept: Vec::new() });
        claims.asking.questions = Some(Claimed {});
        claims.asking.server_requests = Some(Claimed {});
        waiting.foreground = Foreground::WaitingApproval { turn: 1 };
        bench.says(body.into());
        bench.runs(waiting);
        bench.settled().await;
        bench
    }

    /// `a` asked, and was answered with its worker out of reach.
    async fn answered_offline(decision: Decision) -> Self {
        let mut bench = Self::asking(approval_request("ls", to_run("ls"))).await;
        bench.disconnect().await;
        answer(bench.decide("ls", decision)).await.unwrap();
        assert!(bench.open().is_empty(), "nobody is asked again");
        bench
    }

    fn decide(&self, approval: &str, decision: Decision) -> Asking {
        let (chat, approval) = (self.chat.clone(), ApprovalId::from(approval));
        tokio::spawn(async move { chat.decide(approval, decision).await })
    }

    fn open(&self) -> Vec<ApprovalId> {
        self.store.open_approvals(&"s".into()).unwrap()
    }

    fn answers_logged(&self) -> usize {
        self.bodies().iter().filter(|body| matches!(body, EventBody::ApprovalResolved { .. })).count()
    }

    fn warned(&self) -> usize {
        self.bodies().iter().filter(|body| matches!(body, EventBody::Notice { .. })).count()
    }
}

fn secret() -> (EventBody, Decision) {
    let secret = Question { typed: TypedAnswer::Secret, ..question("Password?", &[], false) };
    let typed = QuestionAnswer { typed: Some("hunter2".into()), picked: Vec::new() };
    (approval_request("q", asking(vec![secret])).into(), Decision::Answer { answers: vec![typed] })
}

#[tokio::test]
async fn a_secret_answer_reaches_the_agent_and_is_never_saved_even_with_the_agent_out_of_reach() {
    let (asks, typed) = secret();
    let mut bench = Bench::asking(asks).await;
    let deciding = bench.decide("q", typed.clone());
    let asked = bench.asked().await;
    assert!(format!("{:?}", asked.control).contains("hunter2"));
    assert_eq!(bench.open(), ["q".into()], "open until the agent has it");
    assert!(answer(bench.decide("q", typed.clone())).await.is_err(), "someone else has answered");
    bench.disconnect().await;
    assert!(matches!(answer(deciding).await, Err(ControlError::Unconfirmed(_))));
    assert!(matches!(answer(bench.decide("q", typed)).await, Err(ControlError::NotSent)));
    assert_eq!((bench.open(), bench.saved().answered), (vec!["q".into()], vec![]));

    bench.completes(asked, ControlOutcome::Done);
    bench.connect().await;
    bench.caught_up().await;
    assert!(bench.open().is_empty(), "the agent had it after all");
    let log = format!("{:?}", bench.bodies());
    assert!(log.contains("ApprovalResolved") && !log.contains("hunter2"), "{log}");
}

#[tokio::test]
async fn an_answer_the_agent_refuses_leaves_the_approval_open() {
    let mut bench = Bench::asking(approval_request("ls", to_run("ls"))).await;
    let refused = bench.decide("ls", allow_once());
    let asked = bench.asked().await;
    bench.completes(asked, ControlOutcome::Refused("no such request".into()));
    assert!(matches!(answer(refused).await, Err(ControlError::Refused(_))));
    assert_eq!((bench.open(), bench.answers_logged()), (vec!["ls".into()], 0));
}

#[tokio::test]
async fn an_answer_with_the_agent_out_of_reach_is_kept_and_goes_to_it_once_even_across_a_restart() {
    let bench = Bench::answered_offline(deny(Some("use rg"))).await;
    assert!(answer(bench.decide("ls", allow_once())).await.is_err(), "it's answered");
    let owed = Answered { run: RUN, approval: "ls".into(), decision: deny(Some("use rg")) };

    let mut bench = bench.restart_the_hub().await;
    assert_eq!(bench.saved().answered, [owed]);
    bench.connect().await;
    let asked = bench.asked().await;
    let expected = protocol::capability::Control::Decide { approval: "ls".into(), decision: deny(Some("use rg")) };
    assert_eq!(asked.control.as_deref(), Some(&expected));
    assert_eq!(bench.saved().answered.len(), 1, "owed until the agent says it has it");

    // The connection goes before the hub hears, though the agent took it.
    bench.disconnect().await;
    bench.completes(asked, ControlOutcome::Done);
    bench.connect().await;
    bench.caught_up().await;
    assert_eq!((bench.saved().answered.len(), bench.answers_logged(), bench.warned()), (0, 1, 0));
    bench.request_stop().await;
}

#[tokio::test]
async fn a_kept_answer_the_agent_never_takes_is_said_and_asked_for_again_if_the_agent_still_waits() {
    let mut bench = Bench::answered_offline(allow_once()).await;
    bench.connect().await;
    let asked = bench.asked().await;
    bench.completes(asked, ControlOutcome::Refused("no".into()));
    bench.settled().await;
    assert_eq!((bench.open(), bench.warned()), (vec!["ls".into()], 1));
    bench.disconnect().await;
    answer(bench.decide("ls", allow_once())).await.unwrap();
    bench.connect().await;
    let again = bench.asked().await;
    bench.runs(idle());
    bench.completes(again, ControlOutcome::Refused("nobody asked".into()));
    bench.settled().await;
    assert_eq!((bench.open(), bench.warned()), (vec![], 2), "the agent no longer waits");

    for exits in [true, false] {
        let mut bench = Bench::answered_offline(allow_once()).await;
        if exits {
            bench.exits(true);
            bench.runs(Execution::without_an_agent());
            bench.connect().await;
        } else {
            bench.worker.restart();
            bench.runs(Execution::without_an_agent());
            bench.connect().await;
        }
        bench.caught_up().await;
        assert_eq!((bench.open(), bench.warned(), bench.saved().answered.len()), (vec![], 1, 0));
    }
}

#[tokio::test]
async fn stop_withdraws_a_kept_answer() {
    let mut bench = Bench::answered_offline(allow_once()).await;
    bench.chat.stop(StoppedBy::Person).await.unwrap();
    assert!(bench.saved().answered.is_empty());
    bench.connect().await;
    bench.told_to_stop().await;
    bench.runs(idle());
    bench.report(WorkerEvent::Stopped);
    bench.settled().await;
    bench.send_to_worker("b").await;
}

#[tokio::test]
async fn a_server_form_only_records_an_answer_that_matches_the_saved_fields() {
    use protocol::capability::approvals::Asks;
    use protocol::capability::asking::{Field, FieldKind, Required, ServerAnswer, ServerRequest, ServerWants};
    use protocol::client::{ApiError, ErrorCode};

    let seats = Field {
        key: "seats".into(),
        title: "Seats".into(),
        required: Required::Yes,
        description: None,
        kind: FieldKind::Number {
            integer: true,
            default: Some(2.into()),
            minimum: Some(1.into()),
            maximum: Some(8.into()),
        },
    };
    let notes = Field {
        key: "notes".into(),
        title: "Notes".into(),
        required: Required::No,
        description: None,
        kind: FieldKind::Text { default: None, format: None, min_length: None, max_length: None },
    };
    let server = ServerRequest {
        server: "bookings".into(),
        message: "Reserve seats?".into(),
        wants: ServerWants::Form { fields: vec![seats, notes] },
    };
    let request = approval_request("form", Asks::Server(server));
    let mut bench = Bench::asking(request).await;
    let reserve =
        |count: i32| Decision::Respond(ServerAnswer::Accept { values: [("seats".to_owned(), count.into())].into() });
    let oversized = Decision::Respond(ServerAnswer::Accept {
        values: [("seats".into(), 4.into()), ("notes".into(), "a".repeat(512 * 1024).into())].into(),
    });
    for invalid in [reserve(9), oversized] {
        let error = answer(bench.decide("form", invalid)).await.unwrap_err();
        assert_eq!(ApiError::from(error).code, ErrorCode::InvalidRequest);
    }
    assert_eq!(bench.answers_logged(), 0);
    assert_eq!(bench.open(), ["form".into()]);
    let deciding = bench.decide("form", reserve(4));
    let asked = bench.asked().await;
    bench.completes(asked, ControlOutcome::Done);
    answer(deciding).await.unwrap();
    let restarted = bench.restart_the_hub().await;
    assert!(restarted.open().is_empty());
    assert_eq!(restarted.answers_logged(), 1);
    assert!(restarted.bodies().iter().any(|body| matches!(body,
        EventBody::ApprovalResolved {decision:Some(answer),..} if **answer==reserve(4))));
}
