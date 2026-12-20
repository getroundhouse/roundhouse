use std::sync::Arc;
use std::time::Duration;

use parking_lot::Mutex;
use protocol::client::{ApiError, ErrorCode, HubNotice};
use protocol::event::EventBody;
use protocol::model::{Seq, SessionId, SetupStatus, Workspace};
use protocol::prompt::Prompt;
use protocol::worker::{SetupDone, WorkerRequest, WorkerResponse};
use tokio::sync::oneshot;

use crate::hub::Hub;
use crate::hub::setup::SetupGate;
use crate::hub::stand_in_workers::{
    Asked, TIMEOUT, a_chat, a_turn, answering_first, answering_first_in_time, hub_with_stand_in_workers,
};
use crate::worker_link::Answer;

/// How long a test gives the hub to launch an agent it mustn't yet, which with a stand-in for the worker it would do
/// in a few milliseconds.
const NOT_LAUNCHED_WITHIN: Duration = Duration::from_millis(300);

/// Holds the next `SetupWorkspace` call until the caller resolves the returned sender, without blocking later calls
/// (such as `TitleFor`) on the same stand-in worker.
async fn setup_held(
    hub: &Arc<Hub>,
    asked: &Arc<Asked>,
    workspace: &Workspace,
) -> oneshot::Sender<Result<WorkerResponse, ApiError>> {
    waiting::task::until(TIMEOUT, "the first setup to finish", || hub.setup_gates.lock().is_empty()).await;
    let (end, ended) = oneshot::channel();
    let ended = Mutex::new(Some(ended));
    answering_first_in_time(hub, &workspace.id, asked, move |request| {
        let WorkerRequest::SetupWorkspace(_) = request else { return None };
        Some(Answer::Later(ended.lock().take()?))
    });
    hub.workspace_rerun_setup(workspace.id.clone()).await.unwrap();
    let setups = || asked.requests(|request| matches!(request, WorkerRequest::SetupWorkspace(_)).then_some(())).len();
    waiting::task::until(TIMEOUT, "the stand-in to take the setup", || setups() == 2).await;
    answering_first(hub, &workspace.id, asked, |_| None);
    end
}

fn log(hub: &Hub, chat: &SessionId) -> Vec<EventBody> {
    let events = hub.store.read_events(chat, Seq::FIRST, 1000, u64::MAX, false).unwrap();
    events.into_iter().map(|event| event.body).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_prompt_sent_during_setup_is_recorded_at_once_and_given_once_setup_has_finished() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    let end = setup_held(&hub, &asked, &workspace).await;

    let prompting = hub.session_prompt(chat.id.clone(), None, Prompt::new("go"), None);
    let (seq, _) = tokio::time::timeout(TIMEOUT, prompting).await.expect("the prompt waited for setup").unwrap();
    let recorded = log(&hub, &chat.id);
    let launched = waiting::task::up_to(NOT_LAUNCHED_WITHIN, || !asked.launches(&chat.id).is_empty()).await;
    let setup_meanwhile = hub.store.get_workspace(&workspace.id).unwrap().setup;
    end.send(Ok(WorkerResponse::SetupDone(SetupDone { code: Some(0) }))).unwrap();
    let given = || asked.prompts_given(&chat.id).contains(&seq);
    waiting::task::until(TIMEOUT, "the prompt to be given once setup had finished", given).await;

    assert_eq!(seq, Seq::new(1));
    assert!(matches!(recorded.as_slice(), [EventBody::UserPrompt { .. }]), "recorded at once: {recorded:?}");
    assert_eq!(setup_meanwhile, SetupStatus::Running);
    assert!(!launched, "an agent was launched before setup had finished");
}

/// The app won't replace a hub that says this, since restarting would cut the script off.
#[tokio::test(flavor = "multi_thread")]
async fn a_hub_reports_a_setup_for_as_long_as_it_runs() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, _) = a_chat(&hub).await;
    let end = setup_held(&hub, &asked, &workspace).await;

    let running = hub.status().running_setups;
    end.send(Ok(WorkerResponse::SetupDone(SetupDone { code: Some(0) }))).unwrap();

    assert_eq!(running, 1, "reported while it runs");
    waiting::task::until(TIMEOUT, "the hub to stop reporting it", || hub.status().running_setups == 0).await;
}

/// Nothing is asked of a worker for the prompt, but its title, which every first prompt asks for.
#[tokio::test(flavor = "multi_thread")]
async fn closing_a_chat_with_a_prompt_waiting_on_setup_never_starts_its_agent() {
    let mut failed = Vec::new();
    for worker_went in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_stand_in_workers(dir.path());
        let (workspace, chat) = a_chat(&hub).await;
        let end = setup_held(&hub, &asked, &workspace).await;
        let kept_for = crate::attachment_files::FileFor::Session(chat.id.clone());
        let data = protocol::attachment::AttachmentBytes::new(b"error at line 42".to_vec());
        let text = protocol::attachment::MediaType::Text;
        let added = hub.file_add(kept_for, "a1".into(), "build.log".into(), text, data, crate::store::AddedBy::Client);
        let file = added.await.unwrap();
        let prompt = Prompt::carrying("go", vec![file.id]);
        let (seq, _) = hub.session_prompt(chat.id.clone(), None, prompt, None).await.unwrap();
        // A chat's first prompt has the hub ask the workspace's worker for a title, on another task, which starts
        // a worker if the workspace has none, as it would for any title, so it's asked before the worker goes.
        let titled =
            || !asked.requests(|request| matches!(request, WorkerRequest::TitleFor(_)).then_some(())).is_empty();
        waiting::task::until(TIMEOUT, "the title to be asked for", titled).await;

        tokio::time::timeout(TIMEOUT, hub.session_close(chat.id.clone())).await.expect("closing waited").unwrap();
        let starts_before = asked.workers_started();
        if worker_went {
            hub.workers.lock().remove(&workspace.id);
        }
        end.send(Ok(WorkerResponse::SetupDone(SetupDone { code: Some(0) }))).unwrap();

        let dropped = || log(&hub, &chat.id).contains(&EventBody::PromptDropped { prompt: seq });
        let launched = || !asked.launches(&chat.id).is_empty();
        waiting::task::until(TIMEOUT, "the prompt to be dropped, or given", || dropped() || launched()).await;
        let written = asked.requests(|request| matches!(request, WorkerRequest::AttachmentWrite(_)).then_some(()));
        let too_late = hub.session_prompt(chat.id.clone(), None, Prompt::new("too late"), None).await;
        let case = if worker_went { "with its worker gone" } else { "with its worker there" };
        let wrong = [
            (launched(), "an agent was launched for a closed chat"),
            (!dropped(), "the prompt wasn't dropped"),
            (!written.is_empty(), "the file a closed chat's prompt carried was put in its worktree"),
            (asked.workers_started() > starts_before, "a worker was started for a closed chat's prompt"),
            (too_late.map_err(|e| e.code).err() != Some(ErrorCode::Conflict), "a later prompt was taken"),
        ];
        failed.extend(wrong.into_iter().filter(|(wrong, _)| *wrong).map(|(_, what)| format!("{case}: {what}")));
    }
    assert!(failed.is_empty(), "{failed:#?}");
}

/// Closing the chat withdrew the prompt, which is still waiting on setup as the chat is opened again.
#[tokio::test(flavor = "multi_thread")]
async fn a_prompt_waiting_on_setup_as_its_chat_closes_stays_withdrawn_once_the_chat_is_opened_again() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    let end = setup_held(&hub, &asked, &workspace).await;
    let (first, _) = hub.session_prompt(chat.id.clone(), None, Prompt::new("go"), None).await.unwrap();

    tokio::time::timeout(TIMEOUT, hub.session_close(chat.id.clone())).await.expect("closing waited").unwrap();
    hub.session_reopen(chat.id.clone()).await.unwrap();
    let (later, _) = hub.session_prompt(chat.id.clone(), None, Prompt::new("and this"), None).await.unwrap();
    end.send(Ok(WorkerResponse::SetupDone(SetupDone { code: Some(0) }))).unwrap();
    let given = || asked.prompts_given(&chat.id).contains(&later);
    waiting::task::until(TIMEOUT, "the prompt sent since to be given", given).await;

    assert_eq!(asked.prompts_given(&chat.id), [later]);
    let dropped = |body: &&EventBody| matches!(body, EventBody::PromptDropped { .. });
    assert_eq!(
        log(&hub, &chat.id).iter().filter(dropped).collect::<Vec<_>>(),
        [&EventBody::PromptDropped { prompt: first }]
    );
    assert_eq!(asked.launches(&chat.id).len(), 1);
}

#[tokio::test]
async fn a_failed_setup_is_recorded_with_its_code_and_a_chat_is_warned_once() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, chat) = a_chat(&hub).await;
    waiting::task::until(TIMEOUT, "the first setup to finish", || hub.setup_gates.lock().is_empty()).await;
    answering_first(&hub, &workspace.id, &asked, |request| {
        let WorkerRequest::SetupWorkspace(_) = request else { return None };
        Some(Ok(WorkerResponse::SetupDone(SetupDone { code: Some(7) })))
    });

    hub.workspace_rerun_setup(workspace.id.clone()).await.unwrap();
    waiting::task::until(TIMEOUT, "setup to fail", || hub.setup_gates.lock().is_empty()).await;
    a_turn(&hub, &asked, &chat.id, Prompt::new("one"), None).await;
    a_turn(&hub, &asked, &chat.id, Prompt::new("two"), None).await;

    assert_eq!(hub.store.get_workspace(&workspace.id).unwrap().setup, SetupStatus::Failed { code: Some(7) });
    let warned = |body: &&EventBody| matches!(body, EventBody::Notice { message, .. } if message.contains("setup"));
    assert_eq!(log(&hub, &chat.id).iter().filter(warned).count(), 1);
    assert_eq!(asked.prompts_given(&chat.id).len(), 2, "both prompts reached the agent");
}

#[tokio::test]
async fn restoring_runs_setup_again_once_the_worktree_is_back() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, _) = a_chat(&hub).await;
    waiting::task::until(TIMEOUT, "the first setup to finish", || hub.setup_gates.lock().is_empty()).await;

    hub.workspace_archive(workspace.id.clone(), false).await.unwrap();
    // Archiving closed its worker, and a stand-in has no command to start another by, so one takes its place.
    answering_first(&hub, &workspace.id, &asked, |_| None);
    hub.workspace_restore(workspace.id.clone()).await.unwrap();
    waiting::task::until(TIMEOUT, "setup to run again", || hub.setup_gates.lock().is_empty()).await;

    let moves = asked.requests(|request| {
        let named = [
            (matches!(request, WorkerRequest::SetupWorkspace(_)), "setup"),
            (matches!(request, WorkerRequest::RemoveWorkspace(_)), "remove"),
            (matches!(request, WorkerRequest::RestoreWorkspace(_)), "restore"),
        ];
        named.into_iter().find_map(|(asked, name)| asked.then_some(name))
    });
    assert_eq!(moves, ["setup", "remove", "restore", "setup"]);
    assert_eq!(hub.store.get_workspace(&workspace.id).unwrap().setup, SetupStatus::Succeeded);
}

#[tokio::test(flavor = "multi_thread")]
async fn rerunning_setup_succeeds_from_the_completion_notice_and_while_recording_but_refuses_while_running() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (workspace, _) = a_chat(&hub).await;
    let end = setup_held(&hub, &asked, &workspace).await;
    let mut feed = hub.subscribe_feed();

    let while_running = hub.workspace_rerun_setup(workspace.id.clone()).await;
    assert_eq!(while_running.err().map(|e| e.code), Some(ErrorCode::Conflict), "refused while running");

    end.send(Ok(WorkerResponse::SetupDone(SetupDone { code: Some(7) }))).unwrap();
    tokio::time::timeout(TIMEOUT, async {
        loop {
            if let Ok(notice) = feed.recv().await
                && let HubNotice::Workspace(w) = notice.as_ref()
                && w.id == workspace.id
                && matches!(w.setup, SetupStatus::Failed { code: Some(7) })
            {
                break;
            }
        }
    })
    .await
    .expect("setup failure notice");
    assert!(hub.setup_gates.lock().is_empty(), "gate released before announcing completion");
    hub.workspace_rerun_setup(workspace.id.clone()).await.expect("rerun right after notice succeeds");
    waiting::task::until(TIMEOUT, "the rerun to finish", || hub.setup_gates.lock().is_empty()).await;

    let (finishing, done) = SetupGate::finishing();
    hub.setup_gates.lock().insert(workspace.id.clone(), finishing);
    let rerun = tokio::spawn({
        let (hub, id) = (Arc::clone(&hub), workspace.id.clone());
        async move { hub.workspace_rerun_setup(id).await }
    });
    tokio::task::yield_now().await;
    hub.setup_gates.lock().remove(&workspace.id);
    done.send_replace(true);
    let restarted = tokio::time::timeout(TIMEOUT, rerun).await.expect("waited for recording").unwrap();
    assert_eq!(restarted.unwrap().setup, SetupStatus::Running);
    waiting::task::until(TIMEOUT, "setup after finishing gate", || hub.setup_gates.lock().is_empty()).await;
}
