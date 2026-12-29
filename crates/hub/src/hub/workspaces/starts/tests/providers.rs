//! A start chooses a provider before asking it about placement. Its access can change while it answers.
use std::sync::Arc;

use protocol::client::github_accounts::{GithubLoginPreview, ProjectGithubSet};
use protocol::client::machines::{ChangeMachine, ChangeProvider, MachineChange, ProviderChange};
use protocol::client::{ApiError, ErrorCode};
use protocol::model::{GithubToken, MachineSettings, ProviderSettings, Workspace};
use protocol::provider::Size;
use protocol::worker::GithubCredential;
use test_worker::ProviderAsked;
use tokio::time::timeout;

use super::starting::{asking, start, started_one};
use crate::hub::Hub;
use crate::hub::stand_in_workers::{Asked, TIMEOUT, a_chat, hub_with_stand_in_workers};
use crate::hub::tests::connect_github;
use crate::store::WorkerLogin;

async fn two(dir: &std::path::Path) -> (Arc<Hub>, Arc<ProviderAsked>) {
    let (hub, asked) = hub_with_stand_in_workers(dir);
    let second = asked.offer_second(&hub);
    hub.publish_providers().await;
    (hub, second)
}

async fn edit(hub: &Arc<Hub>, name: &str, change: ProviderChange) -> Result<(), ApiError> {
    let expected = hub.provider_records.lock().await.iter().find(|p| p.name.as_str() == name).map(|p| p.rev);
    hub.change_provider(ChangeProvider { name: name.into(), expected, change }).await
}

#[tokio::test]
async fn a_default_changes_while_the_previous_provider_is_still_answering() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, second) = two(dir.path()).await;
    edit(&hub, "second", ProviderChange::MakeDefault).await.unwrap();
    let (arrived, resume) = second.pause_environment();
    let first = hub.workspace_create("r".into(), Some("birch".into()), None, None);
    let change = async {
        arrived.await.unwrap();
        edit(&hub, "local", ProviderChange::MakeDefault).await.unwrap();
        let after = hub.workspace_create("r".into(), Some("cedar".into()), None, None).await.unwrap();
        assert!(after.provider.is_local());
        resume.send(()).unwrap();
    };
    let (before, ()) = Box::pin(timeout(TIMEOUT, async { tokio::join!(first, change) })).await.unwrap();
    assert_eq!(before.unwrap().provider.as_str(), "second");
    let refused = edit(&hub, "second", ProviderChange::Remove).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidRequest);
}

#[tokio::test]
async fn removing_an_offline_project_default_restores_the_hub_default() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, second) = two(dir.path()).await;
    let project = || hub.store.get_project(&"r".into()).unwrap();
    for change in
        [MachineChange::Save { settings: MachineSettings::default() }, MachineChange::Prefer { enabled: true }]
    {
        hub.change_machine(ChangeMachine {
            project: "r".into(),
            provider: "second".into(),
            expected: project().rev,
            change,
        })
        .await
        .unwrap();
    }
    assert_eq!(project().preferred_provider(), Some(&"second".into()));
    second.fail_environment_reads();
    assert!(edit(&hub, "second", ProviderChange::Test).await.is_err());
    edit(&hub, "second", ProviderChange::Remove).await.unwrap();
    assert!(project().preferred_provider().is_none());
    let work = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    assert!(work.provider.is_local());
}

#[tokio::test]
async fn an_image_alone_prevents_removal_and_preserves_the_project_default() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = two(dir.path()).await;
    let read = || hub.store.get_project(&"r".into()).unwrap();
    let change =
        |change| ChangeMachine { project: "r".into(), provider: "second".into(), expected: read().rev, change };
    hub.change_machine(change(MachineChange::Prefer { enabled: true })).await.unwrap();
    let image = hub.base_image_for(&"r".into(), &"second".into()).await.unwrap().unwrap();
    let before = read();
    let refused = edit(&hub, "second", ProviderChange::Remove).await.unwrap_err();
    assert_eq!(refused.code, ErrorCode::InvalidRequest);
    assert_eq!(read(), before);
    hub.change_machine(change(MachineChange::DeleteImage { image })).await.unwrap();
    edit(&hub, "second", ProviderChange::Remove).await.unwrap();
    assert!(read().preferred_provider().is_none());
}

#[tokio::test]
async fn removing_the_chosen_provider_prevents_an_unrecorded_start_from_using_it() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, second) = two(dir.path()).await;
    edit(&hub, "second", ProviderChange::MakeDefault).await.unwrap();
    let (arrived, resume) = second.pause_environment();
    let first = hub.workspace_create("r".into(), Some("birch".into()), None, None);
    let remove = async {
        arrived.await.unwrap();
        edit(&hub, "local", ProviderChange::MakeDefault).await.unwrap();
        edit(&hub, "second", ProviderChange::Remove).await.unwrap();
        resume.send(()).unwrap();
    };
    let (rejected, ()) = Box::pin(timeout(TIMEOUT, async { tokio::join!(first, remove) })).await.unwrap();
    assert_eq!(rejected.unwrap_err().code, ErrorCode::Conflict);
    assert_eq!(second.instances_created(), 0);
    assert!(!hub.store.list_workspaces(true).unwrap().iter().any(|w| w.name == "birch"));
}

#[tokio::test]
async fn desktop_and_agent_starts_both_use_the_project_provider_and_its_named_size() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, second) = two(dir.path()).await;
    let (_, chat) = a_chat(&hub).await;
    let build = Size { cpus: 6, memory_mib: 10240 };
    let small = Size { cpus: 2, memory_mib: 4096 };
    let settings = ProviderSettings {
        sizes: [("Small".into(), small), ("Build".into(), build)].into(),
        default_size: Some("Small".into()),
        ..Default::default()
    };
    edit(&hub, "second", ProviderChange::Save { settings }).await.unwrap();
    for change in [
        MachineChange::Prefer { enabled: true },
        MachineChange::Save { settings: MachineSettings { preset: Some("Build".into()), ..Default::default() } },
    ] {
        let project = hub.store.get_project(&"r".into()).unwrap();
        hub.change_machine(ChangeMachine {
            project: project.id,
            provider: "second".into(),
            expected: project.rev,
            change,
        })
        .await
        .unwrap();
    }
    let first = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    let follow = start(&hub, &chat, asking("Check the build", "toolu_1")).await.unwrap();
    let next = hub.workspace(&started_one(&follow)).await.unwrap();
    assert_eq!(first.provider.as_str(), "second");
    assert_eq!(next.provider, first.provider);
    waiting::task::until(TIMEOUT, "the second copy", || {
        second.instances_made().iter().any(|(id, _)| *id == next.instance_id)
    })
    .await;
    // The base image and both copies use the project’s size.
    assert_eq!(second.sizes(), [Some(build); 3]);
}

#[tokio::test]
async fn a_start_loses_access_if_the_provider_becomes_private_to_another_project() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, second) = two(dir.path()).await;
    hub.store.add_project(&"other".into(), &"repo-other".into(), "other", "/other", 0).unwrap();
    edit(&hub, "second", ProviderChange::MakeDefault).await.unwrap();
    let (arrived, resume) = second.pause_environment();
    let first = hub.workspace_create("r".into(), Some("birch".into()), None, None);
    let restrict = async {
        arrived.await.unwrap();
        edit(&hub, "local", ProviderChange::MakeDefault).await.unwrap();
        let settings = ProviderSettings { project: Some("other".into()), ..Default::default() };
        edit(&hub, "second", ProviderChange::Save { settings }).await.unwrap();
        resume.send(()).unwrap();
    };
    let (rejected, ()) = Box::pin(timeout(TIMEOUT, async { tokio::join!(first, restrict) })).await.unwrap();
    assert_eq!(rejected.unwrap_err().code, ErrorCode::Conflict);
    assert_eq!(second.instances_created(), 0);
}

#[tokio::test]
async fn a_label_can_be_shared_but_a_removed_connection_cannot_be_reused() {
    use crate::hub::observations::ProviderDeclared;
    let dir = tempfile::tempdir().unwrap();
    let (hub, _) = two(dir.path()).await;
    let add = ProviderChange::AddMicrosandbox { settings: ProviderSettings::default() };
    edit(&hub, "Builds", add.clone()).await.unwrap();
    edit(&hub, "Builds", add.clone()).await.unwrap();
    let names = || async {
        hub.provider_records
            .lock()
            .await
            .iter()
            .filter(|p| p.label() == "Builds")
            .map(|p| p.name.clone())
            .collect::<Vec<_>>()
    };
    let pair = names().await;
    assert_eq!(pair.len(), 2);
    assert_ne!(pair[0], pair[1]);
    assert!(hub.observation_value::<ProviderDeclared>(&pair[0]).is_some());
    edit(&hub, pair[0].as_str(), ProviderChange::Remove).await.unwrap();
    assert!(hub.observation_value::<ProviderDeclared>(&pair[0]).is_none());
    edit(&hub, "Builds", add).await.unwrap();
    let after = names().await;
    assert_eq!(after.len(), 2);
    assert!(!after.contains(&pair[0]));
    assert!(after.contains(&pair[1]));
}

#[tokio::test]
async fn two_projects_on_one_provider_choose_accounts_independently_even_when_applying_to_running_workers() {
    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    asked.offer_second(&hub);
    hub.publish_providers().await;
    edit(&hub, "second", ProviderChange::MakeDefault).await.unwrap();
    hub.store.add_project(&"other".into(), &"repo-other".into(), "other", "/other", 0).unwrap();
    let ada = connect_github(&hub, 7, "ada", "ada");
    let grace = connect_github(&hub, 8, "grace", "grace");
    let start = |project: &str, name: &str| hub.workspace_create(project.into(), Some(name.to_owned()), None, None);
    let first = start("r", "birch").await.unwrap();
    let other = start("other", "pine").await.unwrap();
    let original = asked.credentials(&other.instance_id);
    assert!(
        matches!(original.as_slice(), [GithubCredential::Account(login)] if login.token == GithubToken::new("ada"))
    );
    assert_eq!(asked.credentials(&first.instance_id), original);
    let project = first.project_id.clone();
    let expected = hub.store.get_project(&project).unwrap().rev;
    let choose =
        ProjectGithubSet { project: project.clone(), expected, account: Some(grace.clone()), apply_to: vec![] };
    let saved = hub.project_github_set(choose.clone()).await.unwrap();
    assert_ne!(saved.rev, expected);
    assert_eq!(hub.project_github_set(choose.clone()).await.unwrap_err().code, ErrorCode::Conflict);
    assert_eq!(hub.reading_as(Some(&project)).unwrap().1, GithubToken::new("grace"));
    assert_eq!(hub.reading_as(Some(&other.project_id)).unwrap().1, GithubToken::new("ada"));
    let late = start("r", "oak").await.unwrap();
    assert!(matches!(asked.credentials(&late.instance_id).as_slice(),
        [GithubCredential::Account(login)] if login.token == GithubToken::new("grace")));
    let preview = GithubLoginPreview::Project { project: project.clone(), account: Some(grace.clone()) };
    let targets = hub.github_login_preview(preview).await.unwrap().workspaces;
    assert_eq!(targets, std::slice::from_ref(&first.id));
    let choices = hub.store.worker_logins().unwrap();
    assert_eq!(choices[&first.id], WorkerLogin::Hub(Some(ada.clone())));
    assert_eq!(choices[&late.id], WorkerLogin::Hub(Some(grace.clone())));
    hub.project_github_set(ProjectGithubSet {
        expected: saved.rev,
        apply_to: vec![first.id.clone(), other.id.clone()],
        ..choose
    })
    .await
    .unwrap();
    hub.github_logins.choose_default(Some(&ada), &[first.id.clone(), late.id.clone()], 0).unwrap();
    let inheriting = hub.github_login_preview(GithubLoginPreview::Account { account: grace.clone() }).await.unwrap();
    assert_eq!(inheriting.workspaces, std::slice::from_ref(&other.id));
    let choices = hub.store.worker_logins().unwrap();
    assert_eq!(choices[&other.id], WorkerLogin::Hub(Some(ada)));
    assert_eq!(choices[&first.id], WorkerLogin::Hub(Some(grace.clone())));
    waiting::task::until(TIMEOUT, "the running worker to switch accounts", || {
        matches!(asked.credentials(&first.instance_id).as_slice(),
            [GithubCredential::Account(_), GithubCredential::Account(login)] if login.token==GithubToken::new("grace"))
    })
    .await;
    assert_eq!(asked.credentials(&other.instance_id), original);
    hub.github_logins.disconnect(&grace, 0).unwrap();
    wait_for_revocation(&asked, [&first, &late]).await;
    assert_eq!(asked.credentials(&other.instance_id), original);
    assert!(hub.reading_as(Some(&project)).is_err());
    assert!(hub.reading_as(Some(&other.project_id)).is_ok());
}

async fn wait_for_revocation(asked: &Asked, workers: [&Workspace; 2]) {
    waiting::task::until(TIMEOUT, "the project’s workers to lose access", || {
        workers
            .iter()
            .all(|w| matches!(asked.credentials(&w.instance_id).last(), Some(GithubCredential::Blocked { .. })))
    })
    .await;
}

#[tokio::test]
async fn a_running_worker_on_another_provider_is_stopped_if_it_cannot_block_github() {
    use protocol::worker::GitCredentialSet;

    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    asked.offer_second(&hub);
    hub.publish_providers().await;
    edit(&hub, "second", ProviderChange::MakeDefault).await.unwrap();
    let ada = connect_github(&hub, 7, "ada", "ada");
    let workspace = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    let link = hub.running_worker(&workspace.id).unwrap();
    asked.on(|set: &GitCredentialSet| {
        matches!(set.credential, GithubCredential::Blocked { .. })
            .then(|| Err(ApiError::new(ErrorCode::Unavailable, "cannot write the credential")))
    });

    hub.github_logins.disconnect(&ada, 0).unwrap();
    waiting::task::for_signal("the hub to stop the worker", link.closed()).await;

    assert!(link.state().ending());
    let is_blocked = |credential: &GithubCredential| matches!(credential, GithubCredential::Blocked { .. });
    // The hub may have started a replacement by now, which has to be blocked too.
    assert!(matches!(
        asked.credentials(&workspace.instance_id).as_slice(),
        [GithubCredential::Account(_), blocked @ ..] if !blocked.is_empty() && blocked.iter().all(is_blocked)
    ));
}

#[tokio::test]
async fn local_project_github_changes_only_the_next_worker_and_follows_the_project() {
    use protocol::client::switches::Switch;

    let dir = tempfile::tempdir().unwrap();
    let (hub, asked) = hub_with_stand_in_workers(dir.path());
    let start = |name: &str| hub.workspace_create("r".into(), Some(name.to_owned()), None, None);
    let first = start("birch").await.unwrap();
    assert_eq!(asked.credentials(&first.instance_id), [GithubCredential::MachineLogin]);
    hub.set_test_switch(Switch::LocalProjectGithub, true).await;
    let blocked = start("pine").await.unwrap();
    assert!(matches!(asked.credentials(&blocked.instance_id).as_slice(), [GithubCredential::Blocked { .. }]));
    connect_github(&hub, 7, "ada", "ada");
    let grace = connect_github(&hub, 8, "grace", "grace");
    let project = hub.store.get_project(&first.project_id).unwrap();
    hub.project_github_set(ProjectGithubSet {
        project: project.id,
        expected: project.rev,
        account: Some(grace.clone()),
        apply_to: vec![],
    })
    .await
    .unwrap();
    let managed = start("oak").await.unwrap();
    assert!(matches!(asked.credentials(&managed.instance_id).as_slice(),
        [GithubCredential::Account(login)] if login.token == GithubToken::new("grace")));
    assert_eq!(asked.credentials(&first.instance_id), [GithubCredential::MachineLogin]);
    hub.set_test_switch(Switch::LocalProjectGithub, false).await;
    let last = start("fir").await.unwrap();
    assert_eq!(asked.credentials(&last.instance_id), [GithubCredential::MachineLogin]);
    let choices = hub.store.worker_logins().unwrap();
    assert_eq!(choices[&managed.id], WorkerLogin::Hub(Some(grace)));
    assert_eq!(choices[&first.id], WorkerLogin::Machine);
}
