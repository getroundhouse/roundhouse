//! Closing a chat withdraws what was asked of its agent before, and stops the run it had. Neither reaches what's asked
//! of the chat once it's opened again, however long the worker takes over a file or the stop.

use std::sync::Arc;

use parking_lot::Mutex;
use protocol::attachment::{AttachmentBytes, MediaType};
use protocol::capability::Control;
use protocol::client::{ApiError, HubNotice};
use protocol::event::{EventBody, ExitReason};
use protocol::model::{AttachmentId, RunId, Seq, SessionId, Workspace};
use protocol::prompt::Prompt;
use protocol::worker::{AttachmentWritten, WorkerRequest, WorkerResponse};
use tokio::sync::oneshot;
use tokio::time::timeout;

use crate::attachment_files::FileFor;
use crate::hub::Hub;
use crate::hub::carrying_on::Cause;
use crate::hub::stand_in_workers::{
    Asked, TIMEOUT, a_chat, a_turn, answering_first_in_time, hub_with_stand_in_workers,
};
use crate::hub::tests::flushed;
use crate::session::Item;
use crate::store::AddedBy;
use crate::worker_link::Answer;

pub(super) type Answered = Result<WorkerResponse, ApiError>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum ToAgent {
    Start,
    Stop,
    Prompt(Seq),
}

/// What `chat`'s worker was asked of its agent, in the order it was.
pub(super) fn to_agent(asked: &Asked, chat: &SessionId) -> Vec<ToAgent> {
    asked.requests(|request| {
        if let WorkerRequest::AgentStart(spec) = request {
            return (spec.session_id == *chat).then_some(ToAgent::Start);
        }
        if let WorkerRequest::AgentStop(stop) = request {
            return (stop.session_id == *chat).then_some(ToAgent::Stop);
        }
        let WorkerRequest::AgentControl(asked) = request else { return None };
        let Control::Prompt { seq, .. } = asked.control else { return None };
        (asked.session_id == *chat).then_some(ToAgent::Prompt(seq))
    })
}

/// The prompts the chat's log says never reached an agent, once for each time it says so.
pub(super) fn dropped(hub: &Hub, chat: &SessionId) -> Vec<Seq> {
    let events = hub.store.read_events(chat, Seq::FIRST, 1000, u64::MAX, false).unwrap();
    let dropped = events.into_iter().filter_map(|event| {
        let EventBody::PromptDropped { prompt } = event.body else { return None };
        Some(prompt)
    });
    dropped.collect()
}

pub(super) fn is_open(hub: &Hub, chat: &SessionId) -> bool {
    hub.store.get_session(chat).unwrap().session.is_open()
}

/// Has the worker take its time over the first request `slow` picks, answering the rest meanwhile. Sending on what's
/// returned lets it answer.
pub(super) fn a_worker_slow_to_answer(
    hub: &Hub,
    asked: &Arc<Asked>,
    workspace: &Workspace,
    slow: fn(&WorkerRequest) -> bool,
) -> oneshot::Sender<Answered> {
    let (answer, answered) = oneshot::channel();
    let answered = Mutex::new(Some(answered));
    answering_first_in_time(hub, &workspace.id, asked, move |request| {
        if !slow(request) {
            return None;
        }
        answered.lock().take().map(Answer::Later)
    });
    answer
}

pub(super) fn is_a_write(request: &WorkerRequest) -> bool {
    matches!(request, WorkerRequest::AttachmentWrite(_))
}

pub(super) fn is_a_stop(request: &WorkerRequest) -> bool {
    matches!(request, WorkerRequest::AgentStop(_))
}

pub(super) async fn a_picture(hub: &Hub, chat: &SessionId) -> AttachmentId {
    let mut png = b"\x89PNG\r\n\x1a\n".to_vec();
    png.resize(64, 7);
    let (kept_for, data) = (FileFor::Session(chat.clone()), AttachmentBytes::new(png));
    hub.file_add(kept_for, "a1".into(), "shot.png".into(), MediaType::Png, data, AddedBy::Client).await.unwrap().id
}

pub(super) fn written(workspace: &Workspace) -> WorkerResponse {
    let path = format!("{}/.context/attachments/shot.png", workspace.path.as_deref().unwrap());
    WorkerResponse::AttachmentWritten(AttachmentWritten { path })
}

/// The agent of `run` says it has gone, as one asked to stop does.
pub(super) async fn the_agent_went(hub: &Arc<Hub>, chat: &SessionId, run: RunId) {
    let exited =
        EventBody::AgentExited { reason: ExitReason::Requested, code: None, signal: Some(15), stderr_tail: vec![] };
    hub.route(
        chat,
        Item::Event { run, body: Box::new(exited), raw: None, attachments: Vec::new(), seq: None, timing: None },
    )
    .await;
    flushed(&hub.live_session(chat).await.unwrap()).await;
}

pub(super) fn closing(hub: &Arc<Hub>, chat: &SessionId) -> tokio::task::JoinHandle<Result<(), ApiError>> {
    let (hub, id) = (hub.clone(), chat.clone());
    tokio::spawn(async move { hub.session_close(id).await.map(drop) })
}

/// Opens the chat again and sends a prompt in it, neither of which waits for a worker, and returns where the prompt
/// was recorded.
pub(super) async fn opened_again_and_asked(hub: &Arc<Hub>, chat: &SessionId) -> Seq {
    let opening = hub.session_reopen(chat.clone());
    let opened = timeout(TIMEOUT, opening).await.expect("opening it again waited for the worker").unwrap();
    assert!(opened.is_open());
    let reading = hub.session_read(chat.clone(), Seq::FIRST, 10, None, false);
    timeout(TIMEOUT, reading).await.expect("reading it waited for the worker").unwrap();
    let asking = hub.session_prompt(chat.clone(), None, Prompt::new("and this"), None);
    timeout(TIMEOUT, asking).await.expect("a prompt in it waited for the worker").unwrap().0
}

/// The chat's first prompt carries a picture, which the hub has the worker write into the worktree before it starts
/// the agent. The chat is closed while the worker is still writing it, and in one case opened again and sent another
/// prompt before the worker has.
#[tokio::test]
async fn a_prompt_on_its_way_as_its_chat_closes_reaches_no_agent_though_the_chat_is_opened_again() {
    for opened_again in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        let (workspace, chat) = a_chat(&hub).await;
        let shot = a_picture(&hub, &chat.id).await;
        let write = a_worker_slow_to_answer(&hub, &asked, &workspace, is_a_write);
        let carrying = Prompt::carrying("look", vec![shot]);
        let (first, _) = hub.session_prompt(chat.id.clone(), None, carrying, None).await.unwrap();
        let writes = || asked.requests(|request| is_a_write(request).then_some(())).len();
        waiting::task::until(TIMEOUT, "the prompt's file to be on its way", || writes() == 1).await;

        let closing = closing(&hub, &chat.id);
        waiting::task::until(TIMEOUT, "the chat to be closed", || !is_open(&hub, &chat.id)).await;
        let later = if opened_again { Some(opened_again_and_asked(&hub, &chat.id).await) } else { None };
        write.send(Ok(written(&workspace))).unwrap();
        timeout(TIMEOUT, closing).await.expect("closing ended").unwrap().unwrap();
        let live = hub.live_session(&chat.id).await.unwrap();
        timeout(TIMEOUT, live.delivered()).await.expect("what the agent was to be handed was carried out");

        let mut expected = vec![ToAgent::Stop];
        expected.extend(later.into_iter().flat_map(|later| [ToAgent::Start, ToAgent::Prompt(later)]));
        assert_eq!(to_agent(&asked, &chat.id), expected, "opened again: {opened_again}");
        assert_eq!(dropped(&hub, &chat.id), [first], "opened again: {opened_again}");
        assert_eq!(is_open(&hub, &chat.id), opened_again);
    }
}

/// The chat has an agent already, which the prompt would be handed to as soon as its picture is written. The chat is
/// closed and opened again while the worker is still writing it.
#[tokio::test]
async fn a_prompt_on_its_way_as_its_chat_closes_isnt_handed_to_the_agent_the_chat_had() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    let run = a_turn(&hub, &asked, &chat.id, Prompt::new("first"), None).await.run;
    let shot = a_picture(&hub, &chat.id).await;
    let write = a_worker_slow_to_answer(&hub, &asked, &workspace, is_a_write);
    let carrying = Prompt::carrying("look", vec![shot]);
    let (on_its_way, _) = hub.session_prompt(chat.id.clone(), None, carrying, None).await.unwrap();
    let writes = || asked.requests(|request| is_a_write(request).then_some(())).len();
    waiting::task::until(TIMEOUT, "the prompt's file to be on its way", || writes() == 1).await;

    let closing = closing(&hub, &chat.id);
    waiting::task::until(TIMEOUT, "the chat to be closed", || !is_open(&hub, &chat.id)).await;
    let later = opened_again_and_asked(&hub, &chat.id).await;
    write.send(Ok(written(&workspace))).unwrap();
    let stopped = || to_agent(&asked, &chat.id).contains(&ToAgent::Stop);
    waiting::task::until(TIMEOUT, "the agent to be stopped", stopped).await;
    the_agent_went(&hub, &chat.id, run).await;
    let given = || asked.prompts_given(&chat.id).contains(&later);
    waiting::task::until(TIMEOUT, "the next agent to be given the prompt", given).await;
    timeout(TIMEOUT, closing).await.expect("closing ended").unwrap().unwrap();

    let before = [ToAgent::Start, ToAgent::Prompt(Seq::new(1)), ToAgent::Stop];
    let then = [ToAgent::Start, ToAgent::Prompt(later)];
    assert_eq!(to_agent(&asked, &chat.id), [before.as_slice(), &then].concat());
    assert_eq!(dropped(&hub, &chat.id), [on_its_way]);
    assert!(is_open(&hub, &chat.id));
}

/// When the chat is opened again, of what tells a client it was closed.
#[derive(Clone, Copy, Debug)]
enum OpenedAgain {
    /// As the worker is asked to stop the agent, which is after the hub has recorded the chat closed.
    AsItsAgentIsStopped,
    /// As the feed says the chat is closed, which a client shows it by.
    AsTheFeedSaysItClosed,
}

/// The agent takes its time to stop, as one does that's given three seconds before it's killed. The prompt sent once
/// the chat is open again is the next agent's, which starts only once the worker says the last has gone, since until
/// then the worker would take the start for the agent it's stopping.
#[tokio::test]
async fn a_chat_opened_again_as_its_agent_stops_starts_another_once_the_last_has_gone() {
    for opened_again in [OpenedAgain::AsItsAgentIsStopped, OpenedAgain::AsTheFeedSaysItClosed] {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        let (workspace, chat) = a_chat(&hub).await;
        let run = a_turn(&hub, &asked, &chat.id, Prompt::new("first"), None).await.run;
        let stop = a_worker_slow_to_answer(&hub, &asked, &workspace, is_a_stop);
        let mut feed = hub.subscribe_feed();
        let stopping = [ToAgent::Start, ToAgent::Prompt(Seq::new(1)), ToAgent::Stop];

        let closing = closing(&hub, &chat.id);
        match opened_again {
            OpenedAgain::AsItsAgentIsStopped => {
                waiting::task::until(TIMEOUT, "the agent to be stopped", || to_agent(&asked, &chat.id) == stopping)
                    .await;
            }
            OpenedAgain::AsTheFeedSaysItClosed => loop {
                let told = timeout(TIMEOUT, feed.recv()).await.expect("the feed said the chat closed").unwrap();
                if matches!(&*told, HubNotice::Session(told) if told.id == chat.id && !told.is_open()) {
                    break;
                }
            },
        }
        let later = opened_again_and_asked(&hub, &chat.id).await;
        waiting::task::wait("the worker to be asked to stop the previous agent", || {
            to_agent(&asked, &chat.id).len() >= stopping.len()
        })
        .await;
        assert_eq!(to_agent(&asked, &chat.id), stopping, "{opened_again:?}: started while stop was held");
        stop.send(Ok(WorkerResponse::Ok)).unwrap();
        waiting::task::for_signal("closing ended", closing).await.unwrap().unwrap();
        let live = hub.live_session(&chat.id).await.unwrap();
        waiting::task::wait("delivery to wait for previous exit or start early", || {
            live.waiting_for_exit() || to_agent(&asked, &chat.id).len() > stopping.len()
        })
        .await;
        let before_it_had_gone = to_agent(&asked, &chat.id).len() > stopping.len();
        the_agent_went(&hub, &chat.id, run).await;
        let given = || asked.prompts_given(&chat.id).contains(&later);
        waiting::task::wait("the next agent to be given the prompt", given).await;

        assert!(!before_it_had_gone, "{opened_again:?}: {:?}", to_agent(&asked, &chat.id));
        let then = [ToAgent::Start, ToAgent::Prompt(later)];
        assert_eq!(to_agent(&asked, &chat.id), [stopping.as_slice(), &then].concat(), "{opened_again:?}");
        assert_eq!(dropped(&hub, &chat.id), [], "{opened_again:?}");
        assert!(is_open(&hub, &chat.id));
    }
}

/// The stop is kept while the worker can't be reached, and goes to the agent the chat had as it closed once it can
/// be, ahead of the agent started for what was sent since the chat was opened again.
#[tokio::test]
async fn a_stop_kept_for_an_unreachable_worker_goes_ahead_of_the_agent_of_the_chat_opened_again() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    let run = a_turn(&hub, &asked, &chat.id, Prompt::new("first"), None).await.run;
    let link = hub.workers.lock().remove(&workspace.id).unwrap();
    let instance = hub.store.get_workspace(&workspace.id).unwrap().instance_id;
    hub.disconnected.mark(&workspace.id, &instance, Cause::ConnectionDropped, true, None);

    hub.session_close(chat.id.clone()).await.unwrap();
    let later = opened_again_and_asked(&hub, &chat.id).await;
    let unreachable = to_agent(&asked, &chat.id);
    hub.workers.lock().insert(workspace.id.clone(), link);
    hub.disconnected.clear(&workspace.id);
    let stopped = || to_agent(&asked, &chat.id).contains(&ToAgent::Stop);
    waiting::task::until(TIMEOUT, "the kept stop", stopped).await;
    the_agent_went(&hub, &chat.id, run).await;
    let given = || asked.prompts_given(&chat.id).contains(&later);
    waiting::task::until(TIMEOUT, "the next agent to be given the prompt", given).await;

    let before = [ToAgent::Start, ToAgent::Prompt(Seq::new(1))];
    assert_eq!(unreachable, before, "nothing is sent while the worker can't be reached");
    let then = [ToAgent::Stop, ToAgent::Start, ToAgent::Prompt(later)];
    assert_eq!(to_agent(&asked, &chat.id), [before.as_slice(), &then].concat());
    assert_eq!(dropped(&hub, &chat.id), []);
    assert!(is_open(&hub, &chat.id));
}
