use std::time::Instant;

use protocol::client::projects::{ProjectsClient, Rename, RenameOutcome};

use crate::support::{TIMEOUT, TestDaemon};

#[test]
fn a_project_watch_shows_the_saved_name_after_rename() {
    let daemon = TestDaemon::start();
    let cli = daemon.client();
    let project = test_hub::add_checkout(&cli, &daemon.repo());
    let app = daemon.hub();
    let watch = client_core::ListWatch::new(app.hub().client::<ProjectsClient>().summaries());
    let first = watch.wait_through(project.rev, Instant::now() + TIMEOUT).unwrap();
    assert_eq!(first.projects[0].id, project.id);
    let request = Rename { project: project.id.clone(), name: " Alpha ".into() };

    assert_eq!(cli.send(|api: ProjectsClient| api.rename(request)).wait(), Ok(RenameOutcome::Renamed));

    let saved = cli.records().unwrap().projects.into_iter().find(|p| p.id == project.id).unwrap();
    assert!(saved.rev > project.rev);
    assert_eq!(saved.name, "Alpha");
    let latest = watch.wait_through(saved.rev, Instant::now() + TIMEOUT).unwrap();
    assert_eq!(latest.projects[0].name, saved.name);
}
