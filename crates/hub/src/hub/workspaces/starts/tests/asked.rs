//! What the hub answers a chat's agent that asks it to start a workspace, and sends the chat it starts.

use std::sync::Arc;

use protocol::capability::approvals::ModeChoice;
use protocol::capability::settings::{Effort, Settings};
use protocol::client::records::{AddTo, ProjectAdd, RepositoryChoice};
use protocol::model::{
    AgentKind, FollowEnd, Linking, ModelName, RepoOrigin, Repository, Rev, Session, StartedBy, WorkspaceStatus,
};
use protocol::prompt::PromptFrom;
use protocol::worker::{StartWorkspace, StopFollow};

use super::starting::{asking, given_a_prompt, prompts, start, started_one, takes, told, workspaces};
use crate::hub::Hub;
use crate::hub::stand_in_workers::{a_chat, hub_with_stand_in_workers};
use crate::hub::tests::described;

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
        "roundhouse://chat/{} in roundhouse://workspace/{id} has your prompt, which ended follow {}.",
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
            "sonnet doesn't take the effort max. It takes low, medium and high. Leave effort out for high.",
        ),
        (
            asked(|asked| StartWorkspace { repository: Some("webb".into()), ..asked }),
            "this project has no repository named webb. It has repo.",
        ),
        (
            asked(|asked| StartWorkspace { provider: Some("studio".into()), ..asked }),
            "This project can’t use a provider named studio. It can use local.",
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
        detached: false,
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
    let (_, remote) = a_chat(&hub).await;
    let before = workspaces(&hub);

    let unnamed = start(&hub, &chat, asking("Make the build faster", "toolu_1")).await.unwrap_err();
    let in_api = StartWorkspace {
        project_id: Some("site".into()),
        repository: Some("api".into()),
        ..asking("Make the build faster", "toolu_2")
    };
    let answer = start(&hub, &remote, in_api).await.unwrap();

    assert_eq!(unnamed, "this project has 2 repositories, so name one as repository: web or api.");
    assert_eq!(workspaces(&hub), before + 1);
    let workspace = answer.workspace.unwrap();
    assert_eq!(workspace.project_id.as_str(), "site");
    assert_eq!(workspace.repository_id, Some("api".into()));
    assert_eq!(answer.follow.workspace_id, remote.workspace_id);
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
