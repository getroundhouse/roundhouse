#![cfg(test)]

use client_core::fake_hub::World;
use client_core::fake_hub::events::{finished_turn, first_turn, text, user_prompt};
use gpui_kit::{ElementId, SharedString, TestAppContext};
use protocol::attachment::{Attachment, MediaType};
use protocol::model::{
    AttachmentId, LineCounts, Observation, Observed, Record, Rev, SessionStatus, Workspace, WorkspaceId,
    WorkspaceStatus,
};

use crate::support::{
    OFF_THE_ROWS, archive_button, open_on_the_world, pencil, sidebar_row as row, two_on_a_fake_hub, with_a_chat,
};

fn lines(id: &WorkspaceId) -> ElementId {
    ElementId::Name(SharedString::from(format!("lines-{id}")))
}

fn clock(id: &WorkspaceId) -> ElementId {
    ElementId::Name(SharedString::from(format!("row-cache-{id}")))
}

#[spec_link::spec(
    "home.md",
    "home-at-the-top-of-the-sidebar-shows-every-workspace-in-one-list-in-the-main-pane-beside-the-sidebar"
)]
#[spec_link::spec(
    "sidebar/rows.md",
    "a-workspace-s-row-shows-a-pencil-while-something-typed-or-attached-in-it-isn-t-sent"
)]
#[gpui_kit::test]
fn a_rows_pencil_shows_while_something_typed_in_it_isnt_sent(cx: &mut TestAppContext) {
    let (_fake, mut ui, [other, typed_in]) = two_on_a_fake_hub(cx);
    ui.show_from_its_row(&typed_in);
    ui.input("  ");
    ui.show_from_its_row(&other);
    assert!(!ui.has(pencil(&typed_in)), "spaces alone aren't a prompt");

    ui.show_from_its_row(&typed_in);
    ui.input("half typed");
    assert!(!ui.has(pencil(&typed_in)), "not on the workspace showing, whose composer is in view");
    ui.show_home();
    assert!(ui.visible(pencil(&typed_in)), "but while Home shows in its place");
    ui.show_from_its_row(&other);
    assert!(ui.visible(pencil(&typed_in)), "and once another workspace shows");
    assert!(!ui.has(pencil(&other)), "nothing's typed in that one");
    ui.hover(row(&typed_in));
    assert!(ui.visible(pencil(&typed_in)) && ui.visible(archive_button(&typed_in)), "it shows beside the button");
}

#[spec_link::spec("sidebar/rows.md", "the-end-of-a-workspace-s-row-is-always-in-one-order")]
#[gpui_kit::test]
fn a_rows_pencil_rests_in_its_buttons_place_and_slides_aside_while_the_button_shows(cx: &mut TestAppContext) {
    let (_fake, mut ui, [other, typed_in]) = two_on_a_fake_hub(cx);
    ui.show_from_its_row(&typed_in);
    ui.input("half typed");
    ui.show_from_its_row(&other);
    // Somewhere with no tooltip, which would ask for frames as it came.
    ui.hover(OFF_THE_ROWS);
    ui.allow_motion();
    let repo = ui.view().records().repos()[0].id.clone();
    let under = ui.bounds(ElementId::Name(format!("new-in-{repo}").into())).center().x;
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

    ui.hover(OFF_THE_ROWS);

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

#[spec_link::spec("sidebar/rows.md", "a-workspace-s-row-shows-how-many-lines-it-has-added-and-removed")]
#[spec_link::spec("sidebar/rows.md", "the-end-of-a-workspace-s-row-is-always-in-one-order")]
#[gpui_kit::test]
fn a_rows_lines_show_once_the_hub_has_read_them_and_slide_aside_for_its_button(cx: &mut TestAppContext) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let [read, current, not_read, unchanged] =
        ["ledger", "points", "relay", "siding"].map(|name| with_a_chat(&mut world, &repo, name));
    let observed = |workspace_id: &WorkspaceId, rev, added, removed, as_of_ms: Option<i64>| {
        let value = LineCounts { added, removed };
        let lines = match as_of_ms {
            Some(as_of_ms) => Observed::AsOf { value, as_of_ms },
            None => Observed::Current { value },
        };
        Observation::WorkspaceLines { workspace_id: workspace_id.clone(), lines, rev: Rev::new(rev) }
    };
    world.observations = vec![
        observed(&read, 1, 37_412, 1_250, Some(1_000)),
        observed(&current, 2, 3, 0, None),
        observed(&unchanged, 3, 0, 0, None),
    ];
    let (_fake, mut ui) = open_on_the_world(cx, world);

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

/// What's in the draft is a file alone, which is as much a draft as words are, and the hub held it before the app opened.
#[spec_link::spec("sidebar/rows.md", "the-end-of-a-workspace-s-row-is-always-in-one-order")]
#[spec_link::spec(
    "sidebar/rows.md",
    "a-workspace-s-row-shows-a-pencil-while-something-typed-or-attached-in-it-isn-t-sent"
)]
#[spec_link::spec("sidebar/rows.md", "a-workspace-s-row-shows-how-many-lines-it-has-added-and-removed")]
#[gpui_kit::test]
fn a_rows_end_is_its_lines_its_pencil_its_clock_then_its_button_and_has_no_clock_while_it_says_what_its_waiting_on(
    cx: &mut TestAppContext,
) {
    let mut world = World::default();
    let repo = world.repo("signals");
    let full = world.workspace(&repo, "ledger");
    let reply = first_turn(user_prompt("Look at the ledger."), [text("msg-1", "Done."), finished_turn(4, 0.01)]);
    let chat = world.chat(&full, SessionStatus::Idle, reply);
    world.cached(&chat, 51);
    let shot = Attachment {
        id: AttachmentId::from("shot-1"),
        name: "shot.png".into(),
        media_type: MediaType::Png,
        size_bytes: 3,
    };
    world.attachments.insert(shot.id.clone(), crate::attachments::png());
    world.sessions.iter_mut().find(|session| session.id == chat).unwrap().draft.files = vec![shot];
    let value = LineCounts { added: 3, removed: 1 };
    let lines_read = Observation::WorkspaceLines {
        workspace_id: full.clone(),
        lines: Observed::Current { value },
        rev: Rev::new(1),
    };
    world.observations.push(lines_read);
    let showing = with_a_chat(&mut world, &repo, "points");
    let (_fake, mut ui) = open_on_the_world(cx, world);
    ui.show_from_its_row(&showing);
    ui.hover(OFF_THE_ROWS);
    ui.wait("the row's end", |ui| ui.has(lines(&full)) && ui.has(pencil(&full)) && ui.has(clock(&full)));

    let (drawn_lines, drawn_pencil, drawn_clock) =
        (ui.bounds(lines(&full)), ui.bounds(pencil(&full)), ui.bounds(clock(&full)));
    assert!(drawn_lines.right() <= drawn_pencil.left(), "the lines, then the pencil");
    assert!(drawn_pencil.right() <= drawn_clock.left(), "the pencil, then the clock");
    ui.hover(row(&full));
    ui.settle(look::motion::FADE);
    assert!(ui.bounds(clock(&full)).right() <= ui.bounds(archive_button(&full)).left(), "the clock, then the button");

    let current = ui.view().records().workspace(&full).unwrap().clone();
    let going = Workspace { status: WorkspaceStatus::Archiving, rev: Rev::new(current.rev.get() + 1), ..current };
    ui.view().feed().unwrap().take_record(Record::Workspace(going));

    ui.wait("its row to say it's being archived", |ui| ui.shows_label(&format!("doing-{full}"), "Archiving…"));
    assert!(!ui.has(clock(&full)), "no clock while the row says what it's waiting on");
    assert!(!ui.has(lines(&full)), "nor its lines");
}
