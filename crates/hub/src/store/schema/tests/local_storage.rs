use protocol::provider::WorkerEnvironment;
use protocol::worker::RepoSource;

use super::super::before::BEFORE_LOCAL_STORAGE;
use super::super::{migrate_to, open_connection};
use crate::store::{Store, WorkspacePlacement};

#[test]
fn a_project_clone_from_before_local_storage_stays_with_the_hub() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("hub.db");
    let mut conn = open_connection(&path).unwrap();
    migrate_to(&mut conn, None, BEFORE_LOCAL_STORAGE).unwrap();
    conn.execute_batch(
        r#"INSERT INTO projects (id,name,created_at_ms) VALUES ('r','site',0);
           INSERT INTO repositories (id,project_id,position,name,path) VALUES ('web','r',0,'web','/web');
           INSERT INTO workspaces (id,project_id,repository_id,name,branch,status,provider,instance_id,created_at_ms,repo_source)
               VALUES ('w','r','web','ash','ash','archived','local','w',0,
                   '{"kind":"project_clone","project_id":"r","url":"old"}');"#,
    ).unwrap();
    drop(conn);
    let store = Store::open(&path, &dir.path().join("backups")).unwrap();
    store.register_providers(&["local"]).unwrap();
    let legacy = dir.path().join("hub/clones");
    let storage = dir.path().join("drive");
    let workspaces = storage.join("custom-name");
    store.local_defaults(&workspaces).unwrap();
    assert!(crate::local_storage::for_worker(&store, &"w".into(), &legacy).unwrap().is_none());
    let start = |name: &str| {
        let workspace = protocol::fixtures::workspace(name);
        let placement = WorkspacePlacement {
            source: RepoSource::ProjectClone { project_id: "r".into(), url: name.into() },
            environment: WorkerEnvironment::HUB_MACHINE,
        };
        store.insert_workspace(&workspace, &placement, None).unwrap().unwrap();
        crate::local_storage::for_worker(&store, &workspace.instance_id, &legacy).unwrap().unwrap()
    };
    let old = start("old");
    assert_eq!(old.clones, legacy);
    assert_eq!(old.workspaces, workspaces);
    assert_eq!(old.temporary, storage.join("tmp"));
    let new = start("new");
    assert_eq!(new.clones, storage.join("clones"));

    // A previous build could have deleted the last workspace without deleting the project or clone.
    let orphan =
        legacy.join(private_files::managed_clones::project("r")).join(private_files::managed_clones::name("orphan"));
    std::fs::create_dir_all(&orphan).unwrap();
    assert_eq!(start("orphan").clones, legacy);
}
