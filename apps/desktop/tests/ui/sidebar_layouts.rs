#![cfg(test)]

use gpui_kit::{ElementId, TestAppContext};
use protocol::model::{SessionStatus, WorkspaceStatus};
use test_hub::TestHub;

use crate::support::{
    TIMEOUT, Ui, direct_source, direct_source_six, project_row, sidebar_row, top, two_projects_hub, with_a_chat,
};

fn arrange(ui: &mut Ui, choice: &str) {
    ui.pick_item("sort-workspaces", choice);
}

#[gpui_kit::test]
fn the_workspace_shortcut_appears_on_its_heading_then_expands_on_focus(cx: &mut TestAppContext) {
    let (hub, [first, second], _) = two_projects_hub();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("both projects", |ui| ui.has(project_row(&second)));
    let plus = ElementId::Name(format!("new-in-{first}").into());
    ui.hover(project_row(&second));
    assert!(!ui.visible(plus.clone()));
    ui.hover(project_row(&first));
    assert!(ui.visible(plus.clone()));
    let small = ui.bounds(plus.clone());
    ui.hover("search");
    assert!(!ui.visible(plus.clone()));

    assert!((0..40).any(|_| {
        ui.press("tab");
        ui.visible(plus.clone())
    }));
    assert_eq!(ui.bounds(plus.clone()), small);
    ui.press("tab");
    assert!(ui.visible(plus.clone()) && ui.bounds(plus).size.width > small.size.width);
    ui.press("enter");
    ui.wait("the new workspace dialog", Ui::has_dialog);
}

#[gpui_kit::test]
fn clearing_or_cancelling_a_search_keeps_the_applied_filter(cx: &mut TestAppContext) {
    let (hub, _, [first, _, other, _]) = two_projects_hub();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("both projects", |ui| ui.has(sidebar_row(&other)));
    ui.click("filter-projects");
    ui.input("led");
    ui.click(("project-filter-row", 1usize));
    assert!(ui.has(sidebar_row(&first)) && !ui.has(sidebar_row(&other)));

    ui.click("filter-projects");
    ui.input("sig");
    ui.click("clear-query");
    assert!(ui.has("find-project") && !ui.has("clear-query"));
    ui.input("signals");
    ui.press("escape");
    assert!(!ui.has("find-project"));
    assert!(ui.has(sidebar_row(&first)) && !ui.has(sidebar_row(&other)));
    ui.click("clear-project-filter");
    assert!(ui.has(sidebar_row(&other)));
}

#[gpui_kit::test]
fn adding_a_section_switches_to_my_sections_only_on_save(cx: &mut TestAppContext) {
    let (hub, [first, _], _) = two_projects_hub();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the first project", |ui| ui.has(project_row(&first)));
    ui.pick_item("sidebar-add", "Add section");
    ui.input("Draft");
    ui.click("section-cancel");
    ui.wait_out_the_dialog_going();
    assert!(ui.has(project_row(&first)));
    assert_eq!(hub.asked().count("Sidebar.edit"), 0);

    arrange(&mut ui, "Status");
    ui.pick_item("sidebar-add", "Add section");
    ui.input("Launch");
    assert!(ui.has("group-Idle"));
    ui.click("section-confirm");
    ui.wait("the new section", |ui| !ui.labelled("Launch").is_empty());
    assert!(ui.has("group-Unsorted") && !ui.has("group-Idle"));
}

#[gpui_kit::test]
fn pins_follow_the_filter_and_return_to_their_project_when_unpinned(cx: &mut TestAppContext) {
    let (hub, [ledger, signals], [first, _, other, _]) = two_projects_hub();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("both projects", |ui| ui.has(project_row(&signals)));
    ui.click(sidebar_row(&other));
    ui.right_click(sidebar_row(&first));
    ui.click_menu_item("Pin workspace");
    ui.wait("pinned above the projects", |ui| ui.has("group-Pinned"));
    assert!(top(&mut ui, sidebar_row(&first)) < top(&mut ui, project_row(&ledger)));
    assert!(ui.label(sidebar_row(&first)).unwrap().ends_with(", ledger"));

    arrange(&mut ui, "Status");
    assert!(ui.has("group-Idle"));
    assert!(!ui.has(project_row(&ledger)));
    assert!(ui.has("group-Pinned"));
    ui.click("filter-projects");
    ui.input("signals");
    ui.press("enter");
    assert!(!ui.has("group-Pinned"));
    assert!(!ui.has(sidebar_row(&first)));
    assert!(!ui.label(sidebar_row(&other)).unwrap().ends_with(", signals"));
    arrange(&mut ui, "Project");
    assert!(!ui.has(project_row(&signals)), "the filter names this project");
    assert_eq!(ui.view().selected(), Some(&other));

    ui.click("clear-project-filter");
    ui.right_click(sidebar_row(&first));
    ui.click_menu_item("Unpin workspace");
    ui.wait("pin removed", |ui| !ui.has("group-Pinned"));
    assert!(top(&mut ui, sidebar_row(&first)) > top(&mut ui, project_row(&ledger)));
}

#[gpui_kit::test]
fn an_open_question_comes_before_running_agents_and_recent_switches_off_sorting(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let waiting = hub.workspace(&project, "waiting");
    hub.chat(&waiting, SessionStatus::WaitingApproval, Vec::new());
    let working = hub.workspace(&project, "working");
    hub.chat(&working, SessionStatus::Running, Vec::new());
    let creating = hub.workspace(&project, "starting");
    hub.update_workspace(&creating, |w| w.status = WorkspaceStatus::Creating);
    let idle = with_a_chat(&hub, &project, "idle");
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("three workspaces", |ui| ui.has(sidebar_row(&idle)));
    arrange(&mut ui, "Status");
    assert!(ui.has("group-Needs you") && ui.has("group-Working") && ui.has("group-Idle"));
    assert!(top(&mut ui, sidebar_row(&waiting)) < top(&mut ui, sidebar_row(&working)));
    assert!(top(&mut ui, sidebar_row(&working)) < top(&mut ui, sidebar_row(&idle)));
    let note = top(&mut ui, ElementId::Name(format!("creating-{creating}").into()));
    assert!(top(&mut ui, "group-Working".into()) < note && note < top(&mut ui, "group-Idle".into()));
    arrange(&mut ui, "Oldest first");
    arrange(&mut ui, "Activity date");
    assert!(top(&mut ui, sidebar_row(&idle)) < top(&mut ui, sidebar_row(&waiting)));
    ui.click("sort-workspaces");
    assert!(!ui.shows_label("popup-menu", "Oldest first"));
    assert!(ui.shows_label("popup-menu", "My sections"));
}

fn move_to(ui: &mut Ui, from: ElementId, to: ElementId) {
    let (from, to) = (ui.bounds(from).center(), ui.bounds(to).center());
    ui.drag(from, to);
}

#[gpui_kit::test]
fn dragging_into_pinned_keeps_the_section_and_dragging_out_chooses_one(cx: &mut TestAppContext) {
    let (hub, _, [first, second, other, _]) = two_projects_hub();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("both projects", |ui| ui.has(sidebar_row(&other)));
    ui.right_click(sidebar_row(&first));
    ui.click_menu_item("Pin workspace");
    ui.wait("the first pin", |ui| ui.has("group-Pinned"));
    ui.pick_item("sidebar-add", "Add section");
    ui.input("Autumn");
    ui.click("section-confirm");
    ui.wait("the named section", |ui| !ui.labelled("Autumn").is_empty());
    let heading = ui.labelled("Autumn")[0].path().last().unwrap().clone();
    let above_unsorted = |ui: &mut Ui, id| top(ui, sidebar_row(id)) < top(ui, "group-Unsorted".into());
    move_to(&mut ui, sidebar_row(&other), heading.clone());
    ui.wait("in Autumn", |ui| above_unsorted(ui, &other));
    move_to(&mut ui, sidebar_row(&other), "group-Pinned".into());
    ui.wait("pinned above Autumn", |ui| top(ui, sidebar_row(&other)) < top(ui, heading.clone()));
    ui.right_click(sidebar_row(&other));
    ui.click_menu_item("Unpin workspace");
    ui.wait("back in Autumn", |ui| top(ui, sidebar_row(&other)) > top(ui, heading.clone()));
    assert!(above_unsorted(&mut ui, &other));

    move_to(&mut ui, sidebar_row(&second), sidebar_row(&first));
    ui.wait("second pin", |ui| top(ui, sidebar_row(&second)) < top(ui, heading.clone()));
    move_to(&mut ui, sidebar_row(&second), sidebar_row(&other));
    ui.wait("unpinned into Autumn", |ui| top(ui, sidebar_row(&second)) > top(ui, heading.clone()));
    assert!(above_unsorted(&mut ui, &second));
    move_to(&mut ui, sidebar_row(&second), "group-Pinned".into());
    ui.wait("pinned again", |ui| top(ui, sidebar_row(&second)) < top(ui, heading.clone()));
    move_to(&mut ui, sidebar_row(&second), "group-Unsorted".into());
    ui.wait("unpinned into Unsorted", |ui| !above_unsorted(ui, &second));
}

#[gpui_kit::test]
fn pins_can_be_dragged_in_and_back_to_their_group_in_each_automatic_layout(cx: &mut TestAppContext) {
    let (hub, [ledger, _], [first, second, other, _]) = two_projects_hub();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("both projects", |ui| ui.has(sidebar_row(&other)));
    ui.right_click(sidebar_row(&other));
    ui.click_menu_item("Pin workspace");
    ui.wait("the first pin", |ui| ui.has("group-Pinned"));
    for (layout, group) in
        [("Project", project_row(&ledger)), ("Status", "group-Idle".into()), ("Activity date", "group-Today".into())]
    {
        arrange(&mut ui, layout);
        move_to(&mut ui, sidebar_row(&first), "group-Pinned".into());
        ui.wait("above the groups", |ui| top(ui, sidebar_row(&first)) < top(ui, group.clone()));
        move_to(&mut ui, sidebar_row(&first), group.clone());
        ui.wait("back beside the second workspace", |ui| top(ui, sidebar_row(&first)) > top(ui, group.clone()));
        assert!(ui.has(sidebar_row(&second)));
    }
}

#[gpui_kit::test]
fn one_section_across_projects_folds_independently_and_a_pin_keeps_membership(cx: &mut TestAppContext) {
    let (hub, [ledger, _], [first, _, other, _]) = two_projects_hub();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("both projects", |ui| ui.has(sidebar_row(&other)));
    ui.click(project_row(&ledger));
    arrange(&mut ui, "My sections");
    assert!(ui.has(sidebar_row(&first)));
    ui.pick_item("sidebar-add", "Add section");
    ui.input("Autumn");
    ui.click("section-icon-flag");
    ui.click("section-confirm");
    ui.wait("the named section", |ui| !ui.labelled("Autumn").is_empty());
    let heading = ui.labelled("Autumn")[0].path().last().unwrap().clone();
    for id in [&first, &other] {
        move_to(&mut ui, sidebar_row(id), heading.clone());
        ui.wait("above Unsorted", |ui| top(ui, sidebar_row(id)) < top(ui, "group-Unsorted".into()));
    }
    ui.click(heading.clone());
    assert!(!ui.has(sidebar_row(&first)) && !ui.has(sidebar_row(&other)));
    arrange(&mut ui, "Project");
    assert!(!ui.has(sidebar_row(&first)) && ui.has(sidebar_row(&other)));
    ui.right_click(sidebar_row(&other));
    ui.click_menu_item("Pin workspace");
    ui.wait("pin", |ui| ui.has("group-Pinned"));
    arrange(&mut ui, "My sections");
    assert!(ui.has(sidebar_row(&other)));
    ui.right_click(sidebar_row(&other));
    ui.click_menu_item("Unpin workspace");
    ui.wait("back under the folded section", |ui| !ui.has(sidebar_row(&other)));
    ui.click(heading.clone());
    assert!(ui.has(sidebar_row(&other)));
    move_to(&mut ui, sidebar_row(&other), "group-Unsorted".into());
    ui.wait("back in Unsorted", |ui| top(ui, sidebar_row(&other)) > top(ui, "group-Unsorted".into()));
    ui.right_click(heading);
    ui.click_menu_item("Remove section…");
    ui.click("remove-section-confirm");
    ui.wait("the section to go", |ui| ui.labelled("Autumn").is_empty());
    assert!(ui.has(sidebar_row(&first)) && ui.has(sidebar_row(&other)));
}

#[gpui_kit::test]
fn the_section_plus_uses_the_filtered_project_and_create_returns_to_unsorted(cx: &mut TestAppContext) {
    let hub = TestHub::scripted();
    hub.project("signals");
    let ledger = hub.project("ledger");
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("both projects", |ui| ui.view().records().projects().len() == 2);
    ui.click("filter-projects");
    ui.input("ledger");
    ui.press("enter");
    arrange(&mut ui, "My sections");
    ui.pick_item("sidebar-add", "Add section");
    ui.input("Invoices");
    ui.click("section-confirm");
    ui.wait("the section plus", |ui| !ui.labelled("New workspace in Invoices").is_empty());
    ui.click_label("Invoices");
    ui.click_label("New workspace in Invoices");
    ui.wait("the new workspace dialog", Ui::has_dialog);
    let made = ui.create_workspace();
    assert_eq!(ui.view().records().workspace(&made).unwrap().project_id, ledger);
    ui.wait("the workspace inside the opened section", |ui| {
        ui.has(sidebar_row(&made)) && top(ui, sidebar_row(&made)) < top(ui, "group-Unsorted".into())
    });

    ui.click("create");
    let other = ui.create_workspace();
    assert_eq!(ui.view().records().workspace(&other).unwrap().project_id, ledger);
    assert!(top(&mut ui, sidebar_row(&other)) > top(&mut ui, "group-Unsorted".into()));
}

#[gpui_kit::test]
fn mixed_rows_say_the_project_on_hover_and_keyboard_focus(cx: &mut TestAppContext) {
    let (hub, _, [first, ..]) = two_projects_hub();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.has(sidebar_row(&first)));
    arrange(&mut ui, "Status");
    ui.hover(sidebar_row(&first));
    ui.wait_out_a_tooltip();
    assert_eq!(ui.label("tooltip-words").as_deref(), Some("Project · ledger"));
    ui.hover("send");
    ui.wait_out_a_tooltip();
    let found = (0..40).any(|_| {
        ui.press("tab");
        ui.label("tooltip-words").as_deref() == Some("Project · ledger")
    });
    assert!(found, "Tab reaches a row and shows the project");
}

#[gpui_kit::test]
fn my_sections_stay_while_the_hub_is_away_and_cant_be_changed(cx: &mut TestAppContext) {
    let (hub, [ledger, _], [first, ..]) = two_projects_hub();
    let connect = hub.connector_with_seven();
    let (_dir, source) = direct_source(&hub);
    // The app goes on trying to connect again until the test ends.
    let (end, ended) = flume::bounded::<()>(0);
    let source = source.with_direct(move |intro| {
        connect(intro).inspect_err(|_| {
            let _ = ended.recv_timeout(TIMEOUT);
        })
    });
    let mut ui = Ui::open_on_source(cx, source);
    ui.wait("the workspace", |ui| ui.has(sidebar_row(&first)));
    arrange(&mut ui, "My sections");
    ui.pick_item("sidebar-add", "Add section");
    ui.input("Autumn");
    ui.click("section-confirm");
    ui.wait("the named section", |ui| !ui.labelled("Autumn").is_empty());
    let heading = ui.labelled("Autumn")[0].path().last().unwrap().clone();
    move_to(&mut ui, sidebar_row(&first), heading.clone());
    let in_autumn = |ui: &mut Ui| top(ui, sidebar_row(&first)) < top(ui, "group-Unsorted".into());
    ui.wait("a member of Autumn", in_autumn);
    ui.click(sidebar_row(&first));

    drop(hub);
    ui.wait("the hub to be gone", |ui| !ui.view().is_connected());

    assert!(ui.has(heading) && in_autumn(&mut ui) && !ui.has(project_row(&ledger)));
    assert!(ui.off("sidebar-add"));
    ui.right_click(sidebar_row(&first));
    assert!(!ui.shows_label("popup-menu", "Pin workspace"));
    drop(end);
}

#[gpui_kit::test]
fn a_hub_without_sections_is_shown_by_project(cx: &mut TestAppContext) {
    let (hub, [ledger, _], [first, ..]) = two_projects_hub();
    let (_dir, source) = direct_source_six(&hub);
    std::fs::write(source.paths.data_dir.join("settings.json"), r#"{"sidebar_layout": "sections"}"#).unwrap();
    let mut ui = Ui::open_on_source(cx, source);
    ui.wait("the workspace under its project", |ui| ui.has(sidebar_row(&first)) && ui.has(project_row(&ledger)));
    assert!(!ui.has("group-Unsorted"));
    ui.click("sort-workspaces");
    assert!(ui.shows_label("popup-menu", "Project") && !ui.shows_label("popup-menu", "My sections"));
    ui.press("escape");
    ui.click("sidebar-add");
    assert!(ui.shows_label("popup-menu", "Add project") && !ui.shows_label("popup-menu", "Add section"));
}
