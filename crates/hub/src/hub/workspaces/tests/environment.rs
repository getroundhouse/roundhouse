use protocol::capability::settings::Settings;
use protocol::client::terminals::TerminalOpen;
use protocol::client::{ErrorCode, HubNotice};
use protocol::fixtures;
use protocol::model::{AgentKind, Linking, RepoLink, RepoOrigin, RepoUrl, Repository, Rev, WorkspaceStatus};
use protocol::prompt::Prompt;
use protocol::provider::{ClonePersistence, WorkerEnvironment, WorkerFilesystem, WorkerMachines};
use protocol::terminal::TerminalSize;
use protocol::worker::{
    AgentSpec, ArchiveScript, NamesGitHas, PrepareWorkspace, RemoveWorkspace, RepoSource, RestoreWorkspace,
    SetupWorkspace, TerminalStart, WorkerRequest, WorktreeFolder,
};

use crate::hub::repo_source::{resolve_placement, workspace_env_for};
use crate::hub::stand_in_workers::{TIMEOUT, a_turn, answering_first, hub_with_environment};
use crate::hub::tests::described;

fn remote_url() -> RepoUrl {
    RepoUrl::try_from("https://example.invalid/org/repo.git".to_owned()).unwrap()
}

fn env_var<'a>(env: &'a [(String, String)], key: &str) -> Option<&'a str> {
    env.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

fn assert_separate_env(env: &[(String, String)], what: &str) {
    assert_eq!(env_var(env, "CONDUCTOR_IS_LOCAL"), Some("0"), "{what}: CONDUCTOR_IS_LOCAL");
    assert_eq!(env_var(env, "CONDUCTOR_ROOT_PATH"), None, "{what}: CONDUCTOR_ROOT_PATH omitted without a hub checkout");
}

#[tokio::test]
async fn a_separate_workspace_uses_its_recorded_placement_without_re_querying_the_provider() {
    let dir = tempfile::tempdir().unwrap();
    let separate = WorkerEnvironment { clones: ClonePersistence::Persistent, ..WorkerEnvironment::default() };
    let (hub, asked) = hub_with_environment(dir.path(), separate, vec![described()], |_| None);
    let url = remote_url();
    hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&url)).unwrap();

    let made = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();
    // From here on, nothing after creation may contact the provider for its environment.
    asked.fail_environment_reads();
    let expected = RepoSource::ProjectClone { project_id: "r".into(), url: url.as_str().to_owned() };

    let names = asked.requests(|r| {
        if let WorkerRequest::NamesGitHas(NamesGitHas { source, .. }) = r {
            Some(source.clone())
        } else if let WorkerRequest::PrepareWorkspace(PrepareWorkspace { source, .. }) = r {
            Some(source.clone())
        } else {
            None
        }
    });
    assert_eq!(names, [expected.clone(), expected.clone()]);

    let setup_started = || !asked.requests(|r| matches!(r, WorkerRequest::SetupWorkspace(_)).then_some(())).is_empty();
    assert!(waiting::task::up_to(TIMEOUT, setup_started).await, "setup started");
    let setup = asked.requests(|r| {
        let WorkerRequest::SetupWorkspace(SetupWorkspace { source, env, .. }) = r else { return None };
        Some((source.clone(), env.clone()))
    });
    assert_eq!(setup[0].0, expected);
    assert_separate_env(&setup[0].1, "setup");

    let chat = hub.session_create(made.id.clone(), AgentKind::Claude, Settings::default(), None).await.unwrap();
    let spec: AgentSpec = a_turn(&hub, &asked, &chat.id, Prompt::new("hi"), None).await;
    assert_separate_env(&spec.env, "agent launch");

    let open =
        TerminalOpen { workspace_id: made.id.clone(), id: "t1".into(), size: TerminalSize { cols: 80, rows: 24 } };
    hub.terminal_open(open).await.unwrap();
    let term_envs = asked.requests(|r| {
        let WorkerRequest::TerminalStart(TerminalStart { env, .. }) = r else { return None };
        Some(env.clone())
    });
    assert_separate_env(&term_envs[0], "terminal");

    assert_separate_archive_and_restore(&hub, &asked, &made.id, &expected).await;
}

async fn assert_separate_archive_and_restore(
    hub: &std::sync::Arc<crate::hub::Hub>,
    asked: &std::sync::Arc<crate::hub::stand_in_workers::Asked>,
    id: &protocol::model::WorkspaceId,
    expected: &RepoSource,
) {
    hub.workspace_archive(id.clone(), false).await.unwrap();
    let archive_envs = asked.requests(|r| {
        let WorkerRequest::ArchiveScript(ArchiveScript { source, env, .. }) = r else { return None };
        Some((source.clone(), env.clone()))
    });
    assert_eq!(&archive_envs[0].0, expected);
    assert_separate_env(&archive_envs[0].1, "archive script");
    let removals = asked.requests(|r| {
        let WorkerRequest::RemoveWorkspace(RemoveWorkspace { source, .. }) = r else { return None };
        Some(source.clone())
    });
    assert_eq!(removals, std::slice::from_ref(expected));

    answering_first(hub, id, asked, |_| None);
    let back = hub.workspace_restore(id.clone()).await.unwrap();
    assert_eq!(back.status, WorkspaceStatus::Ready);
    let restore_calls = asked.requests(|r| {
        let WorkerRequest::RestoreWorkspace(RestoreWorkspace { source, .. }) = r else { return None };
        Some(source.clone())
    });
    assert_eq!(restore_calls, std::slice::from_ref(expected));
}

#[tokio::test]
async fn creation_refuses_unusable_environments_before_recording_a_workspace_or_creating_an_instance() {
    let cases = [
        ("separate without remote address", WorkerEnvironment::default()),
        (
            "unknown filesystem",
            WorkerEnvironment { filesystem: WorkerFilesystem::Unknown, ..WorkerEnvironment::HUB_MACHINE },
        ),
        (
            "unknown clone persistence",
            WorkerEnvironment { clones: ClonePersistence::Unknown, ..WorkerEnvironment::HUB_MACHINE },
        ),
        (
            "unknown sharing of machines",
            WorkerEnvironment { machines: WorkerMachines::Unknown, ..WorkerEnvironment::HUB_MACHINE },
        ),
    ];
    for (case, env) in cases {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_environment(dir.path(), env, vec![described()], |_| None);
        let mut feed = hub.subscribe_feed();

        let err = hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap_err();

        assert_eq!(err.code, ErrorCode::Unavailable, "{case}");
        assert_eq!(asked.instances_created(), 0, "{case}: must not ask provider to create an instance");
        let notices: Vec<_> = std::iter::from_fn(|| feed.try_recv().ok().map(std::sync::Arc::unwrap_or_clone))
            .filter(|notice| matches!(notice, HubNotice::Workspace(_) | HubNotice::Removed { .. }))
            .collect();
        assert!(notices.is_empty(), "{case}: must not record or announce a workspace: {notices:?}");
    }
}

/// A provider that doesn't say is taken to have separate machines whose clones go with their instances, which is the
/// second case. `NamesGitHas` carries the folder too, since which directories take a name follows where the worktree
/// goes.
#[tokio::test]
async fn a_worktree_is_asked_for_in_its_repository_s_folder_only_where_a_provider_says_each_workspace_has_a_machine() {
    use WorktreeFolder::{Repository, Workspace};
    let per_workspace = WorkerEnvironment { machines: WorkerMachines::PerWorkspace, ..WorkerEnvironment::default() };
    let on_the_hub = WorkerEnvironment { machines: WorkerMachines::PerWorkspace, ..WorkerEnvironment::HUB_MACHINE };
    let cases = [
        ("a provider that says each workspace has a machine", per_workspace, Repository),
        ("a provider that doesn't say, though a clone goes with its instance", WorkerEnvironment::default(), Workspace),
        ("the hub's filesystem, whatever its provider says of machines", on_the_hub, Workspace),
    ];
    for (case, environment, folder) in cases {
        let dir = tempfile::tempdir().unwrap();
        let (hub, asked) = hub_with_environment(dir.path(), environment, vec![described()], |_| None);
        if environment.filesystem == WorkerFilesystem::Separate {
            hub.store.read_repo_url(&"repo-r".into(), "/repo", Some(&remote_url())).unwrap();
        }

        hub.workspace_create("r".into(), Some("birch".into()), None, None).await.unwrap();

        let folders = asked.requests(|asked| {
            let (WorkerRequest::NamesGitHas(NamesGitHas { folder, .. })
            | WorkerRequest::PrepareWorkspace(PrepareWorkspace { folder, .. })) = asked
            else {
                return None;
            };
            Some(*folder)
        });
        assert_eq!(folders, [folder, folder], "{case}");
    }
}

#[test]
fn hub_machine_uses_clone_source_for_remote_only_repo_and_omits_root_path() {
    let url = remote_url();
    let repo = Repository {
        id: "r".into(),
        name: "repo".into(),
        detached: false,
        short_name: None,
        origin: RepoOrigin::Remote { url: url.clone() },
        link: Linking::Linked { link: RepoLink::Plain { url: url.clone() } },
        project_id: "p".into(),
        rev: Rev::default(),
    };
    let placement = resolve_placement(&repo, Ok(url.clone()), "local", WorkerEnvironment::HUB_MACHINE).unwrap();
    let mut another = repo.clone();
    another.project_id = "other".into();
    let other = resolve_placement(&another, Ok(url.clone()), "local", WorkerEnvironment::HUB_MACHINE).unwrap();
    assert_ne!(placement.source, other.source, "a second project owns a separate clone of the same address");

    let env = workspace_env_for(&fixtures::workspace("w"), &placement);
    assert_eq!(env_var(&env, "CONDUCTOR_IS_LOCAL"), Some("1"));
    assert_eq!(env_var(&env, "CONDUCTOR_ROOT_PATH"), None);
}
