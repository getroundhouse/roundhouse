use protocol::client::ErrorCode;
use protocol::client::project_tool_servers::ProjectToolServerAdd;
use protocol::client::tool_server_checks::{ToolServerCheck, ToolServerToCheck};
use protocol::client::tool_sign_ins::ToolSignInTo;
use protocol::model::Project;
use telemetry_sdk::testing::Logs;

use super::sign_ins::{GIVEN_AT_MS, as_first, granted};
use super::support::{add_to_project, named, refused, servers_in, with_key, with_neither};
use crate::store::{InProjects, Store};
use crate::tool_servers::ToolServers;

/// The servers a worker of `project`'s workspace is sent, each with the header its requests carry.
fn sent_to(servers: &ToolServers, project: &str) -> Vec<(String, Option<String>)> {
    let (theirs, as_sent) = servers.sent().borrow().to(&project.into());
    let theirs = theirs.servers.into_iter().map(|server| {
        let header = server.header.map(|header| format!("{}: {}", header.name.as_str(), header.value.as_str()));
        (server.id.to_string(), header)
    });
    let theirs: Vec<_> = theirs.collect();
    let ids: Vec<_> = theirs.iter().map(|(id, _)| id.as_str().into()).collect();
    assert_eq!(as_sent.ids(), ids.into_iter().collect(), "how a worker has each is of those it's sent");
    theirs
}

fn only(projects: &[&str]) -> InProjects {
    InProjects::only(projects.iter().copied())
}

fn with_projects(store: &Store, projects: &[&str]) {
    for project in projects {
        store
            .add_project(&(*project).into(), &format!("repo-{project}").into(), project, &format!("/{project}"), 0)
            .unwrap();
    }
}

fn projects_of(store: &Store, id: &str) -> InProjects {
    store.tool_server_in_projects(&id.into()).unwrap().unwrap().1
}

/// The servers each of the projects `r`, `r2` and `r3` lists.
fn listed(store: &Store) -> [String; 3] {
    ["r", "r2", "r3"].map(|project| {
        let project = store.get_project(&project.into()).unwrap();
        project.tool_servers.unwrap().iter().map(ToString::to_string).collect::<Vec<_>>().join(" ")
    })
}

fn ids(projects: &[Project]) -> Vec<&str> {
    projects.iter().map(|project| project.id.as_str()).collect()
}

#[test]
fn a_projects_workers_are_sent_the_servers_it_has_and_no_other_projects_key() {
    let dir = tempfile::tempdir().unwrap();
    let (servers, store) = servers_in(dir.path());
    with_projects(&store, &["r", "r2", "r3"]);
    let key = |key: &str| Some(format!("Authorization: Bearer {key}"));
    servers.add(with_key("every", "Docs", "Bearer everyones")).unwrap();
    add_to_project(&servers, "r", with_key("one", "Linear", "Bearer the-first")).unwrap();
    add_to_project(&servers, "r2", with_key("two", "Sentry", "Bearer of-two")).unwrap();
    let (every, one, two) = (
        ("every".to_string(), key("everyones")),
        ("one".to_string(), key("the-first")),
        ("two".to_string(), key("of-two")),
    );

    assert_eq!(sent_to(&servers, "r"), [every.clone(), one]);
    assert_eq!(sent_to(&servers, "r2"), [every.clone(), two.clone()]);
    assert_eq!(sent_to(&servers, "r3"), std::slice::from_ref(&every));
    assert_eq!(servers.sent_server(&"one".into(), &"r2".into()), None, "nor is it sent as its token is renewed");
    assert_eq!(projects_of(&store, "one"), only(&["r"]));

    servers.remove(&"one".into()).unwrap();

    assert_eq!(sent_to(&servers, "r"), std::slice::from_ref(&every));
    assert_eq!(sent_to(&servers, "r2"), [every, two]);
}

/// So the hub tells clients of those projects and of no other.
#[test]
fn each_change_says_which_projects_lists_it_changed_as_they_are_now() {
    let dir = tempfile::tempdir().unwrap();
    let (servers, store) = servers_in(dir.path());
    with_projects(&store, &["r", "r2", "r3"]);

    let for_every = servers.add(with_neither("every", "Docs")).unwrap();
    let for_one = add_to_project(&servers, "r", with_neither("one", "Linear")).unwrap();
    let renamed = servers.edit(named("one", "Sentry")).unwrap();
    let as_added = listed(&store);
    let removed = servers.remove(&"one".into()).unwrap();
    let removed_from_every = servers.remove(&"every".into()).unwrap();

    assert_eq!([ids(&for_every.projects), ids(&for_one.projects)], [vec!["r", "r2", "r3"], vec!["r"]]);
    assert_eq!(for_one.projects[0].tool_servers, Some(["every".into(), "one".into()].into()));
    assert_eq!(renamed.projects, vec![]);
    assert_eq!(as_added, ["every one", "every", "every"].map(str::to_string));
    assert_eq!([ids(&removed.projects), ids(&removed_from_every.projects)], [vec!["r"], vec!["r", "r2", "r3"]]);
    assert_eq!(listed(&store), [String::new(), String::new(), String::new()]);
    assert_eq!(removed.projects[0].tool_servers, Some(["every".into()].into()), "as it is without the server");
}

/// One of its ID is that server again, whichever project the request names.
#[test]
fn a_server_added_again_by_its_id_for_another_project_stays_where_it_was_and_sends_workers_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (servers, store) = servers_in(dir.path());
    with_projects(&store, &["r", "r2"]);
    add_to_project(&servers, "r", with_neither("t", "Docs")).unwrap();
    servers.add(with_neither("every", "Linear")).unwrap();
    let before = store.list_records().unwrap();
    let mut sent = servers.sent();
    sent.mark_unchanged();

    assert!(!add_to_project(&servers, "r2", with_neither("t", "Docs")).unwrap().changed);
    assert!(!add_to_project(&servers, "r", with_neither("every", "Linear")).unwrap().changed);
    assert!(!servers.add(with_neither("t", "Docs")).unwrap().changed);

    assert_eq!(store.list_records().unwrap(), before);
    assert_eq!((projects_of(&store, "t"), projects_of(&store, "every")), (only(&["r"]), InProjects::Every));
    assert!(!sent.has_changed().unwrap());
}

#[test]
fn a_server_for_a_project_the_hub_lacks_is_refused_as_its_added_and_as_its_signed_in_to() {
    let dir = tempfile::tempdir().unwrap();
    let (servers, store) = servers_in(dir.path());
    with_projects(&store, &["r"]);
    let before = store.list_records().unwrap();
    let to =
        ToolSignInTo::NewInProject { id: "n".into(), name: "Linear".into(), url: URL.into(), project: "gone".into() };

    assert_eq!(refused(add_to_project(&servers, "gone", with_neither("n", "Linear"))), ErrorCode::NotFound);
    assert_eq!(refused(servers.signing_in(to)), ErrorCode::NotFound);
    assert_eq!(store.list_records().unwrap(), before);
}

const URL: &str = "https://mcp.example.com/mcp";

/// Refused as it's added, checked, renamed and signed in to, and never between two that share no project.
#[test]
fn two_servers_have_one_name_only_while_no_project_has_both() {
    let dir = tempfile::tempdir().unwrap();
    let (servers, store) = servers_in(dir.path());
    with_projects(&store, &["r", "r2", "r3"]);
    let new = |id: &str, project: &str| ToolSignInTo::NewInProject {
        id: id.into(),
        name: "linear".into(),
        url: URL.into(),
        project: project.into(),
    };
    add_to_project(&servers, "r", with_neither("mine", "Linear")).unwrap();

    let elsewhere = add_to_project(&servers, "r2", with_key("theirs", "Linear", "Bearer made-up")).unwrap();
    add_to_project(&servers, "r", with_neither("docs", "Docs")).unwrap();
    let signing_in = servers.signing_in(new("third", "r3")).unwrap();

    assert!(elsewhere.changed);
    assert_eq!(refused(add_to_project(&servers, "r2", with_neither("n", "linear"))), ErrorCode::Conflict);
    let check = |project: &str| {
        let add = ProjectToolServerAdd { project: project.into(), add: with_neither("n", "linear") };
        servers.checking(ToolServerCheck { of: ToolServerToCheck::AddToProject(add) })
    };
    assert_eq!(refused(check("r2")), ErrorCode::Conflict, "a check refuses what a save would");
    assert!(check("r3").is_ok(), "{:?}", check("r3"));
    assert_eq!(refused(servers.add(with_neither("n", "Linear"))), ErrorCode::Conflict, "every project would have it");
    assert_eq!(refused(servers.signing_in(new("n", "r"))), ErrorCode::Conflict);
    assert_eq!(refused(servers.edit(named("docs", "LINEAR"))), ErrorCode::Conflict);
    // What it's kept with is checked again as the sign-in is finished, since the project may have a server of the name
    // by then.
    add_to_project(&servers, "r3", with_neither("since", "Linear")).unwrap();
    let keep = || servers.keep_sign_in("i".into(), &signing_in, as_first(granted("made-up")), GIVEN_AT_MS);
    assert_eq!(refused(keep()), ErrorCode::Conflict);
    servers.remove(&"since".into()).unwrap();
    let signed_in = keep().unwrap();
    assert_eq!((signed_in.server.name.as_str(), ids(&signed_in.projects)), ("linear", vec!["r3"]));
    assert_eq!(projects_of(&store, "third"), only(&["r3"]));
}

/// The log says which, and a change to another server sends workers nothing of it.
#[test]
fn a_server_whose_projects_only_a_newer_build_knows_is_sent_to_no_worker_and_keeps_its_name_from_every_other() {
    let logs = Logs::capture();
    let dir = tempfile::tempdir().unwrap();
    let (servers, store) = servers_in(dir.path());
    with_projects(&store, &["r"]);
    servers.add(with_key("newer", "Linear", "Bearer made-up")).unwrap();
    store.holding_writes().execute("UPDATE tool_servers SET projects = 'tagged'", []).unwrap();

    add_to_project(&servers, "r", with_neither("docs", "Docs")).unwrap();

    assert_eq!(sent_to(&servers, "r"), [("docs".to_string(), None)]);
    assert_eq!(refused(add_to_project(&servers, "r", with_neither("n", "linear"))), ErrorCode::Conflict);
    let said = logs.events().iter().any(|event| {
        event["event"] == "tool_servers.left_out"
            && event["fields"]["id"] == "newer"
            && event["fields"]["why"] == "only a newer build knows which projects have it"
    });
    assert!(said, "{}", logs.text());
}

#[test]
fn project_deletion_forgets_only_private_credentials_and_the_last_project_removes_a_shared_one() {
    use super::support::path;

    let dir = tempfile::tempdir().unwrap();
    let (servers, store) = servers_in(dir.path());
    with_projects(&store, &["r", "r2"]);
    let first = add_to_project(&servers, "r", with_key("one", "Docs", "Bearer first")).unwrap().server;
    let other = add_to_project(&servers, "r2", with_key("two", "Docs", "Bearer second")).unwrap().server;
    let shared = protocol::fixtures::tool_server("shared");
    servers.seed_server(&shared, Some(&["r".into(), "r2".into()])).unwrap();
    let first_file = path(dir.path(), &store, &first.id);
    let other_file = path(dir.path(), &store, &other.id);
    let shared_file = path(dir.path(), &store, &shared.id);
    let second_sent = sent_to(&servers, "r2");
    let project = store.get_project(&"r".into()).unwrap();
    let archived = store.set_archived(&project.id, project.rev, true).unwrap();
    assert!(servers.delete_project(&project.id, project.rev).is_err());
    assert!(first_file.is_file() && shared_file.is_file() && other_file.is_file());

    servers.delete_project(&project.id, archived.rev).unwrap();
    assert!(!first_file.exists());
    assert!(shared_file.is_file() && other_file.is_file());
    assert_eq!(sent_to(&servers, "r2"), second_sent);
    assert!(sent_to(&servers, "r").is_empty());
    assert_eq!(projects_of(&store, "shared"), only(&["r2"]));

    let remaining = store.get_project(&"r2".into()).unwrap();
    let archived = store.set_archived(&remaining.id, remaining.rev, true).unwrap();
    servers.delete_project(&remaining.id, archived.rev).unwrap();
    assert!(!shared_file.exists() && !other_file.exists());
}

#[test]
fn a_restart_after_project_deletion_finishes_removing_the_credential_file() {
    use std::sync::Arc;

    use super::support::path;

    let dir = tempfile::tempdir().unwrap();
    let (servers, store) = servers_in(dir.path());
    with_projects(&store, &["r"]);
    let server = add_to_project(&servers, "r", with_key("one", "Docs", "Bearer first")).unwrap().server;
    let file = path(dir.path(), &store, &server.id);
    let project = store.get_project(&"r".into()).unwrap();
    let archived = store.set_archived(&project.id, project.rev, true).unwrap();
    // Stop after the database commit, before the credential owner can remove the file.
    store.delete_project(&project.id, archived.rev).unwrap();
    drop(servers);
    drop(store);
    assert!(file.is_file());

    let reopened = Arc::new(Store::open(&dir.path().join("hub.db"), &dir.path().join("backups")).unwrap());
    let servers = ToolServers::new(Arc::clone(&reopened), dir.path());
    assert!(reopened.tool_server(&server.id).unwrap().is_none());
    assert!(sent_to(&servers, "r").is_empty());
    servers.tidy().unwrap();
    assert!(!file.exists());
}
