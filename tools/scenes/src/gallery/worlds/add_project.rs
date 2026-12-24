use protocol::client::{ApiError, ErrorCode, Outcome};
use test_hub::{GithubRepositories, GithubScript, TestHub};

use super::github::{FEB_3_MS, ada, add_with_token, northwind};
use super::scenarios::conversation_on;

fn make_repositories() -> GithubRepositories {
    let repos = GithubRepositories::default();
    repos.viewer("tok-ada", "ada");
    repos.viewer("tok-northwind", "northwind");
    repos.set("R_badges", "ada/badges");
    repos.visible_to("R_badges", "tok-ada", false);
    repos.set("R_notes", "ada/notes");
    repos.visible_to("R_notes", "tok-ada", true);
    repos.set("R_ledger", "northwind/ledger");
    repos.visible_to("R_ledger", "tok-northwind", true);
    repos.set("R_signals", "northwind/signals");
    repos.set("R_timetable", "railway-club/timetable");
    repos.visible_to("R_timetable", "tok-ada", false);
    repos
}

pub(in crate::gallery) fn repositories_seen() -> TestHub {
    with_two_accounts(Some(make_repositories()))
}

#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
pub(in crate::gallery) fn several_repositories() -> TestHub {
    use protocol::client::records::{AddTo, ProjectAdd, RepositoryChoice};
    let hub = repositories_seen();
    let plan = ProjectAdd {
        client_request_id: client_core::new_request_id(),
        project: AddTo::Existing { id: "repo-1".into() },
        repositories: vec![RepositoryChoice::Github { id: "R_signals".into() }],
        clones: None,
    };
    let added = test_hub::add_project(&hub.connector_with_seven()(&"desktop".into()).unwrap(), plan).unwrap();
    assert!(added.added.is_some(), "{added:?}");
    hub
}

pub(in crate::gallery) fn separate_files() -> TestHub {
    use protocol::model::{Observation, Observed, ProviderDeclaration, Rev};
    use protocol::provider::{Capabilities, WorkerEnvironment, WorkerFilesystem};
    let hub = TestHub::builder()
        .with_image_provider()
        .github_script(GithubScript { repositories: Some(make_repositories()), ..GithubScript::default() })
        .build();
    hub.observe(Observation::ProviderDeclared {
        name: "remote".into(),
        declaration: Observed::AsOf {
            as_of_ms: 500,
            value: ProviderDeclaration {
                info: None,
                capabilities: Capabilities::default(),
                environment: WorkerEnvironment { filesystem: WorkerFilesystem::Separate, ..Default::default() },
            },
        },
        rev: Rev::default(),
    });
    with_accounts(hub)
}

pub(in crate::gallery) fn repository_gone() -> TestHub {
    let repos = make_repositories();
    repos.hide_from_lookup("R_signals");
    with_two_accounts(Some(repos))
}

pub(in crate::gallery) fn repositories_reading() -> TestHub {
    let hub = with_two_accounts(None);
    hub.wire().hold_seven("Projects.github_repositories");
    hub
}

pub(in crate::gallery) fn repositories_unread() -> TestHub {
    let hub = with_two_accounts(None);
    // The approved spec PNG displays "503 Service Unavailable", whereas the real GitHub client formats numeric 503.
    let error = ApiError::new(ErrorCode::Unavailable, "GitHub answered 503 Service Unavailable");
    let reply = Outcome::<protocol::client::github_repositories::GithubRepositories>::Error(error);
    hub.wire().respond_seven("Projects.github_repositories", reply);
    hub
}

fn with_two_accounts(repositories: Option<GithubRepositories>) -> TestHub {
    let hub = match repositories {
        Some(repositories) => TestHub::builder()
            .github_script(GithubScript { repositories: Some(repositories), ..GithubScript::default() })
            .build(),
        None => TestHub::new(),
    };
    with_accounts(hub)
}

fn with_accounts(hub: TestHub) -> TestHub {
    conversation_on(&hub);
    hub.github().clear_accounts();
    add_with_token(&hub, ada(), Some("tok-ada"));
    add_with_token(&hub, northwind(FEB_3_MS), Some("tok-northwind"));
    hub.github().set_default(&ada().account.id);
    hub
}

#[expect(clippy::unwrap_used, reason = "the scene depends on this test data")]
pub(in crate::gallery) fn archived_projects() -> TestHub {
    use protocol::client::records::{ChangeProject, ProjectChange};
    let hub = several_repositories();
    let client = hub.connect("desktop").unwrap();
    for (name, workspaces) in [("field-notes", 1), ("timetable", 0)] {
        let id = hub.project(name);
        for _ in 0..workspaces {
            let workspace = hub.workspace(&id, "birch");
            hub.update_workspace(&workspace, |w| w.status = protocol::model::WorkspaceStatus::Archived);
        }
        let project = hub.projects().into_iter().find(|p| p.id == id).unwrap();
        client
            .call(ChangeProject { id, expected: project.rev, change: ProjectChange::Archive { force: false } })
            .unwrap();
    }
    hub
}
