//! What a chat's agent says last, its exit among it, as the chat closes. A prompt the hub kept for the end of the
//! agent's turn is withdrawn with the close. An exit that isn't recorded in time, of an agent its worker said it
//! stopped, costs the worker nothing and the chat what's sent meanwhile, which fails saying why and can be sent again
//! once the agent has gone.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use protocol::capability::Control;
use protocol::capability::conversation::Start;
use protocol::capability::settings::Settings;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::{AgentRunState, EventBody, ExitReason, NoticeLevel, TurnOutcome};
use protocol::fixtures::turn_ended;
use protocol::model::{AgentKind, RunId, Seq, SessionId, SessionStatus, Workspace};
use protocol::prompt::Prompt;
use protocol::worker::{WorkerRequest, WorkerResponse};
use tokio::time::{Instant, timeout};

use super::closing::{ToAgent, dropped, opened_again_and_asked, the_agent_went, to_agent};
use crate::hub::Hub;
use crate::hub::stand_in_workers::{
    Asked, TIMEOUT, a_chat, a_turn, answering_first, hub_with_stand_in_workers, opened, the_agent_says,
};
use crate::hub::tests::flushed;
use crate::session::{Item, LiveSession, STOPPED_WITHIN};
use crate::worker_link::WorkerLink;

fn untaken(hub: &Hub, chat: &SessionId) -> Vec<Seq> {
    let all = hub.store.untaken_prompts().unwrap();
    all.into_iter().find(|(of, _)| of == chat).map_or_default(|(_, untaken)| untaken)
}

fn exits(hub: &Hub, chat: &SessionId) -> Vec<(Option<RunId>, ExitReason)> {
    let events = hub.store.read_events(chat, Seq::FIRST, 1000, u64::MAX, false).unwrap();
    let exits = events.into_iter().filter_map(|event| {
        let EventBody::AgentExited { reason, .. } = event.body else { return None };
        Some((event.run, reason))
    });
    exits.collect()
}

/// The chat's agent is on a turn and takes no prompt while it runs, as one that can't be steered, so the hub keeps
/// the chat's next prompt for the turn's end. Returns the agent's run and that prompt.
async fn an_agent_whose_next_prompt_waits_for_its_turns_end(
    hub: &Arc<Hub>,
    asked: &Arc<Asked>,
    workspace: &Workspace,
    chat: &SessionId,
) -> (RunId, Seq) {
    let (first, _) = hub.session_prompt(chat.clone(), None, Prompt::new("first"), None).await.unwrap();
    waiting::task::until(TIMEOUT, "the agent to be given the prompt", || asked.prompts_given(chat).contains(&first))
        .await;
    let spec = asked.launches(chat).pop().unwrap();
    the_agent_says(hub, asked, chat, [opened(&spec.start), EventBody::PromptTaken { prompt: first }]).await;
    let refuses = AtomicBool::new(true);
    answering_first(hub, &workspace.id, asked, move |request| {
        let WorkerRequest::AgentControl(control) = request else { return None };
        let Control::Prompt { .. } = control.control else { return None };
        refuses.swap(false, Ordering::SeqCst).then_some(Ok(WorkerResponse::AfterTheTurn))
    });
    let (kept, _) = hub.session_prompt(chat.clone(), None, Prompt::new("after this"), None).await.unwrap();
    waiting::task::until(TIMEOUT, "the agent to refuse the next", || asked.prompts_given(chat).contains(&kept)).await;
    let live = hub.live_session(chat).await.unwrap();
    timeout(TIMEOUT, live.delivered()).await.expect("the prompt was kept");
    (spec.run, kept)
}

/// When the stopped agent's exit is recorded, of a chat opened again and sent a prompt.
#[derive(Clone, Copy, Debug)]
enum Exits {
    BeforeTheNextPrompt,
    /// A second after it, as when the agent takes its time to stop.
    AfterTheNextPrompt,
}

/// Without that, the prompt sent once the chat is open again is kept behind the one from before, and the agent's exit,
/// which ends the turn and holds the queue, has both recorded dropped.
#[tokio::test(start_paused = true)]
#[expect(
    clippy::disallowed_methods,
    reason = "tokio's clock is paused, so sleeping moves it to when an agent that takes its time has stopped"
)]
async fn a_prompt_kept_for_the_turns_end_as_its_chat_closes_is_withdrawn_and_the_next_isnt_kept_behind_it() {
    for exits_when in [Exits::BeforeTheNextPrompt, Exits::AfterTheNextPrompt] {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        let (workspace, chat) = a_chat(&hub).await;
        let (run, kept) = an_agent_whose_next_prompt_waits_for_its_turns_end(&hub, &asked, &workspace, &chat.id).await;
        let live = hub.live_session(&chat.id).await.unwrap();

        hub.session_close(chat.id.clone()).await.unwrap();
        if matches!(exits_when, Exits::BeforeTheNextPrompt) {
            the_agent_went(&hub, &chat.id, run).await;
        }
        let later = opened_again_and_asked(&hub, &chat.id).await;
        if matches!(exits_when, Exits::AfterTheNextPrompt) {
            tokio::time::sleep(Duration::from_secs(1)).await;
            the_agent_went(&hub, &chat.id, run).await;
        }
        let given = || asked.launches(&chat.id).len() == 2 && asked.prompts_given(&chat.id).last() == Some(&later);
        let was_given = waiting::task::up_to(TIMEOUT, given).await;
        let were_dropped = dropped(&hub, &chat.id);
        assert!(
            was_given,
            "{exits_when:?}: the next prompt reached no agent, and these were dropped: {were_dropped:?}"
        );
        let next = asked.launches(&chat.id).pop().unwrap();
        the_agent_says(&hub, &asked, &chat.id, [opened(&next.start), EventBody::PromptTaken { prompt: later }]).await;
        let ended = [turn_ended(TurnOutcome::Success), EventBody::AgentState { state: AgentRunState::Idle }];
        the_agent_says(&hub, &asked, &chat.id, ended).await;
        timeout(TIMEOUT, live.delivered()).await.expect("nothing more to hand on");

        assert_eq!(asked.prompts_given(&chat.id).iter().filter(|given| **given == kept).count(), 1, "{exits_when:?}");
        assert_eq!(dropped(&hub, &chat.id), [kept], "{exits_when:?}");
        assert_eq!(untaken(&hub, &chat.id), [], "{exits_when:?}");
        assert_eq!(exits(&hub, &chat.id), [(Some(run), ExitReason::Requested)], "{exits_when:?}");
        assert_eq!(live.status(), SessionStatus::Idle, "{exits_when:?}");
    }
}

fn events(hub: &Hub, chat: &SessionId) -> Vec<EventBody> {
    let events = hub.store.read_events(chat, Seq::FIRST, 1000, u64::MAX, false).unwrap();
    events.into_iter().map(|event| event.body).collect()
}

/// What the chat says went wrong, in order.
fn errors(hub: &Hub, chat: &SessionId) -> Vec<String> {
    let errors = events(hub, chat).into_iter().filter_map(|body| {
        let EventBody::Notice { level: NoticeLevel::Error, message, .. } = body else { return None };
        Some(message)
    });
    errors.collect()
}

/// The agent `run` of the chat says each of `said`, as what a worker sends late of an agent it stopped.
async fn the_run_says(hub: &Arc<Hub>, chat: &SessionId, run: RunId, said: impl IntoIterator<Item = EventBody>) {
    for body in said {
        hub.route(
            chat,
            Item::Event { run, body: Box::new(body), raw: None, attachments: Vec::new(), seq: None, timing: None },
        )
        .await;
    }
    flushed(&hub.live_session(chat).await.unwrap()).await;
}

fn exited() -> EventBody {
    EventBody::AgentExited { reason: ExitReason::Requested, code: None, signal: Some(15), stderr_tail: vec![] }
}

async fn asks(hub: &Arc<Hub>, chat: &SessionId, text: &str) -> Result<Seq, ApiError> {
    hub.session_prompt(chat.clone(), None, Prompt::new(text), None).await.map(|(seq, _)| seq)
}

/// A chat whose agent was on a turn, with a prompt it had been handed and hadn't taken, as the chat closed. The worker
/// said it stopped the agent, and nothing the agent said last has come in the time the hub waits for it. The chat was
/// opened again and sent a prompt as soon as it closed.
struct Unheard {
    hub: Arc<Hub>,
    asked: Arc<Asked>,
    chat: SessionId,
    live: Arc<LiveSession>,
    link: Arc<WorkerLink>,
    /// The agent the chat had.
    run: RunId,
    /// What that agent was handed and hadn't taken.
    handed: Seq,
    /// What was sent as soon as the chat was open again, and waited for the agent's exit.
    waiting: Seq,
    /// Another chat in the same workspace, with a separate agent.
    beside: SessionId,
    /// How long what was sent waited before the chat said it wasn't sent.
    waited: Duration,
    /// What the worker was asked of the chat's agent, up to the stop.
    had: [ToAgent; 4],
    _dir: tempfile::TempDir,
}

async fn a_stopped_agent_whose_exit_isnt_heard() -> Unheard {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    let chat = chat.id;
    let beside =
        hub.session_create(workspace.id.clone(), AgentKind::Claude, Settings::default(), None).await.unwrap().id;
    a_turn(&hub, &asked, &beside, Prompt::new("another chat"), None).await;
    let first = asks(&hub, &chat, "first").await.unwrap();
    waiting::task::until(TIMEOUT, "the agent to be given the prompt", || asked.prompts_given(&chat).contains(&first))
        .await;
    let spec = asked.launches(&chat).pop().unwrap();
    the_agent_says(&hub, &asked, &chat, [opened(&spec.start), EventBody::PromptTaken { prompt: first }]).await;
    let handed = asks(&hub, &chat, "and then").await.unwrap();
    waiting::task::until(TIMEOUT, "the agent to be given the next", || asked.prompts_given(&chat).contains(&handed))
        .await;
    let link = hub.existing_worker(&workspace.id).unwrap();
    let live = hub.live_session(&chat).await.unwrap();
    let began = Instant::now();

    hub.session_close(chat.clone()).await.unwrap();
    let waiting = opened_again_and_asked(&hub, &chat).await;
    let failed = || dropped(&hub, &chat).contains(&waiting);
    waiting::task::until(STOPPED_WITHIN * 3, "the chat to say what waited wasn't sent", failed).await;
    let waited = began.elapsed();
    timeout(TIMEOUT, live.delivered()).await.expect("nothing more to hand on");
    let had = [ToAgent::Start, ToAgent::Prompt(first), ToAgent::Prompt(handed), ToAgent::Stop];
    Unheard { hub, asked, chat, live, link, run: spec.run, handed, waiting, beside, waited, had, _dir: dir }
}

/// The worker answered the stop, so it and the agents of its other chats are left as they are. What waited for the
/// exit is recorded as dropped, once, and the chat says why. What's sent after is refused with the same reason, and
/// recorded nowhere. Nothing is asked of a worker for the chat after the stop, and no agent takes the stopped one's
/// place. What the stopped agent had been handed stays as it was, since nothing says whether it took it. The chat can
/// be read, closed and opened yet, and a restart that would wait for the exit is refused rather than waiting.
#[tokio::test(start_paused = true)]
async fn a_stopped_agent_whose_exit_isnt_heard_fails_what_waited_for_it_and_refuses_what_is_sent_next() {
    let Unheard { hub, asked, chat, live, link, run, handed, waiting, beside, waited, had, _dir } =
        a_stopped_agent_whose_exit_isnt_heard().await;

    let recorded = events(&hub, &chat).len();
    let refused = asks(&hub, &chat, "and now").await.unwrap_err();
    let restart = timeout(TIMEOUT, hub.session_restart_agent(chat.clone(), run, true)).await;
    let asked_of_the_agent = to_agent(&asked, &chat);
    let closed_again = timeout(TIMEOUT, hub.session_close(chat.clone())).await;
    let opened_again = timeout(TIMEOUT, hub.session_reopen(chat.clone())).await;
    let read = timeout(TIMEOUT, hub.session_read(chat.clone(), Seq::FIRST, 10, None, false)).await;

    assert!(waited >= STOPPED_WITHIN && waited < STOPPED_WITHIN * 2, "{waited:?}");
    assert_eq!(dropped(&hub, &chat), [waiting]);
    assert_eq!(untaken(&hub, &chat), [handed]);
    assert_eq!(exits(&hub, &chat), []);
    assert_eq!(refused.code, ErrorCode::Conflict);
    assert_eq!(
        refused.message,
        "This chat couldn't finish stopping. Try again later, or start a new chat in this workspace."
    );
    assert_eq!(errors(&hub, &chat), [refused.message]);
    assert_eq!(events(&hub, &chat).len(), recorded, "what was refused was recorded");
    assert_eq!(asked_of_the_agent, had);
    assert_eq!(asked.launches(&chat).len(), 1);
    assert_eq!(
        restart.expect("the restart waited for the exit").map(drop).map_err(|e| e.code),
        Err(ErrorCode::Conflict)
    );
    assert!(link.is_open() && asked.workers_started() == 1, "the worker was ended for an exit that wasn't heard");
    assert!(hub.live_session(&beside).await.unwrap().agent_running());
    assert_eq!(exits(&hub, &beside), []);
    assert!(live.runs_on(link.id, run));
    assert_eq!(live.status(), SessionStatus::Running);
    closed_again.expect("closing it waited for the exit").unwrap();
    assert!(opened_again.expect("opening it waited for the exit").unwrap().is_open());
    read.expect("reading it waited for the exit").unwrap();
}

/// The agent had ended its turn as the chat closed, holding a prompt it hadn't taken, so it doesn't count as running
/// and a restart needn't be forced. The restart is refused all the same: it would start an agent in the stopped one's
/// place with that prompt unsettled, which the hub would hand the new agent the next time it took up the worker's line.
#[tokio::test(start_paused = true)]
#[expect(
    clippy::disallowed_methods,
    reason = "tokio's clock is paused, so sleeping moves it past the time the hub waits for the exit"
)]
async fn an_idle_stopped_agent_whose_exit_isnt_heard_isnt_let_go_of_by_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_workspace, chat) = a_chat(&hub).await;
    let chat = chat.id;
    let first = asks(&hub, &chat, "first").await.unwrap();
    waiting::task::until(TIMEOUT, "the agent to be given the prompt", || asked.prompts_given(&chat).contains(&first))
        .await;
    let spec = asked.launches(&chat).pop().unwrap();
    the_agent_says(&hub, &asked, &chat, [opened(&spec.start), EventBody::PromptTaken { prompt: first }]).await;
    let handed = asks(&hub, &chat, "and then").await.unwrap();
    waiting::task::until(TIMEOUT, "the agent to be given the next", || asked.prompts_given(&chat).contains(&handed))
        .await;
    let ended = [turn_ended(TurnOutcome::Success), EventBody::AgentState { state: AgentRunState::Idle }];
    the_agent_says(&hub, &asked, &chat, ended).await;
    let live = hub.live_session(&chat).await.unwrap();

    hub.session_close(chat.clone()).await.unwrap();
    tokio::time::sleep(STOPPED_WITHIN * 2).await;
    timeout(TIMEOUT, live.delivered()).await.expect("the close was carried out");
    hub.session_reopen(chat.clone()).await.unwrap();
    let at_work = live.counts_as_running();
    let restart = timeout(TIMEOUT, hub.session_restart_agent(chat.clone(), spec.run, false)).await;
    timeout(TIMEOUT, live.delivered()).await.expect("nothing more to hand on");

    assert!(!at_work);
    let restart = restart.expect("the restart waited for the exit").map(drop).map_err(|e| e.code);
    assert_eq!(restart, Err(ErrorCode::Conflict));
    let had = [ToAgent::Start, ToAgent::Prompt(first), ToAgent::Prompt(handed), ToAgent::Stop];
    assert_eq!(to_agent(&asked, &chat), had);
    assert_eq!((untaken(&hub, &chat), dropped(&hub, &chat), exits(&hub, &chat)), (vec![handed], vec![], vec![]));
}

/// What the stopped agent says of the prompt it was handed and hadn't taken, once it's heard.
#[derive(Clone, Copy, Debug)]
enum Settled {
    Dropped,
    Taken,
}

/// What the stopped agent said last comes after all, and its exit is the chat's agent's. The prompt sent again then
/// starts an agent that resumes the conversation and is given that prompt and no other: not what failed, and not what
/// the stopped agent was handed, though a worker that dials again says the new agent holds nothing.
#[tokio::test(start_paused = true)]
async fn what_failed_for_an_exit_that_wasnt_heard_can_be_sent_again_once_the_exit_is_recorded() {
    for settled in [Settled::Dropped, Settled::Taken] {
        let Unheard { hub, asked, chat, live, link, run, handed, waiting, had, _dir, .. } =
            a_stopped_agent_whose_exit_isnt_heard().await;

        let last = match settled {
            Settled::Dropped => EventBody::PromptDropped { prompt: handed },
            Settled::Taken => EventBody::PromptTaken { prompt: handed },
        };
        the_run_says(&hub, &chat, run, [last, exited()]).await;
        let again = asks(&hub, &chat, "and this").await.unwrap();
        let given = || asked.launches(&chat).len() == 2 && asked.prompts_given(&chat).last() == Some(&again);
        waiting::task::until(TIMEOUT, "the next agent to be given the prompt", given).await;
        let next = asked.launches(&chat).pop().unwrap();
        the_agent_says(&hub, &asked, &chat, [opened(&next.start), EventBody::PromptTaken { prompt: again }]).await;
        let ended = [turn_ended(TurnOutcome::Success), EventBody::AgentState { state: AgentRunState::Idle }];
        the_agent_says(&hub, &asked, &chat, ended).await;
        live.take_up_line(live.last_seq(), Some(Vec::new()), None).await;
        timeout(TIMEOUT, live.delivered()).await.expect("nothing more to hand on");

        let then = [ToAgent::Start, ToAgent::Prompt(again)];
        assert_eq!(to_agent(&asked, &chat), [had.as_slice(), &then].concat(), "{settled:?}");
        assert!(matches!(next.start, Start::Resume { .. }), "{settled:?}: {:?}", next.start);
        assert!(live.runs_on(link.id, next.run), "{settled:?}");
        let said_dropped = if matches!(settled, Settled::Dropped) { vec![waiting, handed] } else { vec![waiting] };
        assert_eq!(dropped(&hub, &chat), said_dropped, "{settled:?}");
        assert_eq!(untaken(&hub, &chat), [], "{settled:?}");
        assert_eq!(exits(&hub, &chat), [(Some(run), ExitReason::Requested)], "{settled:?}");
        assert_eq!(live.status(), SessionStatus::Idle, "{settled:?}");
        assert!(link.is_open() && asked.workers_started() == 1, "{settled:?}");
    }
}

/// How the hub learns that the stopped agent's worker has no agent for the chat.
#[derive(Clone, Copy, Debug)]
enum Gone {
    /// The worker's link ends, which tells every chat of its workspace.
    ItsLinkEnded,
    /// A worker taken up again runs no agent for the chat, as recovery finds once a connection is back.
    FoundWithNoAgent,
}

/// The exit never comes, and the worker is found to have gone, or to run no agent for the chat. That's recorded as a
/// lost worker is for any chat, what the agent hadn't taken among it, and the prompt sent again then starts an agent
/// that is given it and no other.
#[tokio::test(start_paused = true)]
async fn what_failed_for_an_exit_that_wasnt_heard_can_be_sent_again_once_its_worker_has_gone() {
    for gone in [Gone::ItsLinkEnded, Gone::FoundWithNoAgent] {
        let Unheard { hub, asked, chat, live, link, run, handed, waiting, had, _dir, .. } =
            a_stopped_agent_whose_exit_isnt_heard().await;

        match gone {
            Gone::ItsLinkEnded => link.kill(),
            Gone::FoundWithNoAgent => live.interrupted_with_no_agent(false, ExitReason::WorkerLost).await,
        }
        waiting::task::until(TIMEOUT, "the chat to hear its agent went", || !exits(&hub, &chat).is_empty()).await;
        let again = asks(&hub, &chat, "and this").await.unwrap();
        let given = || asked.launches(&chat).len() == 2 && asked.prompts_given(&chat).last() == Some(&again);
        waiting::task::until(TIMEOUT, "the next agent to be given the prompt", given).await;
        let next = asked.launches(&chat).pop().unwrap();
        the_agent_says(&hub, &asked, &chat, [opened(&next.start), EventBody::PromptTaken { prompt: again }]).await;
        let ended = [turn_ended(TurnOutcome::Success), EventBody::AgentState { state: AgentRunState::Idle }];
        the_agent_says(&hub, &asked, &chat, ended).await;
        live.take_up_line(live.last_seq(), Some(Vec::new()), None).await;
        timeout(TIMEOUT, live.delivered()).await.expect("nothing more to hand on");

        let then = [ToAgent::Start, ToAgent::Prompt(again)];
        assert_eq!(to_agent(&asked, &chat), [had.as_slice(), &then].concat(), "{gone:?}");
        assert_eq!(dropped(&hub, &chat), [waiting, handed], "{gone:?}");
        assert_eq!(untaken(&hub, &chat), [], "{gone:?}");
        let by = if matches!(gone, Gone::ItsLinkEnded) { Some(run) } else { None };
        assert_eq!(exits(&hub, &chat), [(by, ExitReason::WorkerLost)], "{gone:?}");
        assert_eq!(live.status(), SessionStatus::Idle, "{gone:?}");
        assert_eq!(asked.workers_started(), if matches!(gone, Gone::ItsLinkEnded) { 2 } else { 1 }, "{gone:?}");
    }
}
