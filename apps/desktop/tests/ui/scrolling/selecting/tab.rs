use client_core::fake_hub::events::{text, within};
use desktop::workspace_pane::Showing;
use gpui_kit::test::TestQueryExt as _;
use gpui_kit::{AppContext as _, ElementId, SharedString, TestAppContext, point, px};
use protocol::event::EventBody;

use super::super::{A_FRAME, turns};
use super::areas::{drawn, held_past, long};
use super::kinds::{ASKED, REPORT, SUBAGENT_LINE};
use super::made_up::{open_on_chats_of, subagent};
use super::{LAST, bounds, click, copy};
use crate::subagents::showing;
use crate::support::{FakeHub, Ui};

/// Its rows have none of the transcript's texts here, since its subagent's only words are its report's.
#[gpui_kit::test]
fn what_the_subagent_tab_says_it_was_asked_and_reported_is_selected_with_the_rest(cx: &mut TestAppContext) {
    let (_fake, mut ui) = in_its_tab(cx, ASKED);

    let asked = drawn(&mut ui, "what it was asked", "prompt/call/");
    let asked = bounds(&mut ui, asked);
    click(&mut ui, point(asked.left() + px(20.0), asked.top() + px(8.0)), 1);
    ui.press("secondary-a");

    assert_eq!(copy(&mut ui), format!("{ASKED}\n\n{REPORT}"));
}

/// It's long enough to be parsed on another thread, so it's drawn once its row has been measured again with it.
#[gpui_kit::test]
fn a_drag_held_past_a_long_ask_in_the_subagent_tab_scrolls_its_area_on(cx: &mut TestAppContext) {
    let asked = long(5);
    assert!(asked.len() > 4 * 1024, "parsed on another thread: {} bytes", asked.len());
    let (_fake, mut ui) = in_its_tab(cx, &asked);
    let pane = ui.pane().unwrap();
    let transcript = ui.cx.read_entity(&pane, |pane, _| pane.subagent_transcript()).unwrap();

    held_past(&mut ui, &transcript, "a long ask in the subagent tab", "prompt/call/");
}

/// The subagent's only words are its report, as the fake agent's subagent's are. The hub goes with the test, so it's
/// returned to be kept.
fn in_its_tab<'a>(cx: &'a mut TestAppContext, asked: &str) -> (FakeHub, Ui<'a>) {
    let call = "toolu-agent-1";
    let mut did = subagent(1, SUBAGENT_LINE, asked, REPORT);
    let ended = did.iter().position(|event| matches!(event, EventBody::SubagentEnded { .. })).unwrap();
    did.insert(ended, within(call, text("msg-subagent", REPORT)));
    did.push(text("msg-last", LAST));
    let chat = turns(vec![(format!("agent-calls:1:{SUBAGENT_LINE}; say:{LAST}"), did)]);
    let (fake, mut ui, _, _) = open_on_chats_of(cx, vec![chat]);
    open_its_tab(&mut ui, SharedString::from(format!("open-subagent/{call}")));
    (fake, ui)
}

/// Opens the subagent's tab, and waits until its own log has loaded and what it was asked and its report are drawn and
/// settled there.
fn open_its_tab(ui: &mut Ui<'_>, open: impl Into<ElementId>) {
    ui.click(open);
    ui.wait("the subagent tab", |ui| showing(ui) == Showing::Subagent);
    let pane = ui.pane().unwrap();
    let transcript = ui.cx.read_entity(&pane, |pane, _| pane.subagent_transcript()).unwrap();
    // Both draw on the tail row while the subagent's log still has zero rows. Until its own log has settled too, a
    // `reaches(last)` arriving during a drag can unload row 0 and drop the ask for a frame.
    ui.wait("the subagent's log, ask, and report laid out", |ui| {
        ui.settle(A_FRAME);
        let ready = ui.cx.read_entity(&transcript, |t, _| {
            t.row_count() > 0
                && t.list().loaded_rows() == t.list().row_count()
                && t.list().rows_to_measure() == 0
                && t.long_texts_parsed()
        });
        ready
            && ui
                .cx
                .update_window(ui.handle, |_, window, _| {
                    let elements = window.elements();
                    let drawn = |part: &str| {
                        elements.iter().any(|element| {
                            matches!(element.path().last(), Some(ElementId::Name(name)) if name.starts_with(part))
                                && element.bounds().size.height > px(0.0)
                        })
                    };
                    drawn("prompt/call/") && drawn("report/call/")
                })
                .unwrap()
    });
}
