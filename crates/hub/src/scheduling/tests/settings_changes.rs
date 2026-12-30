use std::pin::pin;

use protocol::capability::approvals::{Asks, Decision, Remember, Request};
use protocol::capability::calls::Call;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::TurnOutcome;
use protocol::model::{ApprovalId, RunId};
use tokio::task::JoinHandle;
use waiting::task::{for_signal, wait};

use super::super::RunCaller;
use super::bench::{Bench, another_agent, on, running, starting};

pub(super) const ALLOW: Decision = Decision::Allow { remember: Remember::Once };

fn request() -> Request {
    let call =
        Call::Mcp { server: "roundhouse".into(), tool: "configure_project".into(), input: serde_json::json!({}) };
    Request { asks: Asks::Call { call }, suggested: Vec::new(), always: true, why: Some("Faster starts".into()) }
}

impl Bench {
    fn caller(&self, run: u64, observed: Option<u64>) -> RunCaller {
        RunCaller { observed, link: self.connection.unwrap(), run: RunId::new(run) }
    }

    async fn is_live(&self, caller: RunCaller) -> bool {
        for_signal("the chat to say whether a run is live", self.chat.is_live(caller)).await
    }

    fn still_open(&self) -> usize {
        self.store.open_approvals(&"s".into()).unwrap().len()
    }

    /// Returns once the person can see it.
    pub(super) async fn proposes(&self, turn: u64) -> (ApprovalId, JoinHandle<Result<(), ApiError>>) {
        let (chat, caller, id) =
            (self.chat.clone(), self.caller(1, Some(turn)), ApprovalId::for_settings_change(&turn.to_string()));
        let asked = id.clone();
        let asking = tokio::spawn(async move { chat.approve_change(caller, asked, request()).await });
        wait("the change to be asked for", || self.still_open() == 1).await;
        (id, asking)
    }
}

async fn refused(asking: JoinHandle<Result<(), ApiError>>) -> String {
    let error = for_signal("the change to be refused", asking).await.unwrap().unwrap_err();
    assert_eq!(error.code, ErrorCode::Conflict);
    error.message
}

#[tokio::test]
async fn only_the_chats_run_on_its_current_connection_is_live() {
    let mut bench = Bench::running_a().await;
    let first = bench.caller(1, Some(1));
    assert!(bench.is_live(first).await);

    bench.disconnect().await;
    bench.connect().await;
    bench.caught_up().await;
    assert!(!bench.is_live(first).await);
    assert!(bench.is_live(bench.caller(1, Some(1))).await);

    bench.runs(on(2, &another_agent(), running()));
    bench.settled().await;
    assert!(!bench.is_live(bench.caller(1, Some(1))).await);
    assert!(bench.is_live(bench.caller(2, Some(1))).await);

    bench.exits_on(2, true);
    bench.settled().await;
    assert!(!bench.is_live(bench.caller(2, Some(1))).await);
}

#[tokio::test]
async fn a_new_agents_call_that_beats_the_event_about_it_waits_for_it() {
    for replaces_another in [false, true] {
        let bench = if replaces_another { Bench::running_a().await } else { Bench::new().await };
        let chat = bench.chat.clone();
        let mut live = pin!(chat.is_live(bench.caller(2, None)));
        tokio::select! {
            biased;
            _ = &mut live => panic!("answered before the hub heard of the run"),
            () = bench.settled() => {}
        }

        bench.runs(on(2, &another_agent(), starting()));

        assert!(for_signal("the call to be let through", live).await);
    }
}

#[tokio::test]
async fn a_call_that_beats_its_connection_to_the_chat_waits_for_it() {
    let mut bench = Bench::running_a().await;
    bench.disconnect().await;
    let caller = RunCaller { observed: Some(1), link: crate::worker_link::WorkerLinkId::next(), run: RunId::new(1) };
    let chat = bench.chat.clone();
    let mut live = pin!(chat.is_live(caller));
    // The chat has the call by the time it answers what's asked after it.
    tokio::select! {
        biased;
        _ = &mut live => panic!("answered before the chat had the connection"),
        () = bench.settled_offline() => {}
    }

    bench.connect_as(caller.link).await;

    assert!(for_signal("the call to be let through", live).await);
}

#[tokio::test]
async fn a_change_to_settings_waits_for_one_answer_from_the_person() {
    let bench = Bench::running_a().await;
    for (decision, message) in
        [(ALLOW, None), (protocol::fixtures::deny(None), Some("The person declined the change. Do not retry it."))]
    {
        let (id, asking) = bench.proposes(1).await;
        assert!(bench.saved().undecided.contains(&id));
        let lasting = bench.chat.decide_change(id.clone(), Decision::Unknown).await.unwrap_err();
        assert_eq!(lasting.code, ErrorCode::InvalidRequest);

        bench.chat.decide_change(id.clone(), decision).await.unwrap();

        match message {
            None => for_signal("the change to go ahead", asking).await.unwrap().unwrap(),
            Some(message) => assert_eq!(refused(asking).await, message),
        }
        assert_eq!(bench.still_open(), 0);
        assert!(bench.saved().turn().is_some());
        assert_eq!(bench.chat.decide_change(id, ALLOW).await.unwrap_err().code, ErrorCode::Conflict);
    }
}

#[tokio::test]
async fn losing_the_connection_leaves_a_change_to_settings_to_be_answered() {
    let mut bench = Bench::running_a().await;
    let (id, asking) = bench.proposes(1).await;

    bench.disconnect().await;
    assert_eq!(bench.still_open(), 1);
    bench.connect().await;
    bench.caught_up().await;
    bench.chat.decide_change(id, ALLOW).await.unwrap();

    for_signal("the change to go ahead", asking).await.unwrap().unwrap();
}

#[tokio::test]
async fn a_change_to_settings_ends_with_the_turn_that_asked_for_it() {
    for case in ["the turn ends", "the agent exits", "another run replaces it", "the person stops it"] {
        let mut bench = Bench::running_a().await;
        let (id, asking) = bench.proposes(1).await;

        match case {
            "the turn ends" => bench.turn_ends(TurnOutcome::Success),
            "the agent exits" => bench.exits(true),
            "another run replaces it" => bench.runs(on(2, &another_agent(), running())),
            _ => bench.request_stop().await,
        }

        assert_eq!(refused(asking).await, "The request expired or was cancelled. Nothing was changed.", "{case}");
        wait("the request to close", || bench.still_open() == 0).await;
        assert_eq!(bench.chat.decide_change(id, ALLOW).await.unwrap_err().code, ErrorCode::Conflict, "{case}");
    }
}

#[tokio::test]
async fn a_new_turn_without_an_idle_report_cant_inherit_an_approval() {
    let bench = Bench::running_a().await;
    let (id, asking) = bench.proposes(1).await;
    bench.turn_ends(TurnOutcome::Success);
    bench.runs(super::bench::running_turn(2));
    bench.settled().await;

    assert_eq!(bench.still_open(), 0);
    assert_eq!(bench.chat.decide_change(id, ALLOW).await.unwrap_err().code, ErrorCode::Conflict);
    refused(asking).await;
    let (id, asking) = bench.proposes(2).await;
    bench.chat.decide_change(id, ALLOW).await.unwrap();
    for_signal("the new turn to get its answer", asking).await.unwrap().unwrap();
}

#[tokio::test]
async fn a_change_to_settings_nobody_waits_for_cant_be_allowed() {
    let bench = Bench::running_a().await;
    let (id, asking) = bench.proposes(1).await;

    asking.abort();
    let _ = asking.await;

    assert_eq!(bench.chat.decide_change(id, ALLOW).await.unwrap_err().code, ErrorCode::Conflict);
    bench.settled().await;
    assert_eq!(bench.still_open(), 0);
}

#[tokio::test]
async fn restarting_withdraws_the_hubs_requests_and_keeps_the_agents_open() {
    let bench = Bench::running_a().await;
    let (id, _asking) = bench.proposes(1).await;
    let worker = ApprovalId::from("worker");
    let computer = ApprovalId::for_computer("computer");
    let ask =
        |id: &ApprovalId| protocol::fixtures::approval_request(id.as_str(), protocol::fixtures::to_run("ls")).into();
    bench.says(ask(&worker));
    let mut waiting = running();
    waiting.foreground = protocol::worker::executions::Foreground::WaitingApproval { turn: 1 };
    bench.runs(waiting);
    bench.settled().await;
    bench.store.append(&"s".into(), None, &ask(&computer)).unwrap();
    assert_eq!(bench.still_open(), 3);

    let bench = bench.restart_the_hub().await.restart_the_hub().await;

    assert_eq!(bench.store.open_approvals(&"s".into()).unwrap(), [worker]);
    assert_eq!(bench.chat.decide_change(id, ALLOW).await.unwrap_err().code, ErrorCode::Conflict);
}

#[tokio::test]
async fn an_agent_between_turns_cant_ask_to_change_settings() {
    let bench = Bench::running_a().await;
    bench.turn_ends(TurnOutcome::Success);
    bench.settled().await;

    let id = ApprovalId::for_settings_change("1");
    let asked = bench.chat.approve_change(bench.caller(1, Some(1)), id, request()).await;

    assert_eq!(asked.unwrap_err().message, "The agent is no longer working in this chat.");
    assert_eq!(bench.still_open(), 0);
}

#[tokio::test]
async fn recording_a_result_expires_its_approval_in_the_same_commit_and_only_once() {
    let bench = Bench::running_a().await;
    let (_id, _asking) = bench.proposes(1).await;
    let result = bench.next("s", super::archiving::succeeded(super::archiving::success()));
    let before = bench.saved();
    let refuse = "CREATE TRIGGER refused BEFORE INSERT ON events WHEN NEW.kind = 'approval_resolved'
                  BEGIN SELECT RAISE(ABORT, 'no'); END";
    bench.store.holding_writes().execute_batch(refuse).unwrap();
    assert!(bench.records("s", &result).is_none());
    assert_eq!(bench.saved(), before);
    assert_eq!(bench.still_open(), 1);

    bench.store.holding_writes().execute_batch("DROP TRIGGER refused").unwrap();
    assert_eq!(bench.records("s", &result), Some((crate::store::Report::Recorded, None)));
    assert_eq!(bench.still_open(), 0);
    assert!(bench.saved().turn().is_none());
    let last = || bench.store.end_of_log(&"s".into()).unwrap();
    let through = last();
    assert_eq!(bench.records("s", &result), Some((crate::store::Report::Repeated, None)));
    assert_eq!(last(), through);
}
