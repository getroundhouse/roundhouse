use std::time::Instant;

use protocol::client::projects::{Rename, RenameOutcome};
use protocol::model::Rev;

use crate::support::{TIMEOUT, TestDaemon};

#[test]
fn a_project_watch_reaches_the_revision_returned_by_rename() {
    let daemon = TestDaemon::start();
    let cli = daemon.client();
    let project = cli.repo_add(daemon.repo().to_str().unwrap()).unwrap();
    let app = daemon.hub();
    let watch = app.hub().watch_projects();
    let first = watch.wait_through(project.rev, Instant::now() + TIMEOUT).unwrap();
    assert_eq!(first.projects[0].id, project.id);
    let request = Rename { project: project.id, name: " Alpha ".into() };
    let RenameOutcome::Renamed(saved) = cli.send_project_rename(request).unwrap() else { panic!() };
    assert_eq!(saved.value, "Alpha");
    let latest = watch.wait_through(Rev::new(saved.revision), Instant::now() + TIMEOUT).unwrap();
    assert_eq!(latest.projects[0].name, saved.value);
}
