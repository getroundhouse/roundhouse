use protocol::client::HubNotice;
use protocol::frame;
use protocol::model::{AddressForm, GithubRepositoryName, Linking, Project, RepoLink, RepoOrigin, RepoUrl, Rev};
use protocol::worker::{ReadRepoUrl, RepoUrlReply, WorkerFrame, WorkerOutcome, WorkerRequest, WorkerResponse};

use super::keeps_its_form;
use super::worker_calls::{answered, asked};

fn roundhouse() -> RepoUrl {
    RepoUrl::try_from("https://github.com/ada/roundhouse.git".to_owned()).unwrap()
}

fn repo(origin: RepoOrigin) -> HubNotice {
    linked(origin, Linking::NoAddress)
}

fn linked(origin: RepoOrigin, link: Linking) -> HubNotice {
    HubNotice::Project(Project {
        archived_at_ms: None,
        id: "r".into(),
        name: "repo".into(),
        origin,
        link,
        created_at_ms: 1,
        rev: Rev::new(2),
        github_account: None,
        tool_servers: None,
        workspace_scripts: None,
        machines: std::collections::BTreeMap::new(),
        images: Vec::new(),
    })
}

#[test]
fn a_repository_keeps_its_form_wherever_it_is() {
    let url = r#""url":"https://github.com/ada/roundhouse.git""#;

    keeps_its_form(
        &repo(RepoOrigin::Checkout { path: "/repo".into() }),
        r#"{"notice":"repo","id":"r","name":"repo","origin":{"kind":"checkout","path":"/repo"},"link":{"state":"no_address"},"created_at_ms":1,"rev":2}"#,
    );
    keeps_its_form(
        &repo(RepoOrigin::Linked { path: "/repo".into(), url: roundhouse() }),
        &format!(
            r#"{{"notice":"repo","id":"r","name":"repo","origin":{{"kind":"linked","path":"/repo",{url}}},"link":{{"state":"no_address"}},"created_at_ms":1,"rev":2}}"#
        ),
    );
    keeps_its_form(
        &repo(RepoOrigin::Remote { url: roundhouse() }),
        &format!(
            r#"{{"notice":"repo","id":"r","name":"repo","origin":{{"kind":"remote",{url}}},"link":{{"state":"no_address"}},"created_at_ms":1,"rev":2}}"#
        ),
    );
}

#[test]
fn a_repository_from_a_hub_from_before_links_has_no_known_link() {
    let older = br#"{"notice":"repo","id":"r","name":"repo","origin":{"kind":"checkout","path":"/repo"},"created_at_ms":1,"rev":2}"#;

    let notice: HubNotice = frame::decode(older).unwrap();

    assert_eq!(notice, linked(RepoOrigin::Checkout { path: "/repo".into() }, Linking::Unknown));
}

#[test]
fn a_repositorys_link_keeps_its_form_of_each_kind() {
    let origin = || RepoOrigin::Linked { path: "/repo".into(), url: roundhouse() };
    let form = |link: &str| {
        format!(
            r#"{{"notice":"repo","id":"r","name":"repo","origin":{{"kind":"linked","path":"/repo","url":"https://github.com/ada/roundhouse.git"}},"link":{link},"created_at_ms":1,"rev":2}}"#
        )
    };
    let github = RepoLink::Github { id: "R_kgDOJbBqvw".into(), by: AddressForm::Ssh };
    let plain = RepoLink::Plain { url: roundhouse() };
    let not_linked = Linking::NotLinked { repository: GithubRepositoryName::named("ada/roundhouse") };

    keeps_its_form(
        &linked(origin(), Linking::Linked { link: github }),
        &form(r#"{"state":"linked","link":{"host":"github","id":"R_kgDOJbBqvw","by":"ssh"}}"#),
    );
    keeps_its_form(
        &linked(origin(), Linking::Linked { link: plain }),
        &form(r#"{"state":"linked","link":{"host":"plain","url":"https://github.com/ada/roundhouse.git"}}"#),
    );
    keeps_its_form(&linked(origin(), not_linked), &form(r#"{"state":"not_linked","repository":"ada/roundhouse"}"#));
}

#[test]
fn a_link_to_a_host_this_build_does_not_know_still_reads() {
    let newer = br#"{"notice":"repo","id":"r","name":"repo","origin":{"kind":"checkout","path":"/repo"},"link":{"state":"linked","link":{"host":"gitlab","id":7}},"created_at_ms":1,"rev":2}"#;
    let state = br#"{"notice":"repo","id":"r","name":"repo","origin":{"kind":"checkout","path":"/repo"},"link":{"state":"archived"},"created_at_ms":1,"rev":2}"#;

    let HubNotice::Project(newer) = frame::decode(newer).unwrap() else { panic!() };
    let HubNotice::Project(state) = frame::decode(state).unwrap() else { panic!() };

    assert_eq!(newer.link, Linking::Linked { link: RepoLink::Unknown });
    assert_eq!(state.link, Linking::Unknown);
}

#[test]
fn a_repository_somewhere_this_build_does_not_know_still_reads() {
    let newer = br#"{"notice":"repo","id":"r","name":"repo","origin":{"kind":"mirrored","from":"x"},"created_at_ms":1,"rev":2}"#;

    let notice: HubNotice = frame::decode(newer).unwrap();

    assert_eq!(notice, linked(RepoOrigin::Unknown, Linking::Unknown));
}

#[test]
fn reading_a_checkouts_address_keeps_its_form() {
    let reply = |url| WorkerResponse::RepoUrl(RepoUrlReply { url });

    asked(
        WorkerRequest::ReadRepoUrl(ReadRepoUrl { path: "/repo".into() }),
        r#"{"method":"read_repo_url","path":"/repo"}"#,
    );
    answered(reply(Some(roundhouse())), r#"{"result":"repo_url","url":"https://github.com/ada/roundhouse.git"}"#);
    answered(reply(None), r#"{"result":"repo_url","url":null}"#);
}

/// A worker of protocol 5 says where pushes from the checkout go, as `push`, or says none, as `null`, which the hub
/// skips, as it skips any field it doesn't know.
#[test]
fn a_reply_that_says_where_pushes_go_reads_as_its_address() {
    let line = |push: &str| {
        format!(
            r#"{{"frame":"reply","id":7,"response":{{"result":"repo_url","url":"https://github.com/ada/roundhouse.git","push":{push}}}}}"#
        )
    };
    let read = |line: String| frame::decode::<WorkerFrame>(line.as_bytes()).unwrap();

    for push in [r#""credential""#, r#""around""#, "null"] {
        let reply = WorkerResponse::RepoUrl(RepoUrlReply { url: Some(roundhouse()) });
        assert_eq!(read(line(push)), WorkerFrame::Reply { id: 7, outcome: WorkerOutcome::Response(reply) }, "{push}");
    }
}

/// A hub keeps no address with a credential, so one in a worker's reply fails that call without saying it.
#[test]
fn a_reply_whose_address_holds_a_credential_is_refused_by_its_call() {
    let line = br#"{"frame":"reply","id":7,"response":{"result":"repo_url","url":"https://ada:ghp_made_up@github.com/ada/roundhouse.git"}}"#;

    let read = frame::decode::<WorkerFrame>(line);

    let said = read.unwrap_err().to_string();
    assert!(!said.contains("ghp_made_up"), "{said}");
    assert_eq!(frame::reply_id(line), Some(7), "so the call it was for ends");
}

#[test]
fn a_clone_in_a_chosen_folder_keeps_its_form() {
    asked(
        WorkerRequest::CloneRepository(protocol::worker::CloneRepository {
            url: roundhouse(),
            path: "/src/roundhouse".into(),
        }),
        r#"{"method":"clone_repository","url":"https://github.com/ada/roundhouse.git","path":"/src/roundhouse"}"#,
    );
}

#[test]
fn a_hubs_list_and_feed_keep_repository_and_provider_records() {
    use protocol::model::{ConfiguredProvider, ProviderStatus, Records, Repository};

    let repo = Repository {
        id: "r".into(),
        project_id: "p".into(),
        name: "api-1".into(),
        detached: false,
        short_name: Some("api".into()),
        origin: RepoOrigin::Checkout { path: "/src/api".into() },
        link: Linking::NoAddress,
        rev: Rev::new(3),
    };
    let provider = ConfiguredProvider {
        settings: None,
        kind: None,
        name: "local".into(),
        is_default: true,
        status: ProviderStatus::Connected,
        rev: Rev::new(4),
    };
    let record = concat!(
        r#""id":"r","project_id":"p","name":"api-1","short_name":"api","origin":{"kind":"checkout","path":"/src/api"},"#,
        r#""link":{"state":"no_address"},"rev":3"#,
    );
    let local = r#""name":"local","is_default":true,"status":"connected","rev":4"#;
    keeps_its_form(&HubNotice::Repository(repo.clone()), &format!(r#"{{"notice":"repository",{record}}}"#));
    let list = Records { repositories: vec![repo], providers: vec![provider], ..Records::default() };
    keeps_its_form(
        &list,
        &format!(
            concat!(
                r#"{{"repos":[],"repositories":[{{{}}}],"workspaces":[],"sessions":[],"comments":[],"hub_settings":null,"#,
                r#""accounts":[],"new_workspace_draft":null,"github_accounts":[],"github_sign_ins":[],"github_apps":[],"#,
                r#""providers":[{{{}}}],"rev":0}}"#,
            ),
            record, local
        ),
    );
}

#[test]
fn inspecting_and_initializing_folders_keep_their_forms() {
    use protocol::worker::{InitRepository, InspectRepository, RepositoryDetails};

    asked(
        WorkerRequest::InspectRepository(InspectRepository { path: "/src/notes".into() }),
        r#"{"method":"inspect_repository","path":"/src/notes"}"#,
    );
    answered(
        WorkerResponse::RepositoryDetails(RepositoryDetails { url: None, empty: true }),
        r#"{"result":"repository_details","url":null,"empty":true}"#,
    );
    asked(
        WorkerRequest::InitRepository(InitRepository { path: "/src/notes".into(), existing: true }),
        r#"{"method":"init_repository","path":"/src/notes","existing":true}"#,
    );
}

#[test]
fn linking_a_folder_keeps_its_form() {
    asked(
        WorkerRequest::LinkRepository(protocol::worker::LinkRepository {
            path: "/src/notes".into(),
            url: "https://github.com/ada/notes".to_owned().try_into().unwrap(),
        }),
        r#"{"method":"link_repository","path":"/src/notes","url":"https://github.com/ada/notes"}"#,
    );
}
