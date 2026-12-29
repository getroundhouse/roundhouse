use std::pin::pin;

use protocol::capability::approvals::{Asks, Decision, Remember, Request};
use protocol::capability::calls::Call;
use protocol::client::chat_view::ChatStatus;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::TurnOutcome;
use protocol::model::{ApprovalId, RunId, SessionStatus};
use tokio::task::JoinHandle;
use waiting::task::{for_signal, wait};

use super::super::{Calling, RunCaller};
use super::bench::{Bench, another_agent, on, running, starting};

const ALLOW: Decision = Decision::Allow { remember: Remember::Once };

fn request() -> Request {
    let call =
        Call::Mcp { server: "roundhouse".into(), tool: "configure_project".into(), input: serde_json::json!({}) };
    Request { asks: Asks::Call { call }, suggested: Vec::new(), always: true, why: Some("Faster starts".into()) }
}

impl Bench {
    fn caller(&self, run: u64) -> RunCaller {
        RunCaller { link: self.connection.unwrap(), run: RunId::new(run) }
    }

    async fn is_live(&self, caller: RunCaller) -> bool {
        for_signal("the chat to say whether a run is live", self.chat.is_live(caller, Calling::Agent)).await
    }

    fn recorded_status(&self) -> SessionStatus {
        self.store.get_session(&"s".into()).unwrap().session.status
    }

    fn still_open(&self) -> usize {
        self.store.open_approvals(&"s".into()).unwrap().len()
    }

    /// Returns once the person can see it.
    async fn proposes(&self) -> (ApprovalId, JoinHandle<Result<(), ApiError>>) {
        let (chat, caller, id) = (self.chat.clone(), self.caller(1), ApprovalId::for_settings_change("1"));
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
    let first = bench.caller(1);
    assert!(bench.is_live(first).await);

    bench.disconnect().await;
    bench.connect().await;
    bench.caught_up().await;
    assert!(!bench.is_live(first).await);
    assert!(bench.is_live(bench.caller(1)).await);

    bench.runs(on(2, &another_agent(), running()));
    bench.settled().await;
    assert!(!bench.is_live(bench.caller(1)).await);
    assert!(bench.is_live(bench.caller(2)).await);

    bench.exits_on(2, true);
    bench.settled().await;
    assert!(!bench.is_live(bench.caller(2)).await);
}

#[tokio::test]
async fn a_new_agents_call_that_beats_the_event_about_it_waits_for_it() {
    for replaces_another in [false, true] {
        let bench = if replaces_another { Bench::running_a().await } else { Bench::new().await };
        let chat = bench.chat.clone();
        let mut live = pin!(chat.is_live(bench.caller(2), Calling::Agent));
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
async fn discovery_can_run_during_launch_but_an_early_tool_call_waits_for_the_turn() {
    let mut bench = Bench::new().await;
    bench.send_to_worker("a").await;
    bench.runs(starting());
    bench.settled().await;
    let caller = bench.caller(1);
    assert!(bench.is_live(caller).await);
    let mut tool = pin!(bench.chat.is_live(caller, Calling::Tool));
    tokio::select! {
        biased;
        _ = &mut tool => panic!("the hub still sees an agent starting"),
        () = bench.settled() => {}
    }
    bench.runs(running());
    bench.accepts("a");
    assert!(for_signal("the call to reach the hub", tool).await);
}

#[tokio::test]
async fn a_call_that_beats_its_connection_to_the_chat_waits_for_it() {
    let mut bench = Bench::running_a().await;
    bench.disconnect().await;
    let caller = RunCaller { link: crate::worker_link::WorkerLinkId::next(), run: RunId::new(1) };
    let chat = bench.chat.clone();
    let mut live = pin!(chat.is_live(caller, Calling::Agent));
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
        let (id, asking) = bench.proposes().await;
        bench.until("the chat to wait for the person", |view| view.status == ChatStatus::WaitingApproval).await;
        assert_eq!(bench.recorded_status(), SessionStatus::WaitingApproval);
        let lasting = bench.chat.decide_change(id.clone(), Decision::Unknown).await.unwrap_err();
        assert_eq!(lasting.code, ErrorCode::InvalidRequest);

        bench.chat.decide_change(id.clone(), decision).await.unwrap();

        match message {
            None => for_signal("the change to go ahead", asking).await.unwrap().unwrap(),
            Some(message) => assert_eq!(refused(asking).await, message),
        }
        assert_eq!(bench.still_open(), 0);
        bench.until("the turn to go on", |view| view.status == ChatStatus::Working).await;
        assert_eq!(bench.chat.decide_change(id, ALLOW).await.unwrap_err().code, ErrorCode::Conflict);
    }
}

#[tokio::test]
async fn losing_the_connection_leaves_a_change_to_settings_to_be_answered() {
    let mut bench = Bench::running_a().await;
    let (id, asking) = bench.proposes().await;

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
        let (id, asking) = bench.proposes().await;

        match case {
            "the turn ends" => bench.ends_its_turn(),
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
async fn a_change_to_settings_nobody_waits_for_cant_be_allowed() {
    let bench = Bench::running_a().await;
    let (id, asking) = bench.proposes().await;

    asking.abort();
    let _ = asking.await;

    assert_eq!(bench.chat.decide_change(id, ALLOW).await.unwrap_err().code, ErrorCode::Conflict);
    bench.settled().await;
    assert_eq!(bench.still_open(), 0);
}

#[tokio::test]
async fn restarting_withdraws_the_hubs_requests_and_keeps_the_agents_open() {
    let bench = Bench::running_a().await;
    let (id, _asking) = bench.proposes().await;
    let worker = ApprovalId::from("worker");
    let computer = ApprovalId::for_computer("computer");
    let ask =
        |id: &ApprovalId| protocol::fixtures::approval_request(id.as_str(), protocol::fixtures::to_run("ls")).into();
    bench.says(ask(&worker));
    let mut waiting = running();
    waiting.foreground = protocol::worker::sessions::Foreground::WaitingApproval { turn: None };
    bench.runs(waiting);
    bench.settled().await;
    bench.store.append(&"s".into(), None, &ask(&computer)).unwrap();
    assert_eq!(bench.still_open(), 3);

    let bench = bench.restart_the_hub().await.restart_the_hub().await;

    assert_eq!(bench.store.open_approvals(&"s".into()).unwrap(), [worker]);
    assert_eq!(bench.recorded_status(), SessionStatus::WaitingApproval);
    assert_eq!(bench.chat.decide_change(id, ALLOW).await.unwrap_err().code, ErrorCode::Conflict);
}

#[tokio::test]
async fn an_agent_between_turns_cant_ask_to_change_settings() {
    let bench = Bench::running_a().await;
    bench.turn_ends(TurnOutcome::Success);
    bench.runs(super::bench::idle());
    bench.settled().await;

    let id = ApprovalId::for_settings_change("1");
    let asked = bench.chat.approve_change(bench.caller(1), id, request()).await;

    assert_eq!(asked.unwrap_err().message, "The agent is no longer working in this chat.");
    assert_eq!(bench.still_open(), 0);
}
