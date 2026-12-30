use protocol::capability::conversation::Start;
use protocol::client::chats::{ChatCreate, InitialSettings};
use protocol::model::{AgentKind, GithubRepositoryName, RepoUrl};
use protocol::prompt::Prompt;
use protocol::provider::WorkerEnvironment;

use crate::hub::stand_in_workers::{a_chat, a_turn, hub_with_environment, hub_with_stand_in_workers};
use crate::hub::tests::chats;

#[tokio::test]
async fn choosing_another_conversations_id_for_a_chat_cannot_resume_it() {
    let dir = tempfile::tempdir().unwrap();
    let agents = vec![hub_scheduling::testing::claude()];
    let (hub, asked) = hub_with_environment(dir.path(), WorkerEnvironment::HUB_MACHINE, agents);
    let workspace = hub.workspace_create("r".into(), None, None, None).await.unwrap();
    let client = chats(&hub);
    let agent = AgentKind::Claude;
    let first = client.ensure_open(workspace.id.clone(), agent).await.unwrap().unwrap();
    let opened = a_turn(&hub, &asked, &first, Prompt::new("first"), None).await;
    let Start::New { conversation: Some(existing) } = opened.start else { panic!("expected a new conversation") };
    assert_ne!(existing.as_str(), first.as_str());

    let request = ChatCreate {
        id: existing.as_str().into(),
        request_id: "another".into(),
        workspace_id: workspace.id,
        agent,
        settings: InitialSettings::default(),
    };
    client.create(request.clone()).await.unwrap().unwrap();
    let id = request.id.clone();
    let saved = hub.store.saved_schedule(&id).unwrap().conversation.id.unwrap();
    assert_ne!(saved, existing);
    assert!(crate::hub::coordinator::is_uuid(saved.as_str()));

    client.create(request).await.unwrap().unwrap();
    let launch = a_turn(&hub, &asked, &id, Prompt::new("second"), None).await;
    assert_eq!(launch.start, Start::New { conversation: Some(saved.clone()) });

    hub.restart_agent(id.clone(), launch.run, false).await.unwrap();
    let next = a_turn(&hub, &asked, &id, Prompt::new("continue"), None).await;
    assert!(matches!(next.start, Start::Resume { conversation, .. } if conversation == saved));
    assert_eq!(hub.store.saved_schedule(&id).unwrap().conversation.id, Some(saved));
}

#[tokio::test]
async fn a_launch_names_the_workspaces_repository_on_github_as_its_link_does() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let address = RepoUrl::try_from("git@github.com:example/project.git".to_owned()).unwrap();
    crate::hub::read_and_linked(&hub, &address);
    let (_, chat) = a_chat(&hub).await;

    let spec = a_turn(&hub, &asked, &chat.id, Prompt::new("hi"), None).await;

    assert_eq!(spec.repository, Some(GithubRepositoryName::named("example/project")));
}

#[tokio::test]
async fn a_launch_names_no_repository_for_one_that_isnt_on_github() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let address = RepoUrl::try_from("https://gitlab.com/example/project.git".to_owned()).unwrap();
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&address)).unwrap();
    let (_, chat) = a_chat(&hub).await;

    let spec = a_turn(&hub, &asked, &chat.id, Prompt::new("hi"), None).await;

    assert_eq!(spec.repository, None);
}
