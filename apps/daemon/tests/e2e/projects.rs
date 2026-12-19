use std::time::Instant;

use protocol::client::projects::{Rename, RenameOutcome};

use crate::support::{TIMEOUT, TestDaemon};

#[test]
fn a_project_watch_shows_the_saved_name_after_rename() {
    let daemon = TestDaemon::start();
    let cli = daemon.client();
    let project = cli.repo_add(daemon.repo().to_str().unwrap()).unwrap();
    let app = daemon.hub();
    let watch = app.hub().watch_projects();
    let first = watch.wait_through(project.rev, Instant::now() + TIMEOUT).unwrap();
    assert_eq!(first.projects[0].id, project.id);
    let request = Rename { project: project.id.clone(), name: " Alpha ".into() };

    assert_eq!(cli.send_project_rename(request).unwrap(), RenameOutcome::Renamed);

    let saved = cli.project_list().unwrap().into_iter().find(|p| p.id == project.id).unwrap();
    assert!(saved.rev > project.rev);
    assert_eq!(saved.name, "Alpha");
    let latest = watch.wait_through(saved.rev, Instant::now() + TIMEOUT).unwrap();
    assert_eq!(latest.projects[0].name, saved.name);
}
