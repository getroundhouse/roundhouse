use protocol::model::{
    ProjectId, Rev, ToolServer, ToolServerAuth, ToolServerId, ToolServerName, ToolServerUrl, ToolSignInStatus,
};

use super::*;
use crate::login_files::LoginFile;
use crate::store::tests::open_in;
use crate::store::{OneValue, Store, lock, older, schema};

fn renamed(store: &Store) -> ToolServer {
    renamed_as(store, "t", "Sentry")
}

fn renamed_as(store: &Store, id: &str, name: &str) -> ToolServer {
    let name = ToolServerName::stored(name.into());
    let editing = EditingToolServer { name: Some(&name), ..EditingToolServer::default() };
    store.edit_tool_server(&id.into(), &editing).unwrap().unwrap()
}

fn adding<'a>(server: &'a ToolServer, project: Option<&'a ProjectId>) -> AddingToolServer<'a> {
    let ToolServer { id, name, url, auth, .. } = server;
    AddingToolServer { id, name, url, auth, secret: None, project }
}

fn with_projects(store: &Store, projects: &[&str]) {
    for project in projects {
        store
            .add_project(&(*project).into(), &format!("repo-{project}").into(), project, &format!("/{project}"), 0)
            .unwrap();
    }
}

fn rows_of_projects(store: &Store) -> i64 {
    lock(&store.reader).query_row("SELECT count(*) FROM project_tool_servers", [], OneValue::read).unwrap()
}

/// What the project's record lists, and its revision.
fn listed(store: &Store, project: &str) -> (Vec<String>, Rev) {
    let project = store.get_project(&project.into()).unwrap();
    (project.tool_servers.unwrap().iter().map(ToString::to_string).collect(), project.rev)
}

fn projects_of(store: &Store, id: &ToolServerId) -> InProjects {
    store.tool_server_in_projects(id).unwrap().unwrap().1
}

fn only(projects: &[&str]) -> InProjects {
    InProjects::only(projects.iter().copied())
}

#[test]
fn a_tool_servers_record_gets_a_new_revision_as_its_added_edited_and_removed() {
    let dir = tempfile::tempdir().unwrap();
    let store = open_in(dir.path());
    with_projects(&store, &["r"]);
    let server = protocol::fixtures::tool_server("t");
    let id = &server.id;

    let added = store.add_tool_server(&adding(&server, Some(&"r".into()))).unwrap();
    let renamed = renamed(&store);
    let listed = store.list_records().unwrap().tool_servers;
    let removed = store.remove_tool_server(id).unwrap().unwrap();

    assert_eq!((&added.name, &added.url, &added.auth), (&server.name, &server.url, &server.auth));
    assert!(added.rev < renamed.rev && renamed.rev < removed, "{} {} {removed}", added.rev, renamed.rev);
    assert_eq!(listed, [renamed]);
    assert_eq!(store.tool_server(id).unwrap(), None);
    assert_eq!(store.remove_tool_server(id).unwrap(), None);
    assert_eq!(rows_of_projects(&store), 0, "a server that goes takes the rows of its projects");
}

#[test]
fn a_projects_record_lists_the_servers_it_has_and_gets_a_new_revision_only_as_they_change() {
    let dir = tempfile::tempdir().unwrap();
    let store = open_in(dir.path());
    with_projects(&store, &["r", "r2"]);
    let (every, one) = (protocol::fixtures::tool_server("every"), protocol::fixtures::tool_server("one"));
    let first = "r".into();
    let mut revs = [listed(&store, "r").1, listed(&store, "r2").1];
    // What each project lists after a change, and whether its revision moved.
    let mut after = |change: &dyn Fn()| {
        change();
        let now = [listed(&store, "r"), listed(&store, "r2")];
        let moved = [now[0].1 > revs[0], now[1].1 > revs[1]];
        revs = [now[0].1, now[1].1];
        (now.map(|(servers, _)| servers.join(" ")), moved)
    };

    let for_every = after(&|| drop(store.add_tool_server(&adding(&every, None)).unwrap()));
    let for_first = after(&|| drop(store.add_tool_server(&adding(&one, Some(&first))).unwrap()));
    let renamed = after(&|| drop(renamed_as(&store, "one", "Sentry")));
    let removed = after(&|| _ = store.remove_tool_server(&every.id).unwrap());
    let removed_from_one = after(&|| _ = store.remove_tool_server(&one.id).unwrap());

    let lists = |first: &str, second: &str, moved| ([first.to_string(), second.to_string()], moved);
    assert_eq!(for_every, lists("every", "every", [true, true]));
    assert_eq!(for_first, lists("every one", "every", [true, false]));
    assert_eq!(renamed, lists("every one", "every", [false, false]));
    assert_eq!(removed, lists("one", "", [true, true]));
    assert_eq!(
        removed_from_one,
        lists("", "", [true, false]),
        "a server that goes is off the list of the one that had it"
    );
}

#[test]
fn upgrading_from_before_projects_had_their_servers_removes_the_old_servers() {
    let dir = tempfile::tempdir().unwrap();
    let rows = r#"
        INSERT INTO repos (id, name, path, created_at_ms) VALUES ('r2', 'other', '/other', 0);
        INSERT INTO tool_servers (id, name, url, auth) VALUES ('t', 'Docs', 'https://example.com', '{"kind":"neither"}');
    "#;

    let store = older::store_from_before(dir.path(), schema::BEFORE_PROJECT_TOOL_SERVERS, rows);

    assert_eq!(store.tool_server(&"t".into()).unwrap(), None);
    assert!(listed(&store, "r").0.is_empty() && listed(&store, "r2").0.is_empty());
}

#[test]
fn upgrading_a_hub_with_one_project_keeps_only_its_project_server() {
    let dir = tempfile::tempdir().unwrap();
    let secrets = dir.path().join("tool-servers");
    std::fs::create_dir(&secrets).unwrap();
    let [key, login, kept] = std::array::from_fn(|_| LoginFile::new());
    for file in [&key, &login, &kept] {
        std::fs::write(secrets.join(file.as_str()), r#"{"format":"key","key":"Bearer made-up"}"#).unwrap();
    }
    let path = dir.path().join("hub.db");
    let mut conn = schema::open_connection(&path).unwrap();
    schema::migrate_to(&mut conn, None, schema::BEFORE_REMOVING_GLOBAL_SERVERS).unwrap();
    conn.execute("INSERT INTO projects (id, name, created_at_ms) VALUES ('r', 'project', 0)", []).unwrap();
    conn.execute(
        r#"INSERT INTO tool_servers (id, name, url, auth, projects, secret_file) VALUES
            ('g', 'Global', 'https://example.com', '{"kind":"key","header":"Authorization"}', 'every', ?),
            ('s', 'Login', 'https://example.com', '{"kind":"sign_in","status":"works"}', 'every', ?),
            ('p', 'Local', 'https://example.com', '{"kind":"key","header":"Authorization"}', 'only', ?)"#,
        [key.as_str(), login.as_str(), kept.as_str()],
    )
    .unwrap();
    conn.execute("INSERT INTO project_tool_servers (project_id, server_id) VALUES ('r', 'p')", []).unwrap();
    let before: i64 = conn.query_row("SELECT rev FROM projects WHERE id = 'r'", [], OneValue::read).unwrap();
    drop(conn);
    let store = std::sync::Arc::new(Store::open(&path, &dir.path().join("backups")).unwrap());
    crate::tool_servers::ToolServers::new(store.clone(), dir.path()).tidy().unwrap();

    assert!(!secrets.join(key.as_str()).exists() && !secrets.join(login.as_str()).exists());
    assert!(secrets.join(kept.as_str()).is_file());
    let after: i64 =
        lock(&store.reader).query_row("SELECT rev FROM projects WHERE id = 'r'", [], OneValue::read).unwrap();
    assert!(after > before);
    assert_eq!(store.tool_server(&"g".into()).unwrap(), None);
    assert_eq!(store.tool_server(&"s".into()).unwrap(), None);
    assert_eq!(projects_of(&store, &"p".into()), only(&["r"]));
    assert_eq!(listed(&store, "r").0, ["p"]);
}

/// No request removes a project yet, so its row is deleted here.
#[test]
fn a_project_that_goes_takes_its_rows_and_one_the_hub_lacks_is_given_no_server() {
    let dir = tempfile::tempdir().unwrap();
    let store = open_in(dir.path());
    with_projects(&store, &["r", "r2"]);
    let (server, another) = (protocol::fixtures::tool_server("t"), protocol::fixtures::tool_server("u"));
    store.add_tool_server(&adding(&server, Some(&"r2".into()))).unwrap();
    let first = projects_of(&store, &server.id);

    lock(&store.writer).execute("DELETE FROM projects WHERE id = 'r2'", []).unwrap();
    let to_none = store.add_tool_server(&adding(&another, Some(&"gone".into())));

    assert_eq!([first, projects_of(&store, &server.id)], [only(&["r2"]), only(&[])]);
    assert_eq!(rows_of_projects(&store), 0);
    assert!(to_none.is_err(), "{to_none:?}");
    assert_eq!(store.tool_server(&another.id).unwrap(), None, "nothing of it is kept");
}

#[test]
fn a_way_of_knowing_the_person_and_projects_from_a_newer_build_are_unknown_and_kept_as_they_are() {
    let dir = tempfile::tempdir().unwrap();
    let store = open_in(dir.path());
    let (newer, tagged) = (r#"{"kind":"passkey","made_up":1}"#, "tagged");
    let insert = "INSERT INTO tool_servers (id, name, url, auth, projects)
        VALUES ('t', 'Docs', 'https://example.com', ?, ?)";
    with_projects(&store, &["r"]);
    lock(&store.writer).execute(insert, [newer, tagged]).unwrap();
    let row = "INSERT INTO project_tool_servers (project_id, server_id) VALUES ('r', 't')";
    lock(&store.writer).execute(row, []).unwrap();

    let renamed = renamed(&store);

    assert_eq!(renamed.auth, ToolServerAuth::Unknown);
    assert_eq!(projects_of(&store, &"t".into()), InProjects::Unknown);
    assert_eq!(listed(&store, "r").0, Vec::<String>::new(), "no project lists it, whatever rows the newer build left");
    let kept = |column: &str| -> String {
        let select = format!("SELECT {column} FROM tool_servers");
        lock(&store.reader).query_row(&select, [], OneValue::read).unwrap()
    };
    assert_eq!((kept("auth"), kept("projects")), (newer.to_string(), tagged.to_string()));
}

#[test]
fn an_edit_is_written_whole_and_leaves_the_file_its_secret_is_in_unless_that_changes() {
    let dir = tempfile::tempdir().unwrap();
    let store = open_in(dir.path());
    let ToolServer { id, name, url, auth, .. } = protocol::fixtures::tool_server("t");
    let (first, second) = (LoginFile::new(), LoginFile::new());
    store
        .add_tool_server(&AddingToolServer {
            id: &id,
            name: &name,
            url: &url,
            auth: &auth,
            secret: Some(&first),
            project: None,
        })
        .unwrap();
    let kept = || store.tool_server(&id).unwrap().unwrap();

    renamed(&store);
    let of_the_name = kept();
    let neither = ToolServerAuth::Neither;
    let known_by =
        |secret| EditingToolServer { known_by: Some(KnownBy { auth: &neither, secret }), ..Default::default() };
    let elsewhere = ToolServerUrl::stored("https://example.com".into());
    store.edit_tool_server(&id, &EditingToolServer { url: Some(&elsewhere), ..known_by(Some(&second)) }).unwrap();
    let of_all_else = kept();
    store.edit_tool_server(&id, &known_by(None)).unwrap();

    assert_eq!((of_the_name.0.name.as_str(), of_the_name.0.auth, of_the_name.1), ("Sentry", auth, Some(first)));
    let (server, file) = of_all_else;
    assert_eq!(
        (server.name.as_str(), server.url, server.auth, file),
        ("Sentry", elsewhere, neither.clone(), Some(second.clone()))
    );
    assert_eq!(kept().1, None);
    assert_eq!(store.edit_tool_server(&"gone".into(), &known_by(None)).unwrap(), None);
}

#[test]
fn a_sign_in_to_a_removed_server_leaves_no_registration() {
    let dir = tempfile::tempdir().unwrap();
    let store = open_in(dir.path());
    with_projects(&store, &["r"]);
    let project = "r".into();
    let registration = protocol::client::mcp_oauth::Registration {
        issuer: "https://issuer.example".into(),
        client_id: "office".into(),
    };
    let binding = Binding::New { project: &project, registration: &registration, name: "Office", file: None };
    let auth = ToolServerAuth::SignIn { status: ToolSignInStatus::Works };
    let file = LoginFile::new();
    let known_by = Some(KnownBy { auth: &auth, secret: Some(&file) });
    let edit = EditingToolServer { known_by, ..Default::default() };
    let result = store.edit_with_client(&"gone".into(), &edit, Some(&binding));
    assert!(store.oauth_clients(&project).unwrap().is_empty());
    assert!(matches!(result, Err(crate::store::StoreError::Database(rusqlite::Error::QueryReturnedNoRows))));
}
