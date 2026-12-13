//! A chat's agent starts a workspace in its project, with a stand-in worker in place of each workspace's, and of each
//! agent's CLI.

use std::sync::Arc;

use protocol::capability::approvals::ModeChoice;
use protocol::capability::settings::{Effort, Settings};
use protocol::client::records::{AddTo, ProjectAdd, RepositoryChoice};
use protocol::event::{AgentRunState, EventBody, NoticeLevel, SessionEvent, TurnOutcome};
use protocol::fixtures::turn_ended;
use protocol::model::{
    AgentDescription, AgentKind, Follow, FollowEnd, FollowOf, Linking, ModelName, RepoOrigin, Repository, Rev, Seq,
    Session, SessionId, SetupStatus, StartedBy, Workspace, WorkspaceId, WorkspaceStatus,
};
use protocol::prompt::PromptFrom;
use protocol::worker::{Answer as _, Ask as _, StartWorkspace, StopFollow, WorkspaceStarted};

use super::super::naming::Names;
use crate::hub::Hub;
use crate::hub::stand_in_workers::{
    Asked, TIMEOUT, a_chat, hub_whose_stand_ins_answer_first, hub_with_stand_in_workers, opened, the_agent_says,
};
use crate::hub::tests::described;
use crate::store::{PendingStart, StartRecorded};

/// Asking for `prompt` with nothing else chosen, keyed by the call `key`.
fn asking(prompt: &str, key: &str) -> StartWorkspace {
    StartWorkspace {
        prompt: prompt.into(),
        repository: None,
        agent: None,
        model: None,
        effort: None,
        mode: None,
        base_ref: None,
        call: Some(key.into()),
        key: key.into(),
    }
}

/// As the worker of `chat`'s workspace asks.
async fn start(hub: &Arc<Hub>, chat: &Session, asked: StartWorkspace) -> Result<WorkspaceStarted, String> {
    let link = hub.workers.lock().get(&chat.workspace_id).cloned().expect("the asking workspace's stand-in");
    let answered = hub.answer_ask(&chat.workspace_id, &link, chat.id.clone(), asked.into_ask()).await;
    let reply = answered.map_err(|refused| refused.message)?;
    Ok(WorkspaceStarted::read(reply).unwrap_or_else(|reply| panic!("a started workspace: {reply:?}")))
}

fn started_one(answer: &WorkspaceStarted) -> WorkspaceId {
    let FollowOf::Start { workspace } = &answer.follow.of else { panic!("a start's follow: {answer:?}") };
    workspace.clone()
}

/// The chat the start made in `workspace`, once its agent has been given a prompt, with the prompts it was given.
async fn given_a_prompt(hub: &Arc<Hub>, asked: &Asked, workspace: &WorkspaceId) -> (Session, Vec<Seq>) {
    let given = || {
        let chats = hub.store.list_sessions(workspace).unwrap_or_default();
        let Some(chat) = chats.into_iter().next() else { return Err("no chat yet".to_string()) };
        let prompts = asked.prompts_given(&chat.id);
        if prompts.is_empty() { Err(format!("{} given nothing yet", chat.id)) } else { Ok((chat, prompts)) }
    };
    waiting::task::until_ok(TIMEOUT, given).await
}

/// The chat's agent takes `prompt` in a turn it then ends.
async fn takes(hub: &Arc<Hub>, asked: &Asked, chat: &SessionId, prompt: Seq) {
    let launched = asked.launches(chat).pop().expect("an agent was launched for it");
    let said = [
        opened(&launched.start),
        EventBody::PromptTaken { prompt },
        turn_ended(TurnOutcome::Success),
        EventBody::AgentState { state: AgentRunState::Idle },
    ];
    the_agent_says(hub, asked, chat, said).await;
}

fn log(hub: &Hub, chat: &SessionId) -> Vec<SessionEvent> {
    hub.store.read_events(chat, Seq::FIRST, 1000, u64::MAX, false).unwrap()
}

/// What each prompt recorded in the chat said, with who it was from.
fn prompts(hub: &Hub, chat: &SessionId) -> Vec<(String, PromptFrom)> {
    let prompts = log(hub, chat).into_iter().filter_map(|event| {
        let EventBody::UserPrompt { prompt, from, .. } = event.body else { return None };
        Some((prompt.text, from))
    });
    prompts.collect()
}

/// The news the asking chat was given, once its agent has been given some.
async fn told(hub: &Arc<Hub>, asked: &Asked, chat: &SessionId) -> Vec<String> {
    let given = || !asked.prompts_given(chat).is_empty();
    waiting::task::until(TIMEOUT, "the asking chat to be told", given).await;
    prompts(hub, chat)
        .into_iter()
        .filter(|(_, from)| matches!(from, PromptFrom::Follow { .. }))
        .map(|(said, _)| said)
        .collect()
}

fn workspaces(hub: &Hub) -> usize {
    hub.store.list_workspaces(true).unwrap().len()
}

/// The workspace is answered as it's being made, started by the asking chat's call, which the person did nothing in
/// yet. Its chat runs what the agent asked for, and its agent is given the prompt as the asking chat wrote it. The
/// asking chat is told once that agent has it.
#[tokio::test]
async fn an_agents_start_is_answered_at_once_and_its_chat_given_the_prompt_once_setup_has_ended() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let plainly = asking("Make the build faster", "toolu_1");
    let planning = StartWorkspace { effort: Some(Effort::Low), mode: Some(ModeChoice::Plan), ..plainly };

    let answer = start(&hub, &chat, planning).await.unwrap();
    let id = started_one(&answer);
    let (started, prompts_given) = given_a_prompt(&hub, &asked, &id).await;
    takes(&hub, &asked, &started.id, prompts_given[0]).await;
    let news = told(&hub, &asked, &chat.id).await;

    let by_the_call = StartedBy::Session { session_id: chat.id.clone(), call: Some("toolu_1".into()) };
    let workspace = answer.workspace.clone().expect("the workspace as it's being made");
    assert_eq!((workspace.status, &workspace.started_by), (WorkspaceStatus::Creating, &by_the_call));
    assert_eq!(workspace.user_active_at_ms, None, "the person did nothing in it yet");
    assert_eq!(answer.follow.ended, None);
    let plan = described().plan_mode().unwrap();
    assert_eq!(
        (started.agent, &started.model, &started.effort, started.mode),
        (AgentKind::Claude, &ModelName::named("sonnet"), &Effort::Low, plan)
    );
    assert_eq!(started.started_by, by_the_call);
    let from_the_chat = PromptFrom::Session { session: chat.id.clone() };
    assert_eq!(prompts(&hub, &started.id), [("Make the build faster".to_string(), from_the_chat)]);
    let said = format!(
        "roundhouse://chat/{} in roundhouse://workspace/{id} has your prompt, which ended roundhouse://follow/{}.",
        started.id, answer.follow.id
    );
    assert_eq!(news, [said]);
    assert_eq!(hub.store.follow(&answer.follow.id).unwrap().ended.map(|ended| ended.how), Some(FollowEnd::PromptTaken));
}

/// Each in words the agent can act on, with no workspace or follow recorded for any.
#[tokio::test]
async fn a_start_that_cant_go_is_refused_and_records_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let before = workspaces(&hub);
    let asked = |change: fn(StartWorkspace) -> StartWorkspace| change(asking("Make the build faster", "toolu_1"));
    let refusals = [
        (asked(|asked| StartWorkspace { prompt: " ".into(), ..asked }), "a prompt can't be empty"),
        (
            asked(|asked| StartWorkspace { agent: Some(AgentKind::Codex), ..asked }),
            "this hub doesn't run codex. It runs claude.",
        ),
        (
            asked(|asked| StartWorkspace { model: Some(ModelName::named("gpt-9")), ..asked }),
            "claude doesn't offer gpt-9 in this project. It offers sonnet. Leave model out for sonnet.",
        ),
        (
            asked(|asked| StartWorkspace { effort: Some(Effort::Max), ..asked }),
            "sonnet doesn't take the effort max. It takes low and high. Leave effort out for high.",
        ),
        (
            asked(|asked| StartWorkspace { repository: Some("webb".into()), ..asked }),
            "this project has no repository named webb. It has repo.",
        ),
    ];

    for (asked, said) in refusals {
        assert_eq!(start(&hub, &chat, asked).await.unwrap_err(), said);
    }

    assert_eq!(workspaces(&hub), before);
    assert_eq!(hub.store.follow_of_key(&chat.id, &"toolu_1".into()).unwrap(), None);
}

/// A project of `web` and `api`, with a chat in a workspace of `web`.
async fn two_repositories(hub: &Arc<Hub>) -> Session {
    let plan = ProjectAdd {
        client_request_id: "both".into(),
        project: AddTo::New { name: "Site".into() },
        repositories: vec![
            RepositoryChoice::Folder { path: "/web".into() },
            RepositoryChoice::Folder { path: "/api".into() },
        ],
        clones: None,
    };
    let repositories = ["web", "api"].map(|name| Repository {
        id: name.into(),
        project_id: "site".into(),
        name: name.into(),
        short_name: None,
        origin: RepoOrigin::Checkout { path: format!("/{name}") },
        link: Linking::NoAddress,
        rev: Rev::default(),
    });
    hub.store.finish_project(&plan, &"site".into(), &repositories, &std::collections::BTreeMap::new()).unwrap();
    let cedar = hub.make_workspace("site".into(), Some("web".into()), Some("cedar".into()), None, None, None);
    let cedar = cedar.await.unwrap();
    hub.session_create(cedar.id, AgentKind::Claude, Settings::default(), None).await.unwrap()
}

#[tokio::test]
async fn a_start_in_a_project_of_several_repositories_is_made_from_the_one_it_names() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let chat = two_repositories(&hub).await;
    let before = workspaces(&hub);

    let unnamed = start(&hub, &chat, asking("Make the build faster", "toolu_1")).await.unwrap_err();
    let in_api = StartWorkspace { repository: Some("api".into()), ..asking("Make the build faster", "toolu_2") };
    let answer = start(&hub, &chat, in_api).await.unwrap();

    assert_eq!(unnamed, "this project has 2 repositories, so name one as repository: web or api.");
    assert_eq!(workspaces(&hub), before + 1);
    assert_eq!(answer.workspace.unwrap().repository_id, Some("api".into()));
}

/// As a worker asks again whatever its hub didn't answer, before and after the start's follow has ended, and whatever
/// the hub would refuse now.
#[tokio::test]
async fn a_start_asked_again_with_its_key_starts_one_workspace_and_answers_with_its_follow_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let before = workspaces(&hub);

    let first = start(&hub, &chat, asking("Make the build faster", "toolu_1")).await.unwrap();
    let again = start(&hub, &chat, asking("Make the build faster", "toolu_1")).await.unwrap();
    let not_run = StartWorkspace { agent: Some(AgentKind::Codex), ..asking("Make the build faster", "toolu_1") };
    let refused_now = start(&hub, &chat, not_run).await.unwrap();
    hub.stop_follow(&chat.id, StopFollow { follow: first.follow.id.clone() }).await.unwrap();
    let ended = start(&hub, &chat, asking("Make the build faster", "toolu_1")).await.unwrap();

    assert_eq!(workspaces(&hub), before + 1);
    assert_eq!((&again.follow.id, again.follow.ended), (&first.follow.id, None));
    assert_eq!(started_one(&again), started_one(&first));
    assert_eq!(refused_now.follow.id, first.follow.id, "answered before anything is checked");
    assert_eq!(ended.follow.id, first.follow.id);
    assert_eq!(ended.follow.ended.map(|ended| ended.how), Some(FollowEnd::Cancelled));
}

/// As an earlier hub leaves a start it stopped once its workspace was ready, before it found or made its chat: made,
/// with what `pending` says it sends, whose follow `asking` has.
async fn left_ready(hub: &Arc<Hub>, asking: &Session, pending: impl FnOnce(PendingStart) -> PendingStart) -> Follow {
    let project = hub.store.get_project(&"r".into()).unwrap();
    let (provider_name, provider) = hub.providers.for_new_workspace().unwrap();
    let (repository, placement) = hub.workspace_on(&project.id, None, provider.as_ref()).await.unwrap();
    let started_by = StartedBy::Session { session_id: asking.id.clone(), call: None };
    let workspace = hub.unmade_workspace(&repository, provider_name, started_by).await.unwrap();
    let follow = Follow {
        session_id: asking.id.clone(),
        workspace_id: asking.workspace_id.clone(),
        ..protocol::fixtures::start_follow("f-lisbon", workspace.id.as_str())
    };
    let start = pending(PendingStart {
        follow: follow.id.clone(),
        prompt: "Make the build faster".into(),
        agent: AgentKind::Claude,
        model: None,
        effort: None,
        mode: None,
        session: None,
    });
    let (kept, mut names) = (placement.clone(), Names::new(None));
    let recording = move |store: &crate::store::Store, record: &Workspace| {
        store.record_start(record, &kept, &start, &follow, &"toolu_lisbon".into())
    };
    let StartRecorded::Started { workspace, follow } =
        hub.insert_under_a_name(&project, &mut names, workspace, recording).await.unwrap()
    else {
        panic!("started again");
    };
    let made = hub.prepare_new_workspace(&repository, &placement, *workspace, &mut names, None, provider.as_ref());
    hub.wait_for_setup(&made.await.unwrap().id).await;
    follow
}

fn followed(follow: &Follow) -> WorkspaceId {
    let FollowOf::Start { workspace } = &follow.of else { panic!("a start's follow") };
    workspace.clone()
}

/// The next hub fails a setup that was running as the last went, and carries the start on once it serves. The prompt
/// still goes, with the notice any chat's first prompt after a failed setup has.
#[tokio::test]
async fn a_hub_carries_on_a_start_whose_workspace_was_ready_and_sends_its_prompt_after_a_failed_setup() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let follow = left_ready(&hub, &chat, |start| start).await;
    let id = followed(&follow);
    hub.store.set_workspace_setup(&id, SetupStatus::Failed { code: None }).unwrap();

    hub.clone().carry_on_starts().await;
    let (started, _) = given_a_prompt(&hub, &asked, &id).await;

    let from_the_chat = PromptFrom::Session { session: chat.id.clone() };
    assert_eq!(prompts(&hub, &started.id), [("Make the build faster".to_string(), from_the_chat)]);
    let warned = log(&hub, &started.id).into_iter().any(|event| {
        matches!(event.body, EventBody::Notice { level: NoticeLevel::Warning, ref message, .. }
            if message.contains("setup didn't finish"))
    });
    assert!(warned, "{:?}", log(&hub, &started.id));
    assert_eq!(hub.store.pending_start(&id).unwrap(), None);
}

/// As when the agent stopped offering the model between the ask and its chat, across a restart. The workspace and the
/// chat stay, and nothing is queued for it.
#[tokio::test]
async fn a_start_whose_chat_cant_be_given_what_it_asked_for_sends_nothing_and_ends_its_follow_saying_why() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let (_, chat) = a_chat(&hub).await;
    let follow =
        left_ready(&hub, &chat, |start| PendingStart { model: Some(ModelName::named("gpt-9")), ..start }).await;
    let id = followed(&follow);

    hub.clone().carry_on_starts().await;
    let news = told(&hub, &asked, &chat.id).await;

    let made = hub.store.list_sessions(&id).unwrap();
    let [made] = made.as_slice() else { panic!("one chat: {made:?}") };
    let said = format!(
        "Roundhouse started roundhouse://chat/{} in roundhouse://workspace/{id} but couldn't give it what you asked \
         for (claude doesn't offer gpt-9 in this project), so it didn't send your prompt, which ended \
         roundhouse://follow/f-lisbon.",
        made.id
    );
    assert_eq!(news, [said]);
    assert_eq!(hub.store.follow(&follow.id).unwrap().ended.map(|ended| ended.how), Some(FollowEnd::PromptNotTaken));
    assert!(made.queued.is_empty() && asked.prompts_given(&made.id).is_empty(), "nothing sent");
    assert_eq!(hub.store.pending_start(&id).unwrap(), None);
    assert!(hub.workspace(&id).await.is_ok(), "the workspace stays");
}

/// A client that shows the workspace before the hub makes its chat, as after a restart, which keeps nothing the hub
/// held of it in memory, makes the one the start asked for, whatever it asks.
#[tokio::test]
async fn a_client_that_opens_a_started_workspace_first_makes_its_chat_with_the_agent_the_start_asked_for() {
    let dir = tempfile::tempdir().unwrap();
    let codex = AgentDescription { kind: AgentKind::Codex, name: "Codex".into(), ..described() };
    let (hub, _) = hub_whose_stand_ins_answer_first(dir.path(), vec![described(), codex], |_| None);
    let (_, chat) = a_chat(&hub).await;
    let follow = left_ready(&hub, &chat, |start| PendingStart { agent: AgentKind::Codex, ..start }).await;

    let opened = hub.session_ensure(followed(&follow), AgentKind::Claude).await.unwrap();

    assert_eq!(opened.agent, AgentKind::Codex);
}
