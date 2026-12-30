//! Following changes on a separate connection keeps command replies out of the copy.

use client_core::RecordsFeed;
use protocol::client::chat_controls::ChatStatus;
use protocol::model::{DiffSide, Level, NewWorkspaceDraftToKeep};
use protocol::terminal::TerminalSize;
use test_hub::TestHub;

#[test]
fn a_client_copy_of_the_records_keeps_up_with_what_the_hub_lists() {
    let hub = TestHub::scripted();
    let project = hub.project("aspen");
    let client = hub.connect("test").unwrap();
    let copy = hub.connect("the copy").unwrap();
    let feed = RecordsFeed::start(&copy);
    waiting::thread::wait("the copy to follow", || feed.connected() && feed.snapshot().workspaces_loaded());

    let draft = NewWorkspaceDraftToKeep { project_id: Some(project), ..Default::default() };
    let made = test_hub::create_from_draft(&client, draft).unwrap();
    let workspace = made.workspace.id;
    let _following = feed.follow_workspace(&workspace);
    waiting::thread::wait("the first detail", || feed.snapshot().workspace_detail(&workspace).is_some());
    hub.queue_turn(|mut turn| async move {
        turn.say("hello");
    });
    client.chat_prompt(&made.first_chat, "hello", None).unwrap();
    waiting::thread::wait("the turn to end", || {
        test_hub::chat_meta(&client, &made.first_chat).reading.reply_seq.get() > 0
            && test_hub::listed_chat(&client, &made.first_chat).activity.status == ChatStatus::Idle
    });
    let kept = client.comment_add(&workspace, "a.txt", DiffSide::New, 1, "Kept", None).unwrap();
    let removed = client.comment_add(&workspace, "a.txt", DiffSide::New, 2, "Removed", None).unwrap();
    waiting::thread::wait("both comments", || feed.snapshot().comments(&workspace).len() == 2);
    client.comment_delete(&removed.id).unwrap();

    waiting::thread::wait("the copy to match a list", || {
        let snapshot = feed.snapshot();
        snapshot.projects() == client.records().unwrap().projects
            && snapshot.workspaces() == test_hub::listed_workspaces(&client).workspaces
            && snapshot.comments(&workspace) == test_hub::listed_comments(&client, &workspace)
    });
    assert_eq!(feed.snapshot().comments(&workspace), [kept]);
}

#[test]
fn a_hidden_terminal_tab_follows_shells_without_requesting_workspace_detail() {
    let hub = TestHub::new();
    let project = hub.project("aspen");
    let workspace = hub.workspace(&project, "elm");
    let client = hub.connect("test").unwrap();
    let feed = RecordsFeed::start(&client);
    let tab = feed.follow_terminals(&workspace);
    waiting::thread::wait("the empty terminal list", || feed.snapshot().terminals_loaded(&workspace));
    assert!(feed.snapshot().terminals(&workspace).is_empty());

    let terminal = hub.terminal(&workspace, TerminalSize { cols: 80, rows: 24 }, b"hello");
    waiting::thread::wait("the new shell", || {
        feed.snapshot().terminals(&workspace).iter().any(|shell| shell.id == terminal)
    });
    let snapshot = feed.snapshot();
    assert_eq!(snapshot.terminals(&workspace), test_hub::listed_terminals(&client, &workspace));
    assert!(snapshot.workspace_detail(&workspace).is_none());
    assert!(!hub.following().any(|level| matches!(level, Level::Workspace { .. })));
    assert_eq!(hub.asked().count("Workspaces.detail"), 0);
    drop(tab);
    waiting::thread::wait("the last tab to release the list", || !feed.snapshot().terminals_loaded(&workspace));
}

#[test]
fn skipping_setup_reaches_the_pane_while_the_directory_still_shows_it_running() {
    use protocol::client::workspaces::WorkspacesClient;
    use protocol::model::SetupStatus;

    let hub = TestHub::new();
    let id = hub.workspace(&hub.project("aspen"), "elm");
    let client = hub.connect("desktop").unwrap();
    let feed = RecordsFeed::start(&client);
    let pane = feed.follow_workspace(&id);
    let detail = || feed.snapshot().workspace_detail(&id).and_then(|d| d.running_setup);
    let status = || feed.snapshot().workspace(&id).map(|w| w.setup);
    waiting::thread::wait("the pane", || feed.snapshot().workspace_detail(&id).is_some());
    test_hub::block_on(hub.hub().seed_setup(&id)).unwrap();
    waiting::thread::wait("the running script", || detail().is_some() && status() == Some(SetupStatus::Running));
    let shown = detail().unwrap();
    assert!(!shown.skipping);

    client.send(|api: WorkspacesClient| api.skip_setup(id.clone(), shown.attempt)).wait().unwrap().unwrap();
    waiting::thread::wait("the pane to show the skip", || detail().is_some_and(|setup| setup.skipping));
    assert_eq!(status(), Some(SetupStatus::Running));
    test_hub::block_on(hub.hub().seed_setup_exit(&id, 0)).unwrap();
    waiting::thread::wait("the script to stop", || {
        detail().is_none() && status() == Some(SetupStatus::Failed { code: None })
    });
    drop(pane);
    waiting::thread::wait("the pane to release setup", || feed.snapshot().workspace_detail(&id).is_none());
}
