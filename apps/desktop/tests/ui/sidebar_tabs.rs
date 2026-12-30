#![cfg(test)]

use desktop::review::Listing;
use desktop::sidebar_tabs::SidebarTab;
use gpui_kit::component::Theme;
use gpui_kit::component::scroll::ScrollbarMode;
use gpui_kit::{AppContext as _, MouseMoveEvent, TestAppContext, point, px};
use protocol::model::{
    ChangeStatus, ChangeSummary, ChangedFile, CommitId, LineCounts, Observation, Observed, Rev, WorktreeFiles,
};
use test_hub::TestHub;

use crate::support::{Ui, scrollbar_thumb_is_painted, with_a_chat};

fn tab(ui: &Ui<'_>) -> Option<SidebarTab> {
    ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.sidebar_tab())
}

fn summary(files: Vec<ChangedFile>) -> Observed<ChangeSummary> {
    Observed::Current { value: ChangeSummary::listing_at_most(CommitId::from("base"), files, 100) }
}

fn changed(ui: &Ui<'_>) -> Option<usize> {
    let review = ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.diff.as_ref().map(|d| d.review.clone()))?;
    ui.cx.read_entity(&review, |r, _| r.listing().map(Listing::changed))
}

fn changed_file(path: &str) -> ChangedFile {
    ChangedFile {
        path: path.into(),
        from: None,
        status: ChangeStatus::Added,
        lines: Some(LineCounts { added: 1, removed: 0 }),
        version: None,
        name_not_utf8: false,
    }
}

#[gpui_kit::test]
fn a_tab_clicked_gives_way_to_the_first_change_and_one_clicked_after_it_stays(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = with_a_chat(&hub, &project, "ledger");
    hub.set_worktree(WorktreeFiles { paths: vec!["a.txt".to_string()], folders: Vec::new(), truncated: false });
    hub.observe(Observation::WorkspaceChanges {
        workspace_id: workspace.clone(),
        changes: summary(Vec::new()),
        rev: Rev::default(),
    });
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("All files to list them", |ui| ui.has("all-file-a.txt"));
    let review = ui.cx.read_entity(&ui.pane().unwrap(), |p, _| p.diff.as_ref().map(|d| d.review.clone())).unwrap();
    ui.wait("the hub's summary", |ui| ui.cx.read_entity(&review, |r, _| r.listing().is_some()));
    ui.click("sidebar-tab-all-files");
    assert_eq!(tab(&ui), Some(SidebarTab::AllFiles));

    hub.observe(Observation::WorkspaceChanges {
        workspace_id: workspace.clone(),
        changes: summary(vec![changed_file("new.txt")]),
        rev: Rev::default(),
    });

    ui.wait("the first change", |ui| changed(ui) == Some(1));
    assert_eq!(tab(&ui), Some(SidebarTab::Changes), "the first change shows Changes");
    ui.click("sidebar-tab-all-files");
    hub.observe(Observation::WorkspaceChanges {
        workspace_id: workspace,
        changes: summary(vec![changed_file("new.txt"), changed_file("newer.txt")]),
        rev: Rev::default(),
    });
    ui.wait("the later change", |ui| changed(ui) == Some(2));
    assert_eq!(tab(&ui), Some(SidebarTab::AllFiles), "a later change leaves the tab clicked");
}

#[gpui_kit::test]
fn each_workspace_starts_on_all_files_and_shows_changes_from_its_own_first_change_on(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let first = with_a_chat(&hub, &project, "ledger");
    hub.set_worktree(WorktreeFiles { paths: vec!["a.txt".to_string()], folders: Vec::new(), truncated: false });
    hub.observe(Observation::WorkspaceChanges {
        workspace_id: first.clone(),
        changes: summary(Vec::new()),
        rev: Rev::default(),
    });
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("All files to list them", |ui| ui.has("all-file-a.txt"));
    assert_eq!(tab(&ui), Some(SidebarTab::AllFiles), "a new workspace changes nothing");

    hub.observe(Observation::WorkspaceChanges {
        workspace_id: first.clone(),
        changes: summary(vec![changed_file("new.txt")]),
        rev: Rev::default(),
    });

    ui.wait("its change", |ui| ui.has("file-new.txt"));
    assert_eq!(tab(&ui), Some(SidebarTab::Changes), "its first change shows Changes");
    hub.advance_clock(1_000);
    ui.open_new_workspace();
    ui.click("new-workspace-empty");
    ui.wait_for_a_new_workspace(1);
    ui.wait("the new workspace's files", |ui| ui.has("all-file-a.txt"));
    assert_eq!(tab(&ui), Some(SidebarTab::AllFiles), "it changes nothing");
    ui.click(gpui_kit::SharedString::from(format!("workspace-{first}")));

    ui.wait("the first workspace's changes", |ui| ui.has("file-new.txt"));
    assert_eq!(tab(&ui), Some(SidebarTab::Changes));
}

#[gpui_kit::test]
fn dragging_the_scrollbar_reaches_the_last_file_in_both_tabs(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let workspace = with_a_chat(&hub, &project, "ledger");
    let paths: Vec<_> = (0..100).map(|i| format!("{i:02}.txt")).collect();
    hub.observe(Observation::WorkspaceChanges {
        workspace_id: workspace.clone(),
        changes: summary(paths.iter().map(|path| changed_file(path)).collect()),
        rev: Rev::default(),
    });
    hub.set_worktree(WorktreeFiles { paths, folders: Vec::new(), truncated: false });
    let mut ui = Ui::open_on(cx, &hub);

    ui.cx.update(|cx| Theme::set_scrollbar_mode(ScrollbarMode::Hover, cx));
    ui.wait("Changes to list them", |ui| ui.has("file-00.txt"));
    assert!(!has_scrollbar(&mut ui, "changed-files"));
    drag_to_last_file(&mut ui, "changed-files", "file-00.txt", "file-99.txt");
    ui.cx.update(|cx| Theme::set_scrollbar_mode(ScrollbarMode::Always, cx));
    hub.observe(Observation::WorkspaceChanges {
        workspace_id: workspace,
        changes: summary(vec![changed_file("00.txt")]),
        rev: Rev::default(),
    });
    ui.wait("the only file left", |ui| ui.visible("file-00.txt"));
    assert!(!has_scrollbar(&mut ui, "changed-files"));

    ui.click("sidebar-tab-all-files");
    ui.wait("All files to list them", |ui| ui.has("all-file-00.txt"));
    assert!(has_scrollbar(&mut ui, "all-files"));
    drag_to_last_file(&mut ui, "all-files", "all-file-00.txt", "all-file-99.txt");
}

fn drag_to_last_file(ui: &mut Ui<'_>, panel: &'static str, first: &'static str, last: &'static str) {
    let bounds = ui.bounds(panel);
    let row = ui.bounds(first);
    let thumb = point(bounds.right() - px(8.0), bounds.top() + px(30.0));
    ui.send(MouseMoveEvent { position: thumb, ..Default::default() });

    assert!(has_scrollbar(ui, panel), "no scrollbar in {panel}");
    assert_eq!(ui.bounds(first), row, "hovering over the scrollbar moved the files");
    assert!(bounds.right() - row.right() >= px(8.0), "room for the expanded scrollbar");
    assert!(!ui.visible(last));

    ui.drag(thumb, point(thumb.x, bounds.bottom()));

    assert!(ui.visible(last), "dragging in {panel} should reach {last}");
}

fn has_scrollbar(ui: &mut Ui<'_>, list: &'static str) -> bool {
    let bounds = ui.bounds(list);
    ui.cx.update_window(ui.handle, |_, window, cx| scrollbar_thumb_is_painted(window, bounds, cx)).unwrap()
}
