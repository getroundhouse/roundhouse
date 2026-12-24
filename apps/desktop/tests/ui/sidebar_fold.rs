#![cfg(test)]

use gpui_kit::{Pixels, SharedString, TestAppContext, px};
use protocol::model::{ProjectId, SessionStatus, WorkspaceId};
use test_hub::TestHub;
use test_hub::events::{finished_turn, first_turn, text, user_prompt};

use crate::support::{
    MORE_THAN_FIT, Ui, archive_elsewhere, home_row, order, project_row, sidebar_row as row, top, two_projects_hub,
    with_a_chat,
};

/// Where what follows `project` starts once it's collapsed: under its row, and the 8px between projects.
fn after_collapsed(ui: &mut Ui, project: &ProjectId) -> Pixels {
    ui.bounds(project_row(project)).bottom() + px(8.0)
}

fn open_on<'a>(cx: &'a mut TestAppContext, hub: &TestHub) -> Ui<'a> {
    let listed = hub.workspaces().len();
    let mut ui = Ui::open_on(cx, hub);
    ui.wait("every workspace", |ui| ui.view().visible_workspaces().len() == listed);
    ui
}

#[gpui_kit::test]
fn pressing_a_projects_row_collapses_it_and_pressing_it_again_brings_its_workspaces_back(cx: &mut TestAppContext) {
    let (hub, [first, second], [upper, lower, third, _]) = two_projects_hub();
    let mut ui = open_on(cx, &hub);
    let was = top(&mut ui, project_row(&second));
    let showing = ui.view().selected().cloned();

    ui.click(project_row(&first));

    assert!(!ui.has(row(&upper)) && !ui.has(row(&lower)), "its workspaces are put away");
    assert!(ui.has(row(&third)), "and the other project's aren't");
    let closed = top(&mut ui, project_row(&second));
    assert_eq!(closed, after_collapsed(&mut ui, &first), "the next project comes straight after it");
    assert_eq!(ui.view().selected(), showing.as_ref(), "what's showing is still showing");
    ui.wait("the fold to be saved", |ui| {
        ui.saved_sidebar().is_some_and(|sidebar| sidebar.collapsed_projects.contains(&first))
    });

    ui.click(project_row(&first));

    assert!(ui.has(row(&upper)) && ui.has(row(&lower)), "they're back");
    assert_eq!(top(&mut ui, project_row(&second)), was);
    ui.wait("the expansion to be saved", |ui| {
        ui.saved_sidebar().is_some_and(|sidebar| !sidebar.collapsed_projects.contains(&first))
    });
}

#[gpui_kit::test]
fn empty_projects_fold_independently_and_opening_a_new_workspace_reveals_it(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let repo = hub.project("ledger");
    let second = hub.project("signals");
    let third = hub.project("tickets");
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("all three projects", |ui| ui.has(project_row(&third)));
    let open = top(&mut ui, project_row(&second));
    let closed = after_collapsed(&mut ui, &repo);
    assert_eq!(open - closed, px(32.0), "one short row and the gap above it");
    assert_eq!(top(&mut ui, project_row(&third)) - after_collapsed(&mut ui, &second), open - closed);

    ui.click(project_row(&second));
    assert_eq!(top(&mut ui, project_row(&third)), after_collapsed(&mut ui, &second));
    assert_eq!(top(&mut ui, project_row(&second)), open);

    ui.click(project_row(&repo));
    assert_eq!(top(&mut ui, project_row(&second)), closed);
    ui.click(project_row(&repo));
    assert_eq!(top(&mut ui, project_row(&second)), open);
    ui.click(project_row(&repo));

    let made = ui.new_workspace();
    assert!(ui.has(row(&made)), "creating the first workspace opens its project");
    assert_eq!(top(&mut ui, project_row(&third)), after_collapsed(&mut ui, &second));

    ui.open_new_workspace();

    assert!(ui.has(row(&made)), "the button for a new workspace is on the project's row, and isn't the row");
    ui.press("escape");
    ui.wait_out_the_dialog_going();
    ui.click(project_row(&repo));
    assert!(!ui.has(row(&made)), "collapsed: its workspace is put away");

    hub.advance_clock(1_000);
    ui.open_new_workspace();
    ui.click("new-workspace-create");
    let newer = ui.wait_for_a_new_workspace(1);

    assert!(ui.has(row(&newer)), "collapsed: the workspace it opened has its row");
    assert!(ui.has(row(&made)), "collapsed: with the project's other");
}

#[gpui_kit::test]
fn a_collapsed_project_says_how_many_of_its_workspaces_need_a_look(cx: &mut TestAppContext) {
    let (hub, [first, second], [.., last]) = two_projects_hub();
    let reply = first_turn(user_prompt("Look at the ledger."), [text("msg-1", "Done."), finished_turn(4, 0.01)]);
    let chat = hub.chat(&last, SessionStatus::Idle, reply);
    hub.unread(&chat);
    let mut ui = open_on(cx, &hub);
    let count = |repo: &ProjectId| format!("needs-a-look-project-{repo}");
    assert_ne!(ui.view().selected(), Some(&last), "the workspace with the reply isn't the one showing");

    ui.click(project_row(&first));
    ui.click(project_row(&second));

    assert!(!ui.has(SharedString::from(count(&first))), "nothing in the first needs a look");
    assert!(ui.shows_label(&count(&second), "1 workspace needs a look"), "and one in the second does");
    ui.click(project_row(&second));
    assert!(ui.has(row(&last)), "its workspaces are back");
    assert!(!ui.has(SharedString::from(count(&second))), "and their rows say so themselves");
}

#[gpui_kit::test]
fn opening_a_workspace_from_home_brings_back_its_projects_workspaces(cx: &mut TestAppContext) {
    let (hub, [_, second], [.., third, last]) = two_projects_hub();
    let mut ui = open_on(cx, &hub);
    ui.click(project_row(&second));
    assert!(!ui.has(row(&last)));

    ui.click("home");
    ui.click(home_row(&last));

    assert_eq!(ui.view().selected(), Some(&last));
    assert!(ui.has(row(&last)) && ui.has(row(&third)), "so the workspace showing has its row");
}

#[gpui_kit::test]
fn once_the_workspace_showing_has_gone_the_first_of_its_project_is_in_its_place_or_else_the_first_of_another(
    cx: &mut TestAppContext,
) {
    let (hub, [first, second], [upper, lower, third, last]) = two_projects_hub();
    let mut ui = open_on(cx, &hub);
    ui.click(row(&third));

    archive_elsewhere(&hub, &third);

    ui.wait("the one archived to go", |ui| ui.view().selected() != Some(&third));
    assert_eq!(ui.view().selected(), Some(&last), "the first of its project, not the top of the sidebar");

    ui.click(row(&lower));
    ui.click(project_row(&first));
    archive_elsewhere(&hub, &lower);

    ui.wait("its project collapsed: the one archived to go", |ui| ui.view().selected() != Some(&lower));
    assert_eq!(ui.view().selected(), Some(&upper), "its project collapsed: the first of it all the same");
    assert!(!ui.has(row(&upper)) && ui.has(row(&last)), "its project is still collapsed");

    ui.click(project_row(&second));
    archive_elsewhere(&hub, &upper);

    ui.wait("none left in its project: the one archived to go", |ui| ui.view().selected() != Some(&upper));
    assert_eq!(
        ui.view().selected(),
        Some(&last),
        "none left in its project: the top of what's listed, since the sidebar shows none"
    );
}

#[gpui_kit::test]
fn the_keys_pass_over_a_collapsed_projects_workspaces_and_go_on_from_where_the_one_showing_would_be(
    cx: &mut TestAppContext,
) {
    let (hub, [first, second], made) = two_projects_hub();
    let mut ui = open_on(cx, &hub);
    let [upper, lower, third, last]: [WorkspaceId; 4] = order(&mut ui, row, &made).try_into().unwrap();
    ui.click(row(&lower));
    ui.click(project_row(&first));
    assert_eq!(ui.view().selected(), Some(&lower), "it's still showing, with its project collapsed");

    ui.press("alt-secondary-down");

    assert_eq!(ui.view().selected(), Some(&third), "the first one showing below where its row would be");
    assert!(!ui.has(row(&lower)), "which doesn't bring the project it left back");
    ui.press("alt-secondary-up");
    assert_eq!(ui.view().selected(), Some(&last), "around to the last, over the collapsed project's two workspaces");

    ui.click(project_row(&first));
    ui.click(project_row(&second));
    assert_eq!(ui.view().selected(), Some(&last));
    ui.press("alt-secondary-up");
    assert_eq!(ui.view().selected(), Some(&lower), "the last one showing above where its row would be");
    ui.press("alt-secondary-down");
    assert_eq!(ui.view().selected(), Some(&upper), "around to the first, over the collapsed project's two workspaces");
}

#[gpui_kit::test]
fn a_projects_workspaces_fold_away_under_what_slides_up_over_them_and_a_fold_turned_back_goes_on_from_where_it_got_to(
    cx: &mut TestAppContext,
) {
    let (hub, [first, second], [upper, lower, ..]) = two_projects_hub();
    let mut ui = open_on(cx, &hub);
    let (was, rows) = (top(&mut ui, project_row(&second)), top(&mut ui, row(&upper)));
    let goes = after_collapsed(&mut ui, &first);
    ui.allow_motion();
    ui.click(project_row(&first));
    ui.play(look::motion::PANEL / 8);
    let turned_at = top(&mut ui, project_row(&second));
    assert!(turned_at < was, "turned back: it had started up");

    ui.click(project_row(&first));

    assert_eq!(top(&mut ui, project_row(&second)), turned_at, "turned back: it doesn't jump");
    ui.play(look::motion::PANEL / 8);
    let back = top(&mut ui, project_row(&second));
    assert!(turned_at < back && back < was, "turned back: {back:?} isn't between {turned_at:?} and {was:?}");
    ui.settle(look::motion::PANEL / 4);
    assert_eq!(top(&mut ui, project_row(&second)), was, "turned back: it comes to rest where it was");
    assert!(ui.has(row(&upper)) && ui.has(row(&lower)), "turned back: with its workspaces showing");

    ui.click(project_row(&first));

    assert_eq!(
        top(&mut ui, project_row(&second)),
        was,
        "left to run: it starts from where it was, as no time has passed"
    );
    assert!(ui.has(row(&upper)) && ui.has(row(&lower)), "left to run: so both rows still show");
    ui.play(look::motion::PANEL / 2);
    let halfway = top(&mut ui, project_row(&second));
    assert!(goes < halfway && halfway < was, "left to run: {halfway:?} isn't between {goes:?} and {was:?}");
    assert_eq!(top(&mut ui, row(&upper)), rows, "left to run: the rows stay where they are");
    assert!(!ui.has(row(&lower)), "left to run: and the next project has covered the lower one");
    assert_eq!(ui.view().projects_folding(), 1, "left to run: halfway");
    ui.play(look::motion::PANEL);
    assert_eq!(top(&mut ui, project_row(&second)), goes, "left to run: it comes to rest under the collapsed project");
    assert!(!ui.has(row(&upper)), "left to run: with its workspaces put away");
    assert_eq!(ui.view().projects_folding(), 0, "left to run: the fold is over, so its rows are no longer lines");
    assert_eq!(ui.play(look::motion::PANEL), 0, "left to run: and nothing asks for another frame");
}

#[gpui_kit::test]
fn what_comes_after_a_long_project_slides_out_of_sight_as_it_opens_rather_than_going_at_once(cx: &mut TestAppContext) {
    let (hub, [first, second], _) = two_projects_hub();
    let made = Vec::from_fn(MORE_THAN_FIT, |i| with_a_chat(&hub, &first, &format!("more-{i}")));
    // The newest workspace, which is the first project's first row.
    let upper = made.last().unwrap();
    let mut ui = open_on(cx, &hub);
    assert!(!ui.has(project_row(&second)), "the second project is below the window");
    ui.click(project_row(&first));
    let was = top(&mut ui, project_row(&second));
    ui.allow_motion();

    ui.click(project_row(&first));

    assert_eq!(top(&mut ui, project_row(&second)), was, "it's still where it was, since no time has passed");
    assert!(!ui.has(row(upper)), "over the first project's workspaces, of which none shows yet");
    ui.play(look::motion::PANEL / 16);
    let moved = top(&mut ui, project_row(&second));
    assert!(moved > was, "it's on its way down, {moved:?} from {was:?}");
    ui.settle(look::motion::PANEL / 4);
    assert!(!ui.has(project_row(&second)), "and it's out of sight once it's there");
    assert!(ui.has(row(upper)));
}
