use protocol::client::HubNotice;
use protocol::frame;
use protocol::model::{AddressForm, GithubRepositoryName, Linking, Project, RepoLink, RepoOrigin, RepoUrl, Rev};

use super::keeps_its_form;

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
