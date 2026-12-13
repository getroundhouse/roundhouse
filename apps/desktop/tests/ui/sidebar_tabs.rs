#![cfg(test)]

use desktop::review::Listing;
use desktop::sidebar_tabs::SidebarTab;
use gpui_kit::{AppContext as _, TestAppContext};
use protocol::model::{
    ChangeStatus, ChangeSummary, ChangedFile, CommitId, LineCounts, Observation, Observed, Rev, WorktreeFiles,
};
use test_hub::TestHub;

use crate::support::{Ui, with_a_chat};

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
    ui.click("new-workspace-create");
    ui.wait_for_a_new_workspace(1);
    ui.wait("the new workspace's files", |ui| ui.has("all-file-a.txt"));
    assert_eq!(tab(&ui), Some(SidebarTab::AllFiles), "it changes nothing");
    ui.click(gpui_kit::SharedString::from(format!("workspace-{first}")));

    ui.wait("the first workspace's changes", |ui| ui.has("file-new.txt"));
    assert_eq!(tab(&ui), Some(SidebarTab::Changes));
}
