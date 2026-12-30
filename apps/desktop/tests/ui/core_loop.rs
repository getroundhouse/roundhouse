#![cfg(test)]

use desktop::app::BuildLine;
use desktop::workspace_pane::Showing;
use gpui_kit::component::Theme;
use gpui_kit::{AppContext as _, SharedString, TestAppContext};
use protocol::client::new_workspace::NewWorkspaceCreate;
use protocol::client::{ApiError, ErrorCode};
use protocol::event::EventBody;
use protocol::model::{WorkspaceId, WorkspaceStatus};
use protocol::prompt::Prompt;
use protocol::worker::PrepareWorkspace;
use test_hub::{TestHub, Turn, WorkerAnswer};

use crate::support::{TestDaemon, Ui, git, home_row, sidebar_row};

#[gpui_kit::test]
fn starts_empty_and_dark_says_which_build_is_running_and_shows_a_repository_added_from_elsewhere(
    cx: &mut TestAppContext,
) {
    let hub = TestHub::scripted();
    let mut ui = Ui::open_on(cx, &hub);
    assert!(ui.view().records().projects().is_empty());
    assert!(ui.pane().is_none());
    assert!(ui.cx.update(|cx| Theme::global(cx).mode.is_dark()), "the theme is dark");
    let app = test_hub::BUILD.to_string();
    assert_eq!(ui.build_line(), BuildLine { app, update: None }, "on a hub of the app's build");

    hub.project("repo");
    ui.wait("the repository to appear", |ui| ui.view().records().projects().len() == 1);
    assert_eq!(ui.view().records().projects()[0].name, "repo");
}

fn review_and_comment(ui: &mut Ui<'_>, daemon: &TestDaemon, id: &WorkspaceId) {
    let diff = ui.open_changes();
    ui.open_diff_of(&diff, "a.txt");

    // Enter saves it, and the hub keeps it.
    ui.start_comment(&diff, "a.txt", 2);
    ui.input("Why this word?");
    ui.press("enter");
    ui.wait("the comment to be saved", |ui| ui.comments(&diff).len() == 1);
    assert_eq!(test_hub::listed_comments(&daemon.client(), id).len(), 1);

    // It stays on the diff until it's deleted.
    let comment = ui.comments(&diff).remove(0);
    ui.click(SharedString::from(format!("add-to-chat-{}", comment.id)));
    let pane = ui.pane().unwrap();
    assert_eq!(ui.cx.read_entity(&pane, |p, _| p.showing()), Showing::Chat);
    let before = ui.reply_seq();
    ui.press("enter");
    ui.wait("the comment to reach the agent", |ui| {
        ui.events().iter().any(
            |e| matches!(&e.body, EventBody::UserPrompt { prompt: Prompt { text, .. }, .. } if text.contains("`a.txt:2`: Why this word?")),
        )
    });
    assert_eq!(test_hub::listed_comments(&daemon.client(), id), [comment]);
    ui.wait_for_turn_after(before);
}

#[gpui_kit::test]
fn the_core_loop(cx: &mut TestAppContext) {
    let daemon = TestDaemon::new();
    test_hub::add_checkout(&daemon.client(), &daemon.repo());
    let mut ui = Ui::open(cx, &daemon);
    ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);

    let id = ui.new_workspace();
    let worktree = ui.worktree(&id);
    assert!(worktree.join("a.txt").exists());
    let branch = git(&worktree, &["branch", "--show-current"]);

    // The agent has full access, so its call runs without asking.
    ui.paste_text("say:starting; tool:echo changed >> a.txt; say:finished");
    ui.press("enter");
    ui.wait_idle_with("the turn to finish", |text| text.contains("finished"));
    assert!(!ui.events().iter().any(|e| matches!(e.body, EventBody::ApprovalRequested { .. })));
    assert_eq!(std::fs::read_to_string(worktree.join("a.txt")).unwrap(), "one\nchanged\n");

    review_and_comment(&mut ui, &daemon, &id);

    // Opening a PR is the agent's job, once the app knows there isn't one.
    ui.wait("the offer to create a PR", |ui| ui.has("pull-request-action"));
    let before = ui.reply_seq();
    ui.click("pull-request-action");
    ui.wait("the PR request to reach the agent", |ui| {
        ui.events()
            .iter()
            .any(|e| matches!(&e.body, EventBody::UserPrompt { prompt: Prompt { text, .. }, .. } if text.contains("gh pr create")))
    });
    ui.wait_for_turn_after(before);

    // Uncommitted work means asking first.
    ui.press("secondary-shift-a");
    ui.wait("the question", |ui| ui.asked().is_some());
    ui.click("archive-anyway-keep");
    ui.frame();
    assert!(worktree.join("a.txt").exists());
    assert_eq!(ui.view().records().workspaces().iter().find(|w| w.id == id).unwrap().status, WorkspaceStatus::Ready);

    git(&worktree, &["add", "."]);
    git(&worktree, &["commit", "-qm", "the agent's work"]);
    ui.press("secondary-shift-a");
    ui.wait("the workspace to be archived", |ui| {
        ui.view().records().workspaces().iter().find(|w| w.id == id).unwrap().status == WorkspaceStatus::Archived
            && ui.is_free()
    });
    assert!(!worktree.exists());
    assert!(ui.pane().is_none());
    assert!(!git(&daemon.repo(), &["branch", "--list", &branch]).is_empty(), "the branch is kept");

    ui.click("home");
    ui.click(home_row(&id));
    ui.wait("the archived history", |ui| ui.has("restore-workspace"));
    assert!(!worktree.exists(), "reading the chat leaves the worktree archived");
    ui.click("restore-workspace");
    ui.wait("the workspace to come back", |ui| ui.transcript().is_some() && ui.is_free());
    ui.wait("the history to load", |ui| !ui.events().is_empty());
    assert!(worktree.join("a.txt").exists());
    ui.paste_text("recall");
    ui.press("enter");
    ui.wait_idle_with("the resumed agent to answer", |text| text.contains("I have seen:"));
    assert!(ui.assistant_text().contains("say:starting"), "{}", ui.assistant_text());
}

fn two_workspaces(cx: &mut TestAppContext) -> (TestHub, Ui<'_>, WorkspaceId, WorkspaceId) {
    let hub = TestHub::scripted();
    let repo = hub.project("signals");
    let first = hub.workspace(&repo, "first");
    hub.chat(&first, Turn::Idle, Vec::new());
    let second = hub.workspace(&repo, "second");
    hub.chat(&second, Turn::Idle, Vec::new());
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the second workspace", |ui| ui.view().selected() == Some(&second) && ui.transcript().is_some());
    (hub, ui, first, second)
}

#[gpui_kit::test]
fn clicking_a_workspace_switches_to_it_and_typing_goes_to_the_right_place(cx: &mut TestAppContext) {
    let (_hub, mut ui, first, second) = two_workspaces(cx);
    assert_ne!(first, second);
    assert_eq!(ui.view().selected(), Some(&second));

    ui.click(SharedString::from(format!("workspace-{first}")));
    ui.wait("the first workspace", |ui| ui.view().selected() == Some(&first) && ui.transcript().is_some());
    ui.wait_for_editable_draft();
    ui.input("in the first");
    ui.press("enter");
    ui.wait_idle_with("the answer", |text| text.contains("in the first"));

    ui.click(SharedString::from(format!("workspace-{second}")));
    ui.wait("the second workspace", |ui| ui.view().selected() == Some(&second));
    ui.frame();
    assert!(!ui.assistant_text().contains("in the first"), "the second workspace has its own transcript");
    ui.wait_for_editable_draft();
    ui.input("in the second");
    ui.click("send");
    ui.wait_idle_with("the answer", |text| text.contains("in the second"));
    assert!(!ui.assistant_text().contains("in the first"));
}

#[gpui_kit::test]
fn the_keyboard_moves_between_workspaces_and_opens_the_diff(cx: &mut TestAppContext) {
    let (hub, mut ui, first, second) = two_workspaces(cx);

    ui.press("alt-secondary-up");
    ui.wait("the previous workspace", |ui| ui.view().selected() == Some(&first));
    ui.press("alt-secondary-down");
    ui.wait("the next workspace", |ui| ui.view().selected() == Some(&second));
    ui.press("alt-secondary-down");
    ui.wait("wrapping around", |ui| ui.view().selected() == Some(&first));

    ui.wait("the pane", |ui| ui.pane().is_some());
    let pane = ui.pane().unwrap();
    ui.press("secondary-shift-b");
    assert!(!ui.changes_open(), "it starts open, so this hides it");
    ui.press("secondary-shift-b");
    ui.wait("the sidebar of changes", |ui| ui.changes_open() && ui.cx.read_entity(&pane, |p, _| p.diff.is_some()));
    let review = ui.cx.read_entity(&pane, |p, _| p.diff.as_ref().map(|d| d.review.clone())).unwrap();
    hub.set_diff(
        &first,
        protocol::model::GitDiff { base_commit: "base".into(), patch: String::new(), truncated: false },
    );
    ui.wait("it to see there are no changes", |ui| ui.cx.read_entity(&review, |r, _| r.has_no_changes()));

    let before = ui.view().records().workspaces().len();
    ui.press("secondary-n");
    ui.wait("the new workspace pane", |ui| ui.has("new-workspace-empty"));
    ui.click("new-workspace-empty");
    ui.wait("a third workspace", |ui| ui.view().records().workspaces().len() == before + 1 && ui.is_free());
}

#[gpui_kit::test]
fn the_sidebar_shows_the_requested_workspace_before_creation_and_removes_it_on_failure(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let repo = hub.project("signals");
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the repository", |ui| ui.view().records().projects().len() == 1);
    let start = |ui: &mut Ui<'_>| {
        let held = hub.wire().hold_seven_requests("Workspaces.create");
        ui.open_new_workspace();
        ui.wait("the empty workspace action", |ui| ui.on("new-workspace-empty"));
        ui.click("new-workspace-empty");
        ui.wait("the creation request", |_| held.held() == 1);
        let (request,) = hub.asked().last_input::<(NewWorkspaceCreate,)>("Workspaces.create").unwrap();
        let id = request.workspace_id;
        assert_eq!(request.made_of.project_id.as_ref(), Some(&repo));
        assert!(!ui.is_free());
        assert!(ui.has(sidebar_row(&id)));
        assert!(ui.view().records().workspace(&id).is_none());
        held.let_go();
        id
    };

    let id = start(&mut ui);
    assert_eq!(ui.wait_for_a_new_workspace(0), id);

    hub.on_worker_request(|_: &PrepareWorkspace| {
        Some(WorkerAnswer::Now(Err(ApiError::new(ErrorCode::Internal, "the checkout is gone"))))
    });
    let failed = start(&mut ui);
    ui.wait("the failure", |ui| {
        ui.visible("retry-create")
            && ui.is_free()
            && ui.view().records().workspace(&failed).is_none()
            && !ui.has(sidebar_row(&failed))
    });
    let failure = ui.cx.read_entity(&ui.dialog(), |pane, _| pane.failure().unwrap().to_owned());
    assert!(failure.contains("Couldn't create the workspace"), "{failure}");
    assert!(ui.has(sidebar_row(&id)));
}

#[gpui_kit::test]
fn an_archive_that_force_cant_help_shows_the_error_rather_than_offering_force(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    let repo = hub.project("signals");
    let id = hub.workspace(&repo, "ledger");
    hub.chat(&id, Turn::Idle, Vec::new());
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.view().selected() == Some(&id) && ui.pane().is_some());

    // The other client archives it while the app's request is in flight.
    let archive = hub.wire().hold_next_seven_handler("Workspaces.archive");
    ui.cx.update_entity(&ui.view.clone(), |v, cx| v.archive(id.clone(), false, cx));
    ui.wait("the archive request", |_| archive.held() == 1);
    hub.connector_with_seven()(&"elsewhere".into()).unwrap().workspace_archive(&id, false).unwrap();

    // If the refusal arrives first, the window clears the warning when the workspace leaves the sidebar.
    ui.wait("the window to see the other client's archive", |ui| {
        ui.view().records().workspace(&id).unwrap().status == WorkspaceStatus::Archived
    });
    archive.let_go();
    ui.wait("the error", |ui| ui.view().latest_error().is_some());
    assert!(ui.view().latest_error().unwrap().contains("Couldn't archive"));
    assert!(ui.asked().is_none());
}
