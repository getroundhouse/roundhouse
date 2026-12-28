use desktop::workspace_pane::WorkspacePane;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, ScrollDelta, TestAppContext, point, px};
use protocol::event::EventBody;
use protocol::model::{Seq, SessionStatus};
use test_hub::TestHub;
use test_hub::events::{finished_turn, first_turn, text, turn_ending_with, user_prompt};

use super::{A_FRAME, long_reply, open_on_a_chat_saying, wait_for_the_list_to_settle};
use crate::support::{Ui, one_chat, open_on_the_chat};

/// Only the rows in the window, and a few to a frame of those out of sight, are measured again.
#[gpui_kit::test]
fn a_change_of_width_measures_what_shows_and_not_the_whole_session(cx: &mut TestAppContext) {
    /// More than a window holds with what's laid out past its ends, and far fewer than are loaded.
    const A_WINDOWFUL: u64 = 60;
    let (_fake, mut ui) = open_on_a_chat_saying(cx, 850, long_reply);
    let transcript = ui.transcript().unwrap();
    let drawn = |ui: &Ui<'_>| ui.cx.read_entity(&transcript, |t, _| t.list().rows_drawn());
    let to_measure = |ui: &Ui<'_>| ui.cx.read_entity(&transcript, |t, _| t.list().rows_to_measure());
    let loaded = ui.cx.read_entity(&transcript, |t, _| t.list().loaded_rows());
    assert!(u64::try_from(loaded).unwrap() > 2 * A_WINDOWFUL, "only {loaded} loaded");
    assert_eq!(to_measure(&ui), 0, "at rest, every loaded row has its height");
    let before = drawn(&ui);

    let pane = ui.pane().unwrap();
    ui.cx.update_entity(&pane, WorkspacePane::toggle_changes);
    ui.frame();

    let in_that_frame = drawn(&ui) - before;
    assert!(in_that_frame > 0 && in_that_frame < A_WINDOWFUL, "{in_that_frame} of {loaded} rows drawn at once");
    let left = to_measure(&ui);
    assert!(left > loaded / 2 && left < loaded, "{left} of {loaded} rows are left to measure after one frame");
    let before = drawn(&ui);
    ui.bring_the_next_frame();
    let (in_the_next, measured) = (drawn(&ui) - before, left - to_measure(&ui));
    assert!(
        measured > 0 && in_the_next < A_WINDOWFUL,
        "the next frame measured {measured} of the {left} rows left, and drew {in_the_next}"
    );
    ui.settle(A_FRAME);
    assert_eq!(to_measure(&ui), 0);
    assert_eq!(ui.play(A_FRAME), 0);
}

#[gpui_kit::test]
fn a_frame_at_rest_draws_only_the_rows_that_show(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_chat_saying(cx, 300, |i| format!("message {i}"));
    let transcript = ui.transcript().unwrap();
    let total = ui.cx.read_entity(&transcript, |t, _| t.row_count());
    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(2000.0))));
    ui.settle(A_FRAME);
    let window = ui.cx.update_window(ui.handle, |_, window, _| window.find("transcript").bounds()).unwrap();
    let top = ui.cx.read_entity(&transcript, |t, _| t.list().top());
    // The rows from the one at the window's top down to its bottom, but for those that show nothing.
    let showing_something = ui.cx.read_entity(&transcript, |t, _| {
        let (mut row_top, mut showing) = (-top.offset, 0);
        for row in top.row..total {
            if row_top >= window.size.height {
                break;
            }
            let height = t.list().row_height(row).unwrap();
            showing += usize::from(height > px(0.0));
            row_top += height;
        }
        showing
    });
    assert!(showing_something > 5, "only {showing_something} rows show");
    let drawn = |ui: &Ui<'_>| ui.cx.read_entity(&transcript, |t, _| t.list().rows_drawn());
    let before = drawn(&ui);

    ui.cx.update_entity(&transcript, |_, cx| cx.notify());
    ui.frame();

    assert_eq!(drawn(&ui) - before, u64::try_from(showing_something).unwrap());
}

/// A page of history that loads or is let go does put every height out of date, so a new row mustn't be taken for one.
#[gpui_kit::test]
fn a_row_the_agent_adds_puts_no_other_rows_height_out_of_date(cx: &mut TestAppContext) {
    // As many as load as the chat opens, which is what a row taken for a page would put out of date. With fewer, all
    // of them would be measured again by the time they're read.
    let hub = TestHub::new();
    let following = hub.following();
    let project = hub.project("signals");
    let workspace = hub.workspace(&project, "ledger");
    let mut events = Vec::new();
    for said in Vec::from_iter(0..420usize).chunks(25) {
        let said = said.iter().map(|&i| text(&format!("msg-{i}"), &format!("message {i}")));
        turn_ending_with(&mut events, user_prompt("Keep the ledger."), said, finished_turn(12, 0.04));
    }
    let session = hub.chat(&workspace, SessionStatus::Idle, events);
    let mut newest = hub.events_from(&session, Seq::default()).pop().unwrap();
    let mut ui = Ui::open_on(cx, &hub);
    ui.wait("the workspace", |ui| ui.transcript().is_some());
    let last = ui.row_of(&newest);
    wait_for_the_list_to_settle(&mut ui, last);
    let transcript = ui.transcript().unwrap();
    let to_measure = |ui: &Ui<'_>| ui.cx.read_entity(&transcript, |t, _| t.list().rows_to_measure());
    let (loaded, rows) = ui.cx.read_entity(&transcript, |t, _| (t.list().loaded_rows(), t.list().row_count()));
    assert_eq!(
        ui.cx.read_entity(&transcript, |t, _| t.log().loaded_items().len()),
        protocol::client::window::INITIAL_ITEMS as usize
    );
    assert!(loaded < rows && loaded > 100, "{loaded} of {rows} rows loaded");
    assert_eq!(to_measure(&ui), 0, "at rest, every loaded row has its height");

    let asked = following.send_after(&mut newest, user_prompt("say:one more thing"));
    following.send_after(&mut newest, EventBody::PromptTaken { prompt: asked.seq });
    following.send_after(&mut newest, text("msg-more", "one more thing"));
    following.send_after(&mut newest, finished_turn(12, 0.04));

    // The list itself is what's read.
    ui.wait("the reply", |ui| {
        ui.cx.read_entity(&transcript, |t, _| t.list().row_count() == rows + 4 && t.log().through() >= newest.seq)
    });

    assert_eq!(to_measure(&ui), 0, "rows put out of date by what the agent added");
}

/// They're painted over its transcript, which is cached. It's drawn again as the time so far goes on, every tenth of a
/// second.
#[gpui_kit::test]
fn a_working_chats_marks_move_without_drawing_its_rows_again(cx: &mut TestAppContext) {
    /// The frames drawn, over which the time so far goes on twice.
    const FRAMES: u32 = 12;
    let events = first_turn(user_prompt("Keep the ledger."), [text("msg-0", "Reading the ledger.")]);
    let (hub, chat) = one_chat(SessionStatus::Running, events);
    hub.working_for(&chat, 31_600);
    let mut ui = open_on_the_chat(cx, &hub, &chat);
    let transcript = ui.transcript().unwrap();
    let to_measure = |ui: &Ui<'_>| ui.cx.read_entity(&transcript, |t, _| t.list().rows_to_measure());
    ui.wait("every row measured", |ui| to_measure(ui) == 0);
    ui.allow_motion();
    ui.play(A_FRAME);
    let drawn = |ui: &Ui<'_>| ui.cx.read_entity(&transcript, |t, _| t.list().rows_drawn());

    let mut drawing_rows = 0;
    for _ in 0..FRAMES {
        let before = drawn(&ui);
        assert!(ui.play(A_FRAME) > 0, "the marks hold still");
        drawing_rows += u32::from(drawn(&ui) > before);
    }

    let ticks = (A_FRAME * FRAMES).as_millis().div_ceil(100);
    assert!(drawing_rows <= u32::try_from(ticks).unwrap(), "{drawing_rows} of {FRAMES} frames drew rows");
}
