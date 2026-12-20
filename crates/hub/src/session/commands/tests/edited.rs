//! What decides it is tested in `crate::session::had_servers`. On tokio's paused clock, so that nothing more is asked
//! is known once the clock moves.

use std::sync::Arc;

use protocol::capability::setup::{ServerState, ToolServerState};
use protocol::client::tool_servers::ToolServerEdit;
use protocol::event::{AgentRunState, EventBody, TurnOutcome};
use protocol::model::{RunId, Seq, SessionStatus, ToolServerAuthEdit, ToolServerKey};
use protocol::prompt::Prompt;
use protocol::worker::WorkerResponse;
use tokio::sync::oneshot;

use super::launching::{current_run, exited};
use super::reconnecting::{Answered, Worker, says_server, settled};
use super::reloading::{Running, claims_reloading};
use crate::hub::Hub;
use crate::hub::tests::tool_servers_of;
use crate::session::queue::tests::ended;
use crate::session::{Item, LiveSession};
use crate::tool_servers::tests::{again, edit, edited_by_signing_in, renewed, signed_in, with_key};

pub(super) const URL: &str = "https://mcp.example.com/mcp";
pub(super) const QUERIED: &str = "https://mcp.example.com/mcp?tools=some";
pub(super) const ELSEWHERE: &str = "https://eu.mcp.example.com/mcp";

pub(super) fn at(url: &str) -> ToolServerEdit {
    ToolServerEdit { url: Some(url.into()), ..edit("t") }
}

pub(super) fn keyed(url: &str) -> ToolServerEdit {
    let key = Some(ToolServerKey::new("another"));
    let auth = ToolServerAuthEdit::Key { header: "Authorization".into(), key, url: url.into() };
    ToolServerEdit { auth: Some(auth), ..edit("t") }
}

pub(super) fn moved() -> ToolServerEdit {
    ToolServerEdit { url: Some(ELSEWHERE.into()), ..keyed(ELSEWHERE) }
}

fn edited(hub: &Arc<Hub>, asked: ToolServerEdit) {
    tool_servers_of(hub).edit(asked).unwrap();
}

async fn says(live: &LiveSession, run: RunId, state: ServerState) {
    let (name, hubs) = ("Linear".into(), Some("t".into()));
    let said = ToolServerState { hubs, ..ToolServerState::new(name, state) };
    says_server(live, run, said).await;
}

async fn event(live: &LiveSession, run: RunId, body: EventBody) {
    let body = Box::new(body);
    live.send_item(Item::Event { run, body, raw: None, attachments: Vec::new(), seq: None, timing: None }).await;
    settled(live).await;
}

pub(super) async fn connected() -> Running {
    given(claims_reloading(), ServerState::Connected).await
}

pub(super) async fn given(claims: protocol::capability::Capabilities, state: ServerState) -> Running {
    let running = Running::claiming_with(
        claims,
        || Ok(WorkerResponse::Ok),
        |servers| {
            servers.add(with_key("t", "Linear", "made-up")).unwrap();
        },
    );
    let running = running.await;
    running.said(state).await;
    running
}

impl Running {
    pub(super) async fn said(&self, state: ServerState) {
        says(&self.live, self.run, state).await;
    }

    pub(super) async fn connects(&self) {
        self.said(ServerState::Starting).await;
        self.said(ServerState::Connected).await;
    }

    pub(super) async fn turn(&self, state: AgentRunState) {
        event(&self.live, self.run, EventBody::AgentState { state }).await;
    }

    async fn taken(&self) {
        let log = self.hub.blocking(|store| store.read_events(&"s".into(), Seq::FIRST, 100, u64::MAX, false)).await;
        let is_prompt = |body: &EventBody| matches!(body, EventBody::UserPrompt { .. });
        let prompt = log.unwrap().into_iter().find(|event| is_prompt(&event.body)).unwrap().seq;
        event(&self.live, self.run, EventBody::PromptTaken { prompt }).await;
    }

    pub(super) async fn edited(&self, asked: ToolServerEdit) {
        edited(&self.hub, asked);
        settled(&self.live).await;
    }
}

/// Whether each change asks a run is `crate::session::had_servers`' table, and what ends a turn is the session's
/// progress's.
#[tokio::test(start_paused = true)]
async fn a_run_is_asked_once_its_turn_ends_or_at_once_where_its_on_none_and_only_once() {
    let idle = connected().await;
    idle.edited(at(QUERIED)).await;
    assert_eq!(idle.told(), ["reload Linear"]);

    let running = connected().await;
    running.turn(AgentRunState::Running).await;
    running.edited(at(QUERIED)).await;
    assert_eq!(running.told(), Vec::<String>::new());

    event(&running.live, running.run, ended(TurnOutcome::Success)).await;

    assert_eq!(running.told(), ["reload Linear"]);
    running.connects().await;
    running.turn(AgentRunState::Running).await;
    running.turn(AgentRunState::Idle).await;
    assert_eq!(running.told(), ["reload Linear"], "once");
}

#[tokio::test(start_paused = true)]
async fn a_run_is_asked_only_once_its_worker_has_the_server_as_its_edited() {
    for (state, asked, told) in
        [(ServerState::Failed, keyed(URL), "Linear"), (ServerState::Connected, moved(), "reload Linear")]
    {
        let running = given(claims_reloading(), state).await;
        let (answer, held) = oneshot::channel::<Answered>();
        *running.worker.next_set.lock() = Some(held);

        running.edited(asked).await;
        running.said(state).await;
        running.worker.mark("has it");
        answer.send(Ok(WorkerResponse::Ok)).unwrap();
        settled(&running.live).await;

        assert_eq!(running.told(), ["has it", told]);
    }
}

/// One server changed twice, so one reload has both edits, and the queued prompt is given once it's been asked.
#[tokio::test(start_paused = true)]
async fn whats_due_as_a_turn_ends_is_asked_for_once_and_before_the_next_prompt() {
    let running = connected().await;
    running.turn(AgentRunState::Running).await;
    running.edited(at(QUERIED)).await;
    running.edited(at(&format!("{QUERIED}&more"))).await;
    running.live.queue("q".into(), Prompt::new("next"), None).await.unwrap();
    settled(&running.live).await;

    running.turn(AgentRunState::Idle).await;

    assert_eq!(running.told(), ["reload Linear", "prompt"]);
}

/// The agent took a prompt during its turn, but its worker hasn't answered the hub yet. This holds
/// delivery while the hub records the next turn's prompt and marks the chat as running.
#[tokio::test(start_paused = true)]
async fn recording_the_next_prompt_before_delivery_catches_up_still_leaves_room_for_the_reload() {
    for queued in [true, false] {
        let running = connected().await;
        running.turn(AgentRunState::Running).await;
        running.edited(at(QUERIED)).await;
        assert!(running.waits());
        let (answer, held) = oneshot::channel::<Answered>();
        *running.worker.next_control.lock() = Some(held);
        running.hub.session_prompt("s".into(), None, Prompt::new("first"), None).await.unwrap();
        settled(&running.live).await;
        running.taken().await;

        if queued {
            running.live.queue("q".into(), Prompt::new("next"), None).await.unwrap();
        }
        running.turn(AgentRunState::Idle).await;
        if !queued {
            running.hub.session_prompt("s".into(), None, Prompt::new("next"), None).await.unwrap();
        }
        assert_eq!(running.live.status(), SessionStatus::Running);
        assert_eq!(running.told(), ["prompt"]);
        answer.send(Ok(WorkerResponse::Ok)).unwrap();
        running.live.delivered().await;

        assert_eq!(running.told(), ["prompt", "reload Linear", "prompt"], "queued: {queued}");
    }
}

/// It was sent as the hub was still giving the agent the one before it, so it was asked for ahead of the turn's end.
#[tokio::test(start_paused = true)]
async fn whats_due_as_a_turn_ends_comes_before_a_prompt_that_was_sent_before_then() {
    let running = connected().await;
    running.turn(AgentRunState::Running).await;
    running.edited(at(QUERIED)).await;
    let prompt = |text: &str| {
        let (hub, prompt) = (Arc::clone(&running.hub), Prompt::new(text));
        tokio::spawn(async move { hub.session_prompt("s".into(), None, prompt, None).await })
    };
    let (answer, held) = oneshot::channel::<Answered>();
    *running.worker.next_control.lock() = Some(held);
    let first = prompt("first");
    settled(&running.live).await;
    let second = prompt("second");
    settled(&running.live).await;

    running.taken().await;
    event(&running.live, running.run, ended(TurnOutcome::Success)).await;
    assert_eq!(running.told(), ["prompt"]);
    answer.send(Ok(WorkerResponse::Ok)).unwrap();
    settled(&running.live).await;
    first.await.unwrap().unwrap();
    second.await.unwrap().unwrap();

    assert_eq!(running.told(), ["prompt", "reload Linear", "prompt"]);
}

/// It was given the prompt as it wrote its last reply, and takes it as a new turn, which is the one to wait for.
#[tokio::test(start_paused = true)]
async fn a_turn_the_agent_is_about_to_start_with_a_prompt_it_has_been_given_is_one_its_on() {
    let running = connected().await;
    running.turn(AgentRunState::Running).await;
    running.hub.session_prompt("s".into(), None, Prompt::new("and this"), None).await.unwrap();
    running.edited(at(QUERIED)).await;

    event(&running.live, running.run, ended(TurnOutcome::Success)).await;
    assert_eq!(running.told(), ["prompt"]);
    running.taken().await;
    assert_eq!(running.told(), ["prompt"]);
    event(&running.live, running.run, ended(TurnOutcome::Success)).await;

    assert_eq!(running.told(), ["prompt", "reload Linear"]);
}

#[tokio::test(start_paused = true)]
async fn a_run_that_ends_with_something_due_leaves_nothing_to_ask_the_next() {
    let running = connected().await;
    running.turn(AgentRunState::Running).await;
    running.edited(at(QUERIED)).await;

    event(&running.live, running.run, exited()).await;
    running.live.ensure_agent().await.unwrap();
    let next = current_run(&running.live);
    says(&running.live, next, ServerState::Connected).await;

    assert_eq!(running.told(), Vec::<String>::new());
}

/// The same one asked for an edit, whatever the run said of the server as it was, and never for renewing it.
#[tokio::test(start_paused = true)]
async fn a_sign_in_is_asked_for_once_the_turn_ends_too_whether_or_not_it_carries_an_edit_and_a_renewal_never_is() {
    for (state, url, after) in [
        (ServerState::Failed, URL, "Linear"),
        (ServerState::NeedsSignIn, URL, "Linear"),
        (ServerState::Failed, ELSEWHERE, "Linear"),
        (ServerState::Connected, QUERIED, "reload Linear"),
        (ServerState::Connected, ELSEWHERE, "reload Linear"),
    ] {
        let running = Running::claiming_with(
            claims_reloading(),
            || Ok(WorkerResponse::Ok),
            |servers| {
                signed_in(servers, "t", "Linear");
            },
        );
        let running = running.await;
        running.said(state).await;
        running.turn(AgentRunState::Running).await;

        renewed(tool_servers_of(&running.hub));
        settled(&running.live).await;
        assert!(!running.waits());
        if url == URL {
            again(tool_servers_of(&running.hub), "t").unwrap();
        } else {
            edited_by_signing_in(tool_servers_of(&running.hub), "t", url);
        }
        settled(&running.live).await;
        assert!(running.waits(), "{state:?} {url}");
        assert_eq!(running.told(), Vec::<String>::new(), "{state:?} {url}");
        running.turn(AgentRunState::Idle).await;

        assert_eq!(running.told(), [after], "{state:?} {url}");
    }
}

#[tokio::test(start_paused = true)]
async fn a_reload_the_person_presses_is_also_what_an_edit_before_it_is_due() {
    let running = connected().await;
    running.turn(AgentRunState::Running).await;
    running.edited(at(QUERIED)).await;

    assert_eq!(running.reload("Linear").await, Ok(()));
    running.connects().await;
    running.turn(AgentRunState::Idle).await;

    assert_eq!(running.told(), ["reload Linear"]);
}

/// The first press was asked before its worker had the edited server. The second asks nothing, so neither counts.
#[tokio::test(start_paused = true)]
async fn a_second_press_while_the_first_is_under_way_isnt_what_an_edit_between_them_is_due() {
    let running = connected().await;
    running.turn(AgentRunState::Running).await;

    assert_eq!(running.reload("Linear").await, Ok(()));
    running.edited(at(QUERIED)).await;
    assert_eq!(running.reload("Linear").await, Ok(()));
    running.connects().await;
    assert_eq!(running.told(), ["reload Linear"]);
    running.turn(AgentRunState::Idle).await;

    assert_eq!(running.told(), ["reload Linear", "reload Linear"]);
}

/// It says how it is again on the next link, which has the server as it is, and was told nothing as it was saved.
#[tokio::test(start_paused = true)]
async fn an_edit_saved_while_the_workers_link_is_down_is_asked_for_once_its_back_and_a_link_thats_back_alone_isnt() {
    for (asked, told) in [(Some(at(QUERIED)), vec!["reload Linear"]), (Some(keyed(URL)), vec![]), (None, vec![])] {
        let running = connected().await;
        running.worker.link.close().await;
        if let Some(asked) = asked {
            edited(&running.hub, asked);
        }
        let worker = Worker::running(&running.hub, claims_reloading(), running.run).await;
        running.live.ensure_agent().await.unwrap();

        running.said(ServerState::Connected).await;

        assert_eq!(worker.told().into_iter().filter(|told| told != "set").collect::<Vec<_>>(), told);
    }
}
