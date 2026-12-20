use std::fs;

use protocol::event::{AgentTask, TaskKind};

use super::super::*;
use super::older::older_database;
use crate::store::backup::files_in;
use crate::store::tests::store_with_session;
use crate::store::{ByColumn, Columns, OneValue, Store, WorkspacePlacement, columns};

#[test]
fn an_older_database_is_copied_with_what_its_wal_holds_before_it_migrates() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hub.db");
    let backups = dir.path().join("backups");
    let _older = older_database(&path, &backups, STARTS_AT.migrations);

    migrate(&mut open_connection(&path).unwrap(), Some(&backups)).unwrap();

    let saved = files_in(&backups);
    assert_eq!(saved.len(), 1, "got {saved:?}");
    let copy = Connection::open(backups.join(&saved[0])).unwrap();
    assert_eq!(schema_version(&copy).unwrap(), STARTS_AT.migrations);
    let repo: String = copy.query_row("SELECT name FROM repos", [], OneValue::read).unwrap();
    assert_eq!(repo, "repo");
    assert_eq!(schema_version(&open_connection(&path).unwrap()).unwrap(), KNOWN);
}

#[test]
fn a_base_image_keeps_the_commit_of_its_original_repository() {
    let dir = tempfile::tempdir().unwrap();
    let backups = dir.path().join("backups");
    let mut conn = older_database(&dir.path().join("hub.db"), &backups, BEFORE_REPOSITORIES);
    conn.execute_batch(
        "INSERT INTO instances (id, provider, stage, created_at_ms)
             VALUES ('built', 'local', 'ready', 0), ('building', 'local', 'creating', 1);
         INSERT INTO base_images (instance_id, repo_id, commit_id, built_at_ms)
             VALUES ('built', 'r', 'abc', 1), ('building', 'r', NULL, NULL);",
    )
    .unwrap();

    migrate(&mut conn, Some(&backups)).unwrap();

    let commits = |id: &str| {
        conn.query_row(
            "SELECT commits FROM base_images WHERE project_id = 'r' AND instance_id = ?",
            [id],
            OneValue::read::<Option<String>>,
        )
        .unwrap()
    };
    let repo =
        conn.query_row("SELECT id FROM repositories WHERE project_id = 'r'", [], OneValue::read::<String>).unwrap();
    assert_ne!(repo, "r");
    assert_eq!(commits("built").unwrap(), serde_json::json!({(repo): "abc"}).to_string());
    assert_eq!(commits("building"), None);
}

#[test]
fn separating_ids_preserves_the_selected_repository_and_every_commit_in_an_existing_project() {
    let dir = tempfile::tempdir().unwrap();
    let mut conn = open_connection(&dir.path().join("hub.db")).unwrap();
    migrate_to(&mut conn, None, BEFORE_INDEPENDENT_IDS).unwrap();
    conn.execute_batch(
        r#"INSERT INTO projects (id,name,created_at_ms) VALUES ('p','site',0);
           INSERT INTO repositories (id,project_id,position,name,path)
               VALUES ('p','p',0,'web','/web'), ('api','p',1,'api','/api');
           INSERT INTO workspaces (id,repo_id,repository_id,name,branch,status,provider,instance_id,created_at_ms)
               VALUES ('w','p','p','ash','ash','ready','local','w',0),
                      ('other','p','api','elm','elm','ready','local','other',0);
           INSERT INTO instances (id,provider,stage,created_at_ms) VALUES ('image','local','ready',0);
           INSERT INTO base_images (instance_id,project_id,commits,built_at_ms)
               VALUES ('image','p','{"p":"aaa","api":"bbb"}',0);
           UPDATE new_workspace_draft SET draft = '{"repo_id":"p","repository_id":"p","text":"keep"}';"#,
    )
    .unwrap();

    migrate(&mut conn, None).unwrap();

    let read = |sql| conn.query_row(sql, [], OneValue::read::<String>).unwrap();
    let repo = read("SELECT id FROM repositories WHERE project_id = 'p' AND position = 0");
    assert_ne!(repo, "p");
    assert_eq!(read("SELECT repository_id FROM workspaces WHERE id = 'w' AND project_id = 'p'"), repo);
    assert_eq!(read("SELECT repository_id FROM workspaces WHERE id = 'other'"), "api");
    let json = |sql| serde_json::from_str::<serde_json::Value>(&read(sql)).unwrap();
    assert_eq!(json("SELECT commits FROM base_images"), serde_json::json!({(repo.clone()): "aaa", "api":"bbb"}));
    assert_eq!(
        json("SELECT draft FROM new_workspace_draft"),
        serde_json::json!({"repo_id":"p","repository_id":repo,"text":"keep"})
    );
    assert!(!conn.prepare("PRAGMA foreign_key_check").unwrap().exists([]).unwrap());
}

#[test]
fn a_new_database_isnt_copied() {
    let dir = tempfile::tempdir().unwrap();
    let backups = dir.path().join("backups");

    migrate(&mut open_connection(&dir.path().join("hub.db")).unwrap(), Some(&backups)).unwrap();

    assert_eq!(files_in(&backups), Vec::<String>::new());
}

#[test]
fn an_up_to_date_database_isnt_copied() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hub.db");
    let backups = dir.path().join("backups");
    let _current = older_database(&path, &backups, KNOWN);

    migrate(&mut open_connection(&path).unwrap(), Some(&backups)).unwrap();

    assert_eq!(files_in(&backups), Vec::<String>::new());
}

#[test]
fn a_database_that_cant_be_copied_isnt_migrated() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hub.db");
    let backups = dir.path().join("backups");
    let older = older_database(&path, &backups, STARTS_AT.migrations);
    // A file where the directory goes, which stops root as well as anyone else.
    fs::write(&backups, "").unwrap();

    let result = migrate(&mut open_connection(&path).unwrap(), Some(&backups));

    assert!(matches!(result, Err(StoreError::Backup { .. })), "got {result:?}");
    assert_eq!(schema_version(&older).unwrap(), STARTS_AT.migrations);
}

/// Each start after the failure copies the half-migrated database again.
#[test]
fn retrying_an_update_that_stops_part_way_keeps_the_copy_from_before_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hub.db");
    let backups = dir.path().join("backups");
    let _current = older_database(&path, &backups, KNOWN);
    let update = [MIGRATIONS, &[Migration::Sql("CREATE TABLE fifth (a)"), Migration::Sql("NOT SQL")]].concat();

    let attempts = Vec::from_fn(4, |_| migrate_through(&mut open_connection(&path).unwrap(), Some(&backups), &update));

    assert!(attempts.iter().all(|attempt| matches!(attempt, Err(StoreError::Database(_)))), "got {attempts:?}");
    let mut versions: Vec<usize> = files_in(&backups)
        .iter()
        .map(|copy| schema_version(&Connection::open(backups.join(copy)).unwrap()).unwrap())
        .collect();
    versions.sort_unstable();
    assert_eq!(versions, [KNOWN, KNOWN + 1]);
}

/// Every change to it comes with its status today, which moves the revision anyway, so this writes only
/// `background_tasks`.
#[test]
fn writing_whats_running_in_the_background_gives_the_session_a_newer_revision() {
    let dir = tempfile::tempdir().unwrap();
    let store = store_with_session(dir.path());
    let before = store.get_session(&"s".into()).unwrap().session.rev;
    let task = AgentTask { description: Some("Run the tests".into()), ..AgentTask::new("t", TaskKind::Monitor) };
    let listed = serde_json::to_string(&[&task]).unwrap();
    store.writer.lock().execute("UPDATE sessions SET background_tasks = ? WHERE id = 's'", [listed]).unwrap();
    let after = store.get_session(&"s".into()).unwrap().session;
    assert!(after.rev > before, "{} isn't past {before}", after.rev);
    assert_eq!(after.background_tasks, [task]);
}

columns! {
    struct NameColumns { id, name }
}

/// Renames every repository by reading and writing its row, as a migration in Rust can where SQL couldn't say how.
fn renaming(tx: &rusqlite::Transaction<'_>) -> Result<(), StoreError> {
    let c = NameColumns::at(0);
    let names: Vec<(String, String)> = tx
        .prepare(&format!("SELECT {} FROM projects", NameColumns::LIST))?
        .query_map([], |row| Ok((row.at(c.id)?, row.at(c.name)?)))?
        .collect::<Result<_, _>>()?;
    for (id, name) in names {
        tx.execute("UPDATE projects SET name = ?1 WHERE id = ?2", (name.to_uppercase(), id))?;
    }
    Ok(())
}

/// Fails once it has changed something, which its transaction takes back.
fn failing(tx: &rusqlite::Transaction<'_>) -> Result<(), StoreError> {
    renaming(tx)?;
    Err(StoreError::NotFound { kind: "a repo", id: "r".into() })
}

#[test]
fn a_migration_in_rust_runs_in_its_place_and_one_that_fails_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hub.db");
    let backups = dir.path().join("backups");
    let _current = older_database(&path, &backups, KNOWN);
    let name = |conn: &Connection| conn.query_row("SELECT name FROM projects", [], OneValue::read::<String>).unwrap();

    let failed = [MIGRATIONS, &[Migration::Rust(failing)]].concat();
    let result = migrate_through(&mut open_connection(&path).unwrap(), Some(&backups), &failed);
    let after_failing =
        (schema_version(&open_connection(&path).unwrap()).unwrap(), name(&open_connection(&path).unwrap()));
    let update = [MIGRATIONS, &[Migration::Rust(renaming), Migration::Sql("CREATE TABLE after (a)")]].concat();
    migrate_through(&mut open_connection(&path).unwrap(), Some(&backups), &update).unwrap();

    assert!(matches!(result, Err(StoreError::NotFound { .. })), "got {result:?}");
    assert_eq!(after_failing, (KNOWN, "repo".to_string()), "nothing it changed is kept");
    let conn = open_connection(&path).unwrap();
    assert_eq!((schema_version(&conn).unwrap(), name(&conn)), (KNOWN + 2, "REPO".to_string()));
}

#[test]
fn workspaces_from_before_placement_migrate_to_their_repos_checkout_without_moving_rev() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hub.db");
    let backups = dir.path().join("backups");
    let before_rev: u64 = {
        let conn = older_database(&path, &backups, BEFORE_WORKSPACE_PLACEMENT);
        conn.execute(
            "INSERT INTO workspaces (id, repo_id, name, branch, status, provider, instance_id, created_at_ms)
             VALUES ('w', 'r', 'alder', 'alder/start', 'ready', 'local', 'w', 0)",
            [],
        )
        .unwrap();
        conn.query_row("SELECT rev FROM workspaces WHERE id = 'w'", [], OneValue::read).unwrap()
    };

    let store = Store::open(&path, &backups).unwrap();

    assert_eq!(store.workspace_placement(&"w".into()).unwrap(), WorkspacePlacement::local_checkout("/repo"));
    assert_eq!(
        store.get_workspace(&"w".into()).unwrap().rev,
        protocol::model::Rev::new(before_rev),
        "internal columns don't move rev"
    );
}

/// What GitHub's profile of its user said goes too, with every other account's.
#[test]
fn a_github_account_disconnected_before_removal_is_removed_and_as_the_default_but_an_installation_isnt() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hub.db");
    let backups = dir.path().join("backups");
    {
        let conn = older_database(&path, &backups, BEFORE_GITHUB_ACCOUNT_REMOVAL);
        conn.execute_batch(
            "INSERT INTO github_accounts (id, user_id, username) VALUES ('gone', 7, 'ada');
             INSERT INTO github_accounts (id, user_id, username, app_id, installation_id, installed_on_id, installed_on)
                 VALUES ('installed', 9, 'ada-roundhouse[bot]', 1, 2, 7, 'ada');
             INSERT INTO github_accounts (id, user_id, username, login_kind, login_file, login_connected_at_ms)
                 VALUES ('held', 8, 'grace', 'token', 'a-file', 0);
             INSERT INTO github_profiles (account_id, read_at_ms) VALUES ('gone', 0), ('held', 0);
             UPDATE hub_settings SET github_account_id = 'gone';",
        )
        .unwrap();
    }

    let store = Store::open(&path, &backups).unwrap();

    let ids = store.list_records().unwrap().github_accounts.into_iter().map(|account| account.id.to_string());
    assert_eq!(ids.collect::<Vec<_>>(), ["installed", "held"]);
    assert_eq!(store.hub_settings().unwrap().github.and_then(|github| github.account), None);
}

#[test]
fn existing_workspaces_and_machines_keep_their_providers_even_without_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut conn = open_connection(&dir.path().join("hub.db")).unwrap();
    migrate_to(&mut conn, None, BEFORE_AUTO_UPDATE).unwrap();
    conn.execute_batch(
        "INSERT INTO projects (id,name,created_at_ms) VALUES ('p','site',0);
         INSERT INTO repositories (id,project_id,position,name,path) VALUES ('repo','p',0,'web','/web');
         INSERT INTO workspaces (id,project_id,repository_id,name,branch,status,provider,instance_id,created_at_ms)
             VALUES ('w','p','repo','ash','ash','ready','remote','w',0);
         INSERT INTO instances (id,provider,stage,created_at_ms) VALUES ('image','cluster','ready',0);",
    )
    .unwrap();
    migrate(&mut conn, None).unwrap();
    for id in ["remote", "cluster"] {
        let error = conn.execute("DELETE FROM machine_providers WHERE id=?", [id]).unwrap_err();
        assert_eq!(error.sqlite_error().unwrap().extended_code, rusqlite::ffi::SQLITE_CONSTRAINT_FOREIGNKEY);
    }
}

#[test]
fn workspace_scripts_start_empty_even_when_two_providers_had_the_same_commands() {
    let dir = tempfile::tempdir().unwrap();
    let mut db = open_connection(&dir.path().join("hub.db")).unwrap();
    migrate_to(&mut db, None, BEFORE_WORKSPACE_SCRIPTS).unwrap();
    db.execute_batch(
        r#"
        INSERT INTO projects(id,name,created_at_ms) VALUES ('p','repo',0);
        INSERT OR IGNORE INTO machine_providers(id) VALUES ('local'),('vm');
        INSERT INTO project_machines VALUES
           ('p','local','{"setup":"start","archive":"stop"}'),
           ('p','vm','{"setup":"start","archive":"stop","image":"build","preset":"large","preferred":true}');
    "#,
    )
    .unwrap();
    migrate(&mut db, None).unwrap();
    let saved: String =
        db.query_row("SELECT workspace_scripts FROM projects WHERE id='p'", [], OneValue::read).unwrap();
    assert_eq!(saved, "{}");
    let settings = |provider: &str| {
        db.query_row(
            "SELECT settings FROM project_machines WHERE project_id='p' AND provider=?",
            [provider],
            OneValue::read::<String>,
        )
        .unwrap()
    };
    assert_eq!(settings("local"), "{}");
    assert_eq!(settings("vm"), r#"{"image":"build","preset":"large","preferred":true}"#);
}
