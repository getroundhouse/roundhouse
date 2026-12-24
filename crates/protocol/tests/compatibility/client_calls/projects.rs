use protocol::client::{ClientRequest, ClientResponse, records};

use super::{answered, asked};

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
fn archiving_names_the_revision_the_person_saw() {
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
