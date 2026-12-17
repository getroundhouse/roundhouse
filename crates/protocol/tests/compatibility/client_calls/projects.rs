use protocol::client::{ClientRequest, ClientResponse, records};

use super::{answered, asked};

#[test]
fn adding_repositories_and_renaming_the_project_keep_their_form() {
    asked(
        ClientRequest::ProjectAdd(records::ProjectAdd {
            client_request_id: "add".into(),
            project: records::AddTo::New { name: "app".into() },
            repositories: vec![records::RepositoryChoice::Folder { path: "/web".into() }],
            clones: None,
        }),
        r#"{"method":"project_add","client_request_id":"add","project":{"kind":"new","name":"app"},"repositories":[{"kind":"folder","path":"/web"}]}"#,
    );
    asked(
        ClientRequest::ProjectRename(records::ProjectRename { id: "p".into(), name: "app".into() }),
        r#"{"method":"project_rename","id":"p","name":"app"}"#,
    );
    asked(
        ClientRequest::ProjectProgress(records::ProjectProgress { client_request_id: "add".into(), cancel: false }),
        r#"{"method":"project_progress","client_request_id":"add","cancel":false}"#,
    );
    asked(
        ClientRequest::CheckProjectFolder(records::CheckProjectFolder { path: "/web".into() }),
        r#"{"method":"check_project_folder","path":"/web"}"#,
    );
    answered(
        ClientResponse::ProjectFolder(records::ProjectFolder {
            path: "/web".into(),
            has_address: false,
            state: None,
            github: None,
        }),
        r#"{"result":"project_folder","path":"/web","has_address":false}"#,
    );
    answered(
        ClientResponse::ProjectFolder(records::ProjectFolder {
            path: "/web".into(),
            has_address: false,
            state: Some(records::FolderState::OutsideGit),
            github: None,
        }),
        r#"{"result":"project_folder","path":"/web","has_address":false,"state":"outside_git"}"#,
    );
    answered(
        ClientResponse::ProjectAddition(records::ProjectAddition {
            steps: vec![records::RepositoryStep::Ready],
            prepared: vec![],
            added: Some("p".into()),
        }),
        r#"{"result":"project_addition","steps":[{"state":"ready"}],"added":"p"}"#,
    );
}

#[test]
fn adding_a_github_repository_to_an_existing_project_and_reporting_each_step_keep_their_form() {
    use records::RepositoryStep::{Checking, Cloning, Failed, Ready, Waiting};
    asked(
        ClientRequest::ProjectAdd(records::ProjectAdd {
            client_request_id: "more".into(),
            project: records::AddTo::Existing { id: "p".into() },
            repositories: vec![records::RepositoryChoice::Github { id: "R_web".into() }],
            clones: Some(protocol::model::CloneSettings { managed: false, folder: Some("/src".into()) }),
        }),
        concat!(
            r#"{"method":"project_add","client_request_id":"more","project":{"kind":"existing","id":"p"},"#,
            r#""repositories":[{"kind":"github","id":"R_web"}],"clones":{"managed":false,"folder":"/src"}}"#,
        ),
    );
    answered(
        ClientResponse::ProjectAddition(records::ProjectAddition {
            steps: vec![Waiting, Checking, Cloning, Ready, Failed { message: "No access".into() }],
            prepared: vec![],
            added: None,
        }),
        concat!(
            r#"{"result":"project_addition","steps":[{"state":"waiting"},{"state":"checking"},{"state":"cloning"},"#,
            r#"{"state":"ready"},{"state":"failed","message":"No access"}]}"#,
        ),
    );
}

#[test]
fn choosing_a_repository_for_models_and_a_workspace_keeps_both_ids() {
    use protocol::client::{admin, workspaces};

    asked(
        ClientRequest::ModelsFor(admin::ModelsFor {
            agent: protocol::model::AgentKind::Codex,
            target: admin::ModelTarget::Repository { project: "p".into(), repository: "r".into() },
            again: false,
        }),
        r#"{"method":"models_for","agent":"codex","target":{"repository":{"project":"p","repository":"r"}}}"#,
    );
    asked(
        ClientRequest::WorkspaceCreate(workspaces::WorkspaceCreate {
            project_id: "p".into(),
            repository_id: Some("r".into()),
            name: Some("ash".into()),
            base_ref: None,
            client_request_id: Some("q".into()),
            provider: Some("local".into()),
        }),
        r#"{"method":"workspace_create","repo_id":"p","repository_id":"r","name":"ash","base_ref":null,"client_request_id":"q","provider":"local"}"#,
    );
}

#[test]
fn a_project_provider_change_setup_and_log_keep_their_form() {
    use protocol::client::machines::{BuildLog, ChangeMachine, MachineChange, ReadBuildLog, StartImageSetup};
    asked(
        ClientRequest::ChangeMachine(ChangeMachine {
            project: "p".into(),
            provider: "vm".into(),
            expected: protocol::model::Rev::new(2),
            change: MachineChange::RollBack { image: "i".into() },
        }),
        r#"{"method":"change_machine","project":"p","provider":"vm","expected":2,"change":{"action":"roll_back","image":"i"}}"#,
    );
    asked(
        ClientRequest::ReadBuildLog(ReadBuildLog { project: "p".into(), image: "i".into() }),
        r#"{"method":"read_build_log","project":"p","image":"i"}"#,
    );
    asked(
        ClientRequest::StartImageSetup(StartImageSetup {
            project: "p".into(),
            provider: "vm".into(),
            client_request_id: "r".into(),
        }),
        r#"{"method":"start_image_setup","project":"p","provider":"vm","client_request_id":"r"}"#,
    );
    answered(ClientResponse::BuildLog(BuildLog { text: "ok".into() }), r#"{"result":"build_log","text":"ok"}"#);
}

#[test]
fn a_hub_provider_edit_and_a_project_preference_are_separate_requests() {
    use protocol::client::machines::{ChangeMachine, ChangeProvider, MachineChange, ProviderChange};
    use protocol::model::Rev;
    asked(
        ClientRequest::ChangeProvider(ChangeProvider {
            name: "sandbox".into(),
            expected: Some(Rev::new(7)),
            change: ProviderChange::MakeDefault,
        }),
        r#"{"method":"change_provider","name":"sandbox","expected":7,"change":{"action":"make_default"}}"#,
    );
    asked(
        ClientRequest::ChangeProvider(ChangeProvider {
            name: "sandbox".into(),
            expected: Some(Rev::new(7)),
            change: ProviderChange::Test,
        }),
        r#"{"method":"change_provider","name":"sandbox","expected":7,"change":{"action":"test"}}"#,
    );
    asked(
        ClientRequest::ChangeMachine(ChangeMachine {
            project: "p".into(),
            provider: "sandbox".into(),
            expected: Rev::new(8),
            change: MachineChange::Prefer { enabled: true },
        }),
        r#"{"method":"change_machine","project":"p","provider":"sandbox","expected":8,"change":{"action":"prefer","enabled":true}}"#,
    );
}

#[test]
fn the_owner_of_a_new_repository_names_the_account_that_can_create_it() {
    use protocol::client::github_repositories::{ListRepositoryOwners, RepositoryOwner, RepositoryOwners};
    asked(
        ClientRequest::ListRepositoryOwners(ListRepositoryOwners { include_github: true }),
        r#"{"method":"list_repository_owners","include_github":true}"#,
    );
    answered(
        ClientResponse::RepositoryOwners(RepositoryOwners {
            owners: vec![RepositoryOwner { account: "a".into(), login: "example".into(), internal: true }],
        }),
        r#"{"result":"repository_owners","owners":[{"account":"a","login":"example","internal":true}]}"#,
    );
}

#[test]
fn making_repositories_and_linking_a_folder_keep_their_forms() {
    use protocol::client::github_repositories::RepositoryVisibility;
    use records::{GithubTarget, NewGithub, RepositoryChoice};

    asked(
        ClientRequest::ProjectAdd(records::ProjectAdd {
            client_request_id: "make".into(),
            project: records::AddTo::New { name: "Docs".into() },
            repositories: vec![
                RepositoryChoice::NewLocal { name: "notes".into() },
                RepositoryChoice::NewGithub {
                    create: NewGithub {
                        account: "ada".into(),
                        repository: protocol::model::GithubRepositoryName::named("ada/docs"),
                        visibility: RepositoryVisibility::Private,
                    },
                },
                RepositoryChoice::SetUpFolder {
                    path: "/drafts".into(),
                    initialize: true,
                    repository: None,
                    github: Some(GithubTarget::Existing { id: "R_notes".into() }),
                },
            ],
            clones: None,
        }),
        concat!(
            r#"{"method":"project_add","client_request_id":"make","project":{"kind":"new","name":"Docs"},"#,
            r#""repositories":[{"kind":"new_local","name":"notes"},{"kind":"new_github","create":{"account":"ada","repository":"ada/docs","visibility":"private"}},"#,
            r#"{"kind":"set_up_folder","path":"/drafts","initialize":true,"github":{"kind":"existing","id":"R_notes"}}]}"#,
        ),
    );
}

#[test]
fn archiving_and_removing_repositories_name_the_revision_the_person_saw() {
    let expected = protocol::model::Rev::default();
    asked(
        ClientRequest::ChangeProject(records::ChangeProject {
            id: "p".into(),
            expected,
            change: records::ProjectChange::Archive { force: false },
        }),
        r#"{"method":"change_project","id":"p","expected":0,"change":{"kind":"archive","force":false}}"#,
    );
    asked(
        ClientRequest::ChangeArchive(records::ChangeArchive {
            id: "w".into(),
            expected,
            change: records::ArchiveChange::Restore { project: expected, repository: Some("r".into()) },
        }),
        r#"{"method":"change_archive","id":"w","expected":0,"change":{"kind":"restore","project":0,"repository":"r"}}"#,
    );
    asked(
        ClientRequest::ProjectAdd(records::ProjectAdd {
            client_request_id: "edit".into(),
            project: records::AddTo::Edit { id: "p".into(), expected, remove: vec!["r".into()], force: false },
            repositories: vec![],
            clones: None,
        }),
        r#"{"method":"project_add","client_request_id":"edit","project":{"kind":"edit","id":"p","expected":0,"remove":["r"],"force":false},"repositories":[]}"#,
    );
}

#[test]
fn scripts_belong_to_a_project_and_installations_belong_to_the_local_machine() {
    use protocol::client::machines::{ChooseLocalCli, MachineInfo, ReadMachineInfo, SaveWorkspaceScripts};
    use protocol::model::{AgentKind, Rev, WorkspaceScripts};
    asked(
        ClientRequest::SaveWorkspaceScripts(SaveWorkspaceScripts {
            project: "p".into(),
            expected: Rev::new(2),
            scripts: WorkspaceScripts { setup: "make".into(), archive: String::new() },
        }),
        r#"{"method":"save_workspace_scripts","project":"p","expected":2,"scripts":{"setup":"make","archive":""}}"#,
    );
    asked(ClientRequest::MachineInfo(ReadMachineInfo {}), r#"{"method":"machine_info"}"#);
    asked(
        ClientRequest::ChooseLocalCli(ChooseLocalCli {
            agent: AgentKind::Codex,
            source: protocol::model::CliSource::System,
        }),
        r#"{"method":"choose_local_cli","agent":"codex","source":"system"}"#,
    );
    answered(
        ClientResponse::MachineInfo(MachineInfo {
            hub: "h".into(),
            name: "Studio".into(),
            installations: vec![],
            logins: vec![],
        }),
        r#"{"result":"machine_info","hub":"h","name":"Studio","installations":[],"logins":[]}"#,
    );
}
