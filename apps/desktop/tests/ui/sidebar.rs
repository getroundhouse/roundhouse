#![cfg(test)]

use gpui_kit::test::{TestEventExt as _, TestWindowExt as _};
use gpui_kit::{AppContext as _, ElementId, MouseButton, ScrollDelta, SharedString, TestAppContext, point, px};
use protocol::model::{
    LineCounts, Local, Observation, Observed, OwnPullRequest, PrState, Rev, WorkspaceId, WorkspaceStatus,
};
use protocol::worker::{ArchiveScript, RemoveWorkspace};
use test_hub::TestHub;

use crate::support::{MORE_THAN_FIT, Ui, home_row, pencil, sidebar_row as row, with_a_chat};

/// Off every row and the title, whose card would start to fade in while the pointer waits.
const ELSEWHERE: &str = look::Region::Transcript.id();

fn archive_button(id: &WorkspaceId) -> ElementId {
    ElementId::Name(SharedString::from(format!("archive-{id}")))
}

fn lines(id: &WorkspaceId) -> ElementId {
    ElementId::Name(SharedString::from(format!("lines-{id}")))
}

fn archived(ui: &Ui, id: &WorkspaceId) -> bool {
    let listed = ui.view().records().workspaces().iter().any(|w| &w.id == id && w.status == WorkspaceStatus::Archived);
    listed && ui.is_free()
}

fn two_on_a_hub(cx: &mut TestAppContext) -> (TestHub, Ui<'_>, [WorkspaceId; 2]) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let made = ["ledger", "points"].map(|name| with_a_chat(&hub, &project, name));
    let ui = Ui::open_on(cx, &hub);
    (hub, ui, made)
}

#[gpui_kit::test]
fn a_long_list_draws_only_the_workspaces_on_screen_and_scrolls_to_the_rest(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let made = Vec::from_fn(MORE_THAN_FIT, |i| with_a_chat(&hub, &project, &format!("more-{i}")));
    let mut ui = Ui::open_on(cx, &hub);
    // Each was worked in as it was made, so the sidebar lists the newest first.
    let (first, last) = (row(&made[MORE_THAN_FIT - 1]), row(&made[0]));

    assert!(ui.has(first.clone()));
    assert!(!ui.has(last.clone()), "a row below the bottom isn't drawn");

    // Over a row, since the kit's test window only finds what it records, and the list itself isn't.
    ui.scroll(first.clone(), ScrollDelta::Pixels(point(px(0.0), px(-10_000.0))));

    assert!(ui.has(last), "scrolling reaches the last row");
    assert!(!ui.has(first), "a row above the top isn't drawn");
}

#[gpui_kit::test]
fn a_rows_archive_button_shows_under_the_pointer_and_archives_it_without_opening_it_as_its_menu_does(
    cx: &mut TestAppContext,
) {
    let (hub, mut ui, [going, showing]) = two_on_a_hub(cx);
    ui.wait("the workspace", |ui| ui.view().selected() == Some(&showing) && ui.has("send"));
    let held = hub.hold_worker().of::<ArchiveScript>().of::<RemoveWorkspace>();
    ui.hover("send");
    assert!(!ui.visible(archive_button(&going)), "the pointer is elsewhere");
    assert!(!ui.visible(archive_button(&showing)), "not even the workspace showing has one");
    ui.hover(row(&going));
    assert!(ui.visible(archive_button(&going)), "the pointer is over its row");
    assert!(!ui.visible(archive_button(&showing)), "only the row under the pointer has one");

    ui.click(archive_button(&going));

    ui.wait("it to start archiving", |_| held.runs() == 1);
    // Held open, so nothing that comes once it's archived has moved the selection yet.
    assert_eq!(ui.view().selected(), Some(&showing), "pressing it doesn't also open the workspace");
    ui.hover("send");
    // The row says so from the record, which comes on the feed apart from the script, so it's waited for.
    ui.wait("its row to say so, wherever the pointer is", |ui| ui.shows_label(&format!("doing-{going}"), "Archiving…"));
    assert!(!ui.has(SharedString::from(format!("doing-{showing}"))), "the workspace showing isn't going");
    held.release();
    ui.wait("it to be archived", |ui| archived(ui, &going));
    assert!(!ui.has(row(&going)), "it leaves the list");

    ui.right_click(row(&showing));
    ui.click_menu_item("Archive");

    ui.wait("the one showing to be archived by its menu", |ui| archived(ui, &showing));
    assert!(!ui.has(row(&showing)), "it leaves the list, and only Home shows it");
}

#[gpui_kit::test]
fn a_workspace_being_archived_from_elsewhere_says_so_here_and_another_can_still_be_archived(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let [going, other] = ["ledger", "points"].map(|name| with_a_chat(&hub, &project, name));
    hub.update_workspace(&going, |w| w.status = WorkspaceStatus::Archiving);

    let mut ui = Ui::open_on(cx, &hub);

    ui.wait("its row to say so", |ui| ui.shows_label(&format!("doing-{going}"), "Archiving…"));
    assert!(ui.is_free(), "this app asked for nothing");
    ui.hover(row(&other));
    assert!(ui.on(archive_button(&other)), "so it can archive another");
}

/// A quick press is made as the pointer comes to rest, so it moves while the button is down.
#[gpui_kit::test]
fn a_rows_archive_button_stays_under_a_press_while_the_pointer_moves(cx: &mut TestAppContext) {
    let (hub, mut ui, [going, showing]) = two_on_a_hub(cx);
    ui.wait("the workspace", |ui| ui.view().selected() == Some(&showing) && ui.pane().is_some());
    let held = hub.hold_worker().of::<ArchiveScript>().of::<RemoveWorkspace>();
    ui.hover(row(&going));
    let button = archive_button(&going);

    let (drawn, at) = ui
        .cx
        .update_window(ui.handle, |_, window, cx| {
            let at = window.find(button.clone()).bounds().center();
            window.pointer_move(at, None, cx);
            window.pointer_down(at, MouseButton::Left, cx);
            let at = at + point(px(1.0), px(0.0));
            window.pointer_move(at, Some(MouseButton::Left), cx);
            (window.try_find(button.clone()).is_some(), at)
        })
        .unwrap();

    assert!(drawn, "the button is still there while it's held");

    ui.cx.update_window(ui.handle, |_, window, cx| window.pointer_up(at, MouseButton::Left, cx)).unwrap();

    ui.wait("it to start archiving", |_| held.runs() == 1);
    assert_eq!(ui.view().selected(), Some(&showing), "letting go doesn't open the workspace instead");
    held.release();
    ui.wait("it to be archived", |ui| archived(ui, &going));
}

/// A press on the row moves as it's made too, and the row then says the pointer has left, though it hasn't.
#[gpui_kit::test]
fn a_rows_archive_button_stays_while_the_row_is_pressed_and_goes_if_its_let_go_elsewhere(cx: &mut TestAppContext) {
    let (_fake, mut ui, [pressed, showing]) = two_on_a_hub(cx);
    show(&mut ui, &showing);
    let button = archive_button(&pressed);
    ui.hover(row(&pressed));
    let on_row = ui.bounds(row(&pressed)).center();
    let held = Some(MouseButton::Left);
    let press_and_move = |ui: &mut Ui| {
        ui.cx
            .update_window(ui.handle, |_, window, cx| {
                window.pointer_down(on_row, MouseButton::Left, cx);
                window.pointer_move(on_row + point(px(1.0), px(0.0)), held, cx);
            })
            .unwrap();
    };

    press_and_move(&mut ui);
    assert!(ui.has(button.clone()), "the button is still there while the row is held");
    let elsewhere = ui.bounds(ELSEWHERE).center();
    ui.cx
        .update_window(ui.handle, |_, window, cx| {
            window.pointer_move(elsewhere, held, cx);
            window.pointer_up(elsewhere, MouseButton::Left, cx);
        })
        .unwrap();
    assert!(!ui.has(button.clone()), "let go off the row, the pointer has left it");
    assert_eq!(ui.view().selected(), Some(&showing), "and that's no click");

    ui.hover(row(&pressed));
    press_and_move(&mut ui);
    let at = on_row + point(px(1.0), px(0.0));
    ui.cx.update_window(ui.handle, |_, window, cx| window.pointer_up(at, MouseButton::Left, cx)).unwrap();
    ui.wait("the workspace", |ui| ui.view().selected() == Some(&pressed));
    assert!(ui.has(button.clone()), "let go on the row, the pointer is still over it");
    ui.hover("workspaces-heading");
    assert!(!ui.has(button), "and it goes once the pointer does");
}

fn show(ui: &mut Ui, id: &WorkspaceId) {
    ui.click(row(id));
    ui.wait("the workspace", |ui| ui.view().selected() == Some(id) && ui.visible(ELSEWHERE) && ui.on("send"));
}

fn show_home(ui: &mut Ui) {
    ui.click("home");
    ui.wait("Home", |ui| ui.has("home-page"));
}

#[gpui_kit::test]
fn a_rows_pencil_shows_while_something_typed_in_it_isnt_sent(cx: &mut TestAppContext) {
    let (_fake, mut ui, [other, typed_in]) = two_on_a_hub(cx);
    show(&mut ui, &typed_in);
    ui.input("  ");
    show(&mut ui, &other);
    assert!(!ui.has(pencil(&typed_in)), "spaces alone aren't a prompt");

    show(&mut ui, &typed_in);
    ui.input("half typed");
    assert!(!ui.has(pencil(&typed_in)), "not on the workspace showing, whose composer is in view");
    show_home(&mut ui);
    assert!(ui.visible(pencil(&typed_in)), "but while Home shows in its place");
    show(&mut ui, &other);
    assert!(ui.visible(pencil(&typed_in)), "and once another workspace shows");
    assert!(!ui.has(pencil(&other)), "nothing's typed in that one");
    ui.hover(row(&typed_in));
    assert!(ui.visible(pencil(&typed_in)) && ui.visible(archive_button(&typed_in)), "it shows beside the button");
}

#[gpui_kit::test]
fn a_rows_pencil_goes_once_whats_typed_in_it_is_sent(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let typed_in = with_a_chat(&hub, &project, "ledger");
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.view().selected() == Some(&typed_in) && ui.on("send"));
    ui.input("half typed");
    show_home(&mut ui);
    assert!(ui.visible(pencil(&typed_in)), "while it isn't sent");

    show(&mut ui, &typed_in);
    ui.press("enter");

    ui.wait("the prompt to be taken", |ui| ui.composer_text().is_empty());
    // The composer empties as the prompt goes, and a prompt on its way is still unsent, so the pencil stays until the
    // hub has it.
    let (chat, app_hub) = (ui.active_chat(), ui.view().hub().clone());
    ui.wait("the hub to have the prompt", |_| !app_hub.is_sending(&chat));
    show_home(&mut ui);
    assert!(!ui.has(pencil(&typed_in)), "sending it leaves nothing unsent");
}

#[gpui_kit::test]
fn a_rows_pencil_rests_in_its_buttons_place_and_slides_aside_while_the_button_shows(cx: &mut TestAppContext) {
    let (_fake, mut ui, [other, typed_in]) = two_on_a_hub(cx);
    show(&mut ui, &typed_in);
    ui.input("half typed");
    show(&mut ui, &other);
    // Somewhere with no tooltip, which would ask for frames as it came.
    ui.hover(ELSEWHERE);
    ui.allow_motion();
    let project = ui.view().records().projects()[0].id.clone();
    let under = ui.bounds(ElementId::Name(format!("new-in-{project}").into())).center().x;
    let (pencil, button) = (pencil(&typed_in), archive_button(&typed_in));
    let rests = ui.bounds(pencil.clone());
    assert_eq!(rests.center().x, under, "under the project's button, where its own button goes");

    ui.hover(row(&typed_in));

    assert_eq!(ui.bounds(button.clone()).center().x, under, "the button is in its place at once, to be pressed");
    assert_eq!(ui.bounds(pencil.clone()), rests, "and the pencil sets off from where it was");
    ui.play(look::motion::FADE / 4);
    let aside = ui.bounds(button.clone()).left();
    let partway = ui.bounds(pencil.clone()).right();
    assert!(aside < partway && partway < rests.right(), "partway aside: {partway:?}");
    ui.settle(look::motion::FADE);
    assert_eq!(ui.bounds(pencil.clone()).right(), aside, "it ends against the button");

    ui.hover(ELSEWHERE);

    assert_eq!(ui.bounds(pencil.clone()).right(), aside, "it sets off back from there");
    ui.play(look::motion::FADE / 4);
    let partway = ui.bounds(pencil.clone()).right();
    assert!(aside < partway && partway < rests.right(), "partway back: {partway:?}");
    assert!(ui.has(button.clone()), "the button is still fading");
    ui.settle(look::motion::FADE);
    assert_eq!(ui.bounds(pencil.clone()), rests, "back where it rests");
    assert!(!ui.has(button), "and the button has gone");
    assert_eq!(ui.play(look::motion::FADE), 0, "nothing asks for another frame");
}

#[gpui_kit::test]
fn a_rows_lines_show_once_the_hub_has_read_them_and_slide_aside_for_its_button(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let [read, current, not_read, unchanged] =
        ["ledger", "points", "relay", "siding"].map(|name| with_a_chat(&hub, &project, name));
    let observed = |workspace_id: &WorkspaceId, added, removed, as_of_ms: Option<i64>| {
        let value = LineCounts { added, removed };
        let lines = match as_of_ms {
            Some(as_of_ms) => Observed::AsOf { value, as_of_ms },
            None => Observed::Current { value },
        };
        Observation::WorkspaceLines { workspace_id: workspace_id.clone(), lines, rev: Rev::default() }
    };
    hub.observe(observed(&read, 37_412, 1_250, Some(1_000)));
    hub.observe(observed(&current, 3, 0, None));
    hub.observe(observed(&unchanged, 0, 0, None));
    let mut ui = Ui::open_on(cx, &hub);

    ui.wait("the lines read", |ui| ui.has(lines(&read)));

    assert!(ui.shows_label(&format!("lines-{read}"), "37,412 lines added and 1,250 removed, as last read"));
    assert!(ui.shows_label(&format!("lines-{current}"), "3 lines added"));
    assert!(!ui.has(lines(&not_read)), "nothing while they're not known");
    assert!(!ui.has(lines(&unchanged)), "nothing for no changes");
    let alone = ui.bounds(lines(&read));
    ui.hover(row(&read));
    ui.settle(look::motion::FADE);
    let button = ui.bounds(archive_button(&read));
    assert!(alone.right() > button.left() && ui.bounds(lines(&read)).right() <= button.left(), "aside for the button");
}

#[gpui_kit::test]
fn nothing_else_is_archived_or_restored_while_a_workspace_is_being_archived(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let [earlier, other, id] = ["earlier", "other", "merged"].map(|name| with_a_chat(&hub, &project, name));
    hub.update_workspace(&earlier, |w| w.status = WorkspaceStatus::Archived);
    // Merged, so the pull request's bar offers Archive too.
    let mut pr = protocol::fixtures::pull_request(7);
    pr.summary.said.state = PrState::Merged;
    let merged = OwnPullRequest { pull_request: pr, local: Local::default() };
    hub.set_pull_request(&id, Some(&merged));
    let client = hub.connect("test").unwrap();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the pull request's Archive", |ui| ui.shows_label("pull-request-action", "Archive"));
    let held = hub.hold_worker().of::<ArchiveScript>().of::<RemoveWorkspace>();

    ui.press("secondary-shift-a");
    ui.wait("it to start archiving", |_| held.runs() == 1);
    assert!(ui.off("pull-request-action"), "the pull request's Archive can't be pressed meanwhile");
    // The record says why, and it comes on the feed apart from the script, so it's waited for.
    ui.wait("the row to say why, in place of its button", |ui| ui.shows_label(&format!("doing-{id}"), "Archiving…"));
    assert!(ui.shows_label("pull-request-action", "Archiving…"), "and the pull request's Archive does too");
    ui.hover(row(&other));
    assert!(ui.off(archive_button(&other)), "another row's can't be pressed either");
    ui.press("secondary-shift-a");
    ui.click("home");
    assert!(ui.off(SharedString::from(format!("home-restore-{earlier}"))));
    ui.click(home_row(&earlier));
    ui.wait("the archive to open while another workspace is being archived", |ui| ui.has("restore-workspace"));
    assert!(ui.off("restore-workspace"));
    held.release();

    ui.wait("the workspace to be archived and the action to finish", |ui| archived(ui, &id));
    assert_eq!(hub.asked().count("Workspaces.archive"), 1);
    assert_eq!(hub.asked().count("Workspaces.restore"), 0);
    assert_eq!(held.runs(), 1, "the second press didn't archive it again");
    assert_eq!(ui.view().latest_error(), None);
    let workspaces = test_hub::listed_workspaces(&client).workspaces;
    let restored = workspaces.iter().any(|w| w.id == earlier && w.status != WorkspaceStatus::Archived);
    assert!(!restored, "pressing an archived row meanwhile didn't restore it");
}

#[gpui_kit::test]
fn the_workspace_the_selection_falls_back_to_is_followed_at_its_own_level(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let [first, second] = ["ledger", "points"].map(|name| with_a_chat(&hub, &project, name));
    let following = hub.following();

    let mut ui = Ui::open_on(cx, &hub);

    ui.wait("a workspace to be selected", |ui| ui.view().selected().is_some());
    let selected = ui.view().selected().cloned().unwrap();
    assert!(selected == first || selected == second, "{selected}");
    let followed = move || following.any(|level| *level == protocol::model::Level::Workspace { id: selected.clone() });
    ui.wait("it to be followed at its own level", |_| followed());
}

#[gpui_kit::test]
fn a_hidden_pane_lets_go_of_the_previous_workspace_directory_and_chat_reads(cx: &mut TestAppContext) {
    let hub = TestHub::new();
    let project = hub.project("signals");
    let [other, next, first] = ["other", "next", "first"].map(|name| with_a_chat(&hub, &project, name));
    let mut ui = Ui::open_on(cx, &hub);
    let showing = |ui: &mut Ui, id: &WorkspaceId| ui.view().selected() == Some(id) && ui.on("send");
    ui.wait("the first pane", |ui| showing(ui, &first));
    let chat = ui.active_chat();
    let old = std::sync::Arc::downgrade(ui.view().records().workspaces().iter().find(|r| r.id == other).unwrap());
    ui.click(row(&next));
    ui.wait("the next pane", |ui| showing(ui, &next));
    hub.update_workspace(&other, |workspace| workspace.name = "revised".into());
    ui.wait("the previous directory to be released", |_| old.upgrade().is_none());
    let pane = ui.view().panes.get(&first).cloned().unwrap();
    assert!(ui.cx.read_entity(&pane, |p, _| p.chat().is_none()));

    let reads = ["Chats.meta", "ChatControls.state", "Chats.background", "Prompts.queue"]
        .map(|method| (method, hub.wire().hold_seven_requests(method)));
    ui.click(row(&first));
    for (method, gate) in reads {
        ui.wait(method, |_| gate.held() > 0);
        gate.let_go();
    }
    ui.wait("return to the first pane", |ui| showing(ui, &first));
    assert_eq!(ui.active_chat(), chat);
}
