//! Each kind of record that once held a field a client of version 5 reads elsewhere or not at all, to the byte, as a
//! hub that leaves the fields out sends it. And what the hub of the build before sends of each, with the fields there.

use protocol::fixtures;
use protocol::model::{
    Account, AddressForm, GithubAccount, GithubApp, GithubAppId, GithubInstallation, GithubInstallationId,
    GithubRepositoryName, IssueNumber, Linking, ModelList, ModelListKey, ModelLookup, Project, PullRequestLink,
    PullRequestLinked, Records, RepoLink, RepoOrigin, RepoUrl, Rev, Workspace,
};

use crate::keeps_its_form;

const REPO: &str = concat!(
    r#"{"id":"r","name":"repo","origin":{"kind":"remote","url":"https://github.com/ada/roundhouse.git"},"#,
    r#""link":{"state":"linked","link":{"host":"github","id":"R_kgDOJbBqvw","by":"https"}},"#,
    r#""created_at_ms":1,"rev":2}"#,
);

const WORKSPACE: &str = concat!(
    r#"{"id":"w","repo_id":"r","name":"w","branch":"w","base_ref":null,"path":null,"status":"ready","#,
    r#""provider":"local","instance_id":"w","created_at_ms":0,"archived_at_ms":null,"user_active_at_ms":null,"#,
    r#""setup":{"state":"succeeded"},"port_base":55000,"rev":3,"title":null,"title_source":"first_line","#,
    r#""pull_request_link":{"repository":"o/r","number":7,"url":"https://github.com/o/r/pull/7"}}"#,
);

const ACCOUNT: &str = r#"{"id":"a","name":"Work","login_agent":null,"held_login":null,"used_at_ms":null,"rev":5}"#;

const GITHUB_ACCOUNT: &str = concat!(
    r#"{"id":"g","user":{"id":7},"held_login":{"how":"token","connected_at_ms":0,"ends_at_ms":null,"#,
    r#""needs_sign_in":false},"installation":{"app":9,"id":70,"on":{"id":2}},"rev":6}"#,
);

const GITHUB_APP: &str = r#"{"id":9,"rev":7}"#;

const MODEL_LIST: &str = concat!(
    r#"{"source":"preflight","agent":"codex","provider":"local","account":null,"lookup":{"state":"answered"},"#,
    r#""rev":8}"#,
);

const RECORDS: &str = concat!(
    r#"{"repos":[],"hub_settings":null,"accounts":[],"new_workspace_draft":null,"github_accounts":[],"#,
    r#""github_sign_ins":[],"github_apps":[],"rev":10}"#,
);

// As the hub of the build before sends each, with every such field filled from its observation for a client of
// version 4, written out by that build's types.

const REPO_FILLED: &str = concat!(
    r#"{"id":"r","name":"repo","path":"","origin":{"kind":"remote","#,
    r#""url":"https://github.com/ada/roundhouse.git"},"created_at_ms":1,"rev":2}"#,
);

const WORKSPACE_FILLED: &str = concat!(
    r#"{"id":"w","repo_id":"r","name":"w","branch":"w","base_ref":null,"path":null,"status":"ready","#,
    r#""provider":"local","instance_id":"w","created_at_ms":0,"archived_at_ms":null,"#,
    r#""user_active_at_ms":null,"setup":{"state":"succeeded"},"port_base":55000,"rev":3,"title":null,"#,
    r#""title_source":"first_line","pull_request_link":{"repository":"o/r","number":7,"#,
    r#""url":"https://github.com/o/r/pull/7","uncommitted":2},"branches":{"head":{"kind":"branch","#,
    r#""name":"w"},"had":[]},"worker_build":"0.1.900"}"#,
);

const ACCOUNT_FILLED: &str = concat!(
    r#"{"id":"a","model_provider":"anthropic","plan":"max","login":"claude.ai","email":"ada@example.com","#,
    r#""name":"Work","login_agent":null,"limits":[{"window":"five_hours","used_percent":40,"resets_at_ms":1,"#,
    r#""heard_at_ms":null}],"held_login":null,"used_at_ms":null,"rev":5}"#,
);

const GITHUB_ACCOUNT_FILLED: &str = concat!(
    r#"{"id":"g","user":{"id":7,"name":"ada"},"held_login":{"how":"token","connected_at_ms":0,"#,
    r#""ends_at_ms":null,"needs_sign_in":false},"installation":{"app":9,"id":70,"on":{"id":2,"#,
    r#""name":"example"}},"rev":6}"#,
);

const GITHUB_APP_FILLED: &str = concat!(
    r#"{"id":9,"slug":"ada-roundhouse","name":"Ada's Roundhouse","owner":{"id":1,"name":"ada"},"#,
    r#""bot":{"id":41,"name":"ada-roundhouse[bot]"},"rev":7}"#,
);

const MODEL_LIST_FILLED: &str = concat!(
    r#"{"source":"preflight","agent":"codex","provider":"local","account":null,"catalog":{"offered":[],"#,
    r#""default_model":"gpt-5"},"lookup":{"state":"answered"},"rev":8}"#,
);

const RECORDS_FILLED: &str = concat!(
    r#"{"repos":[],"workspaces":[{"id":"w","repo_id":"r","name":"w","branch":"w","base_ref":null,"#,
    r#""path":null,"status":"ready","provider":"local","instance_id":"w","created_at_ms":0,"#,
    r#""archived_at_ms":null,"user_active_at_ms":null,"setup":{"state":"succeeded"},"port_base":55000,"#,
    r#""rev":3,"title":null,"title_source":"first_line","pull_request_link":{"repository":"o/r","number":7,"#,
    r#""url":"https://github.com/o/r/pull/7","uncommitted":2},"branches":{"head":{"kind":"branch","#,
    r#""name":"w"},"had":[]},"worker_build":"0.1.900"}],"comments":[],"hub_settings":null,"#,
    r#""accounts":[],"new_workspace_draft":null,"github_accounts":[],"github_sign_ins":[],"#,
    r#""found_github_logins":[],"github_apps":[],"github_reach":[{"repo":"r","reach":{"state":"pushes","#,
    r#""repository":"example/project","username":"ada"},"answered_at_ms":0,"stale":false,"rev":2}],"#,
    r#""rev":10}"#,
);

fn repo() -> Project {
    let url = RepoUrl::try_from("https://github.com/ada/roundhouse.git".to_owned()).unwrap();
    let link = Linking::Linked { link: RepoLink::Github { id: "R_kgDOJbBqvw".into(), by: AddressForm::Https } };
    Project {
        archived_at_ms: None,
        id: "r".into(),
        name: "repo".into(),
        origin: RepoOrigin::Remote { url },
        link,
        created_at_ms: 1,
        rev: Rev::new(2),
        github_account: None,
        tool_servers: None,
        workspace_scripts: None,
        machines: std::collections::BTreeMap::new(),
        images: Vec::new(),
    }
}

fn workspace() -> Workspace {
    let link = PullRequestLink {
        review: None,
        repository: GithubRepositoryName::named("o/r"),
        number: IssueNumber::try_from(7).unwrap(),
        url: "https://github.com/o/r/pull/7".into(),
    };
    Workspace {
        pull_request_link: Some(PullRequestLinked { link: Some(link) }),
        rev: Rev::new(3),
        ..fixtures::workspace("w")
    }
}

fn account() -> Account {
    Account { name: Some("Work".into()), rev: Rev::new(5), ..fixtures::account("a") }
}

fn github_account() -> GithubAccount {
    let on = fixtures::github_user(2);
    let installation = GithubInstallation { app: GithubAppId::new(9), id: GithubInstallationId::new(70), on };
    let user = fixtures::github_user(7);
    GithubAccount { user, installation: Some(installation), rev: Rev::new(6), ..fixtures::github_account("g") }
}

fn github_app() -> GithubApp {
    GithubApp { rev: Rev::new(7), ..fixtures::github_app(9) }
}

fn model_list() -> ModelList {
    let key = ModelListKey::Preflight {
        agent: protocol::model::AgentKind::Codex,
        provider: "local".into(),
        account: None,
        cli_version: None,
    };
    ModelList { key, lookup: ModelLookup::Answered, rev: Rev::new(8) }
}

fn records() -> Records {
    Records { rev: Rev::new(10), ..Records::default() }
}

#[test]
fn each_record_keeps_its_form() {
    keeps_its_form(&repo(), REPO);
    keeps_its_form(&workspace(), WORKSPACE);
    keeps_its_form(&account(), ACCOUNT);
    keeps_its_form(&github_account(), GITHUB_ACCOUNT);
    keeps_its_form(&github_app(), GITHUB_APP);
    keeps_its_form(&model_list(), MODEL_LIST);
    keeps_its_form(&records(), RECORDS);
}

#[test]
fn a_record_the_hub_of_the_build_before_fills_reads_as_it_does_without_the_fields() {
    // That build's hub says nothing of links.
    assert_eq!(serde_json::from_str::<Project>(REPO_FILLED).unwrap(), Project { link: Linking::Unknown, ..repo() });
    assert_eq!(serde_json::from_str::<Workspace>(WORKSPACE_FILLED).unwrap(), workspace());
    assert_eq!(serde_json::from_str::<Account>(ACCOUNT_FILLED).unwrap(), account());
    assert_eq!(serde_json::from_str::<GithubAccount>(GITHUB_ACCOUNT_FILLED).unwrap(), github_account());
    assert_eq!(serde_json::from_str::<GithubApp>(GITHUB_APP_FILLED).unwrap(), github_app());
    assert_eq!(serde_json::from_str::<ModelList>(MODEL_LIST_FILLED).unwrap(), model_list());
    assert_eq!(serde_json::from_str::<Records>(RECORDS_FILLED).unwrap(), records());
}

#[test]
fn a_workspace_keeps_both_its_project_and_its_own_repository() {
    let workspace = Workspace { repository_id: Some("web".into()), ..workspace() };
    let line = WORKSPACE.replace(r#""repo_id":"r""#, r#""repo_id":"r","repository_id":"web""#);
    keeps_its_form(&workspace, &line);
}
