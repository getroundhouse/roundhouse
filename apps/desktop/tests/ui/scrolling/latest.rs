use client_core::fake_hub::events::{
    self, launched, printed, subagent_ended, subagent_started, subagents_listed, text, within,
};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, ElementId, ScrollDelta, TestAppContext, point, px};
use look::Region;
use look::motion::SCROLL;
use protocol::capability::calls::call::Runs;

use super::{A_FRAME, open_on_a_chat, open_on_a_long_chat, thumb, turns};
use crate::support::{FakeHub, Ui};

/// The fake agent's commands come with no description.
const COMMAND_LINE: &str = "Run";
const SUBAGENT_CALL: &str = "List what's here";

/// The list finds the end in sight as it lays the rows out, which is after the button is drawn.
#[gpui_kit::test]
fn scrolling_back_down_to_the_latest_row_takes_away_the_button_to_it(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_long_chat(cx);
    assert!(!shows(&mut ui), "there's no button at the latest row");

    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(300.0))));
    assert!(shows(&mut ui));

    // Near enough that the latest row's end is in sight.
    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(-299.5))));
    assert!(!shows(&mut ui), "the button is still there with the latest row's end in sight");
}

/// It goes as soon as it's clicked, so it isn't pressed again on the way.
#[gpui_kit::test]
fn the_button_slides_the_chat_down_to_the_latest_row(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_long_chat(cx);
    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(300.0))));
    assert!(shows(&mut ui));
    ui.allow_motion();
    let away = 1.0 - thumb(&ui);

    ui.click(button(&ui));

    assert!(ui.off(button(&ui)), "it's on its way out");
    assert!((1.0 - thumb(&ui) - away).abs() < f32::EPSILON, "nothing has moved yet");
    ui.play(SCROLL / 2);
    let left = (1.0 - thumb(&ui)) / away;
    assert!((left - 0.125).abs() < 0.01, "an eighth of the way is left halfway through, not {left}");
    ui.settle(A_FRAME);
    assert!((thumb(&ui) - 1.0).abs() < f32::EPSILON, "it's at the latest row, not at {}", thumb(&ui));
    assert!(!shows(&mut ui));
    assert_eq!(ui.play(A_FRAME), 0, "and nothing asks for another frame");
}

#[gpui_kit::test]
fn reduce_motion_takes_the_button_straight_to_the_latest_row(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_long_chat(cx);
    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(300.0))));
    assert!(shows(&mut ui));

    ui.click(button(&ui));

    assert!((thumb(&ui) - 1.0).abs() < f32::EPSILON, "it's at the latest row, not at {}", thumb(&ui));
    assert!(!shows(&mut ui));
}

#[gpui_kit::test]
fn reduce_motion_turned_on_partway_takes_the_scroll_the_rest_of_the_way_at_once(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_long_chat(cx);
    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(300.0))));
    assert!(shows(&mut ui));
    ui.allow_motion();
    ui.click(button(&ui));
    ui.play(SCROLL / 4);
    assert!(thumb(&ui) < 1.0, "it's partway");

    ui.cx.update(|cx| cx.set_reduce_motion(true));
    ui.play(A_FRAME);

    assert!((thumb(&ui) - 1.0).abs() < f32::EPSILON, "it's at the latest row, not at {}", thumb(&ui));
    assert!(!shows(&mut ui));
}

/// In a pane too narrow for the composer to be centred, the button could match its margin without following the
/// composer, so it's checked again in a pane the composer is centred in.
#[gpui_kit::test]
fn the_button_sits_on_the_composers_left_edge_just_above_it(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_long_chat(cx);
    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(300.0))));
    assert!(shows(&mut ui));
    on_the_composers_edge_just_above_it(&mut ui);

    ui.click("toggle-diff");

    assert!(shows(&mut ui), "it's still scrolled up");
    let (pane, composer) = (ui.bounds(Region::Transcript.id()), ui.bounds(Region::Composer.id()));
    assert!(composer.left() - pane.left() > px(16.0), "the composer isn't centred, at {:?}", composer.left());
    on_the_composers_edge_just_above_it(&mut ui);
}

/// A narrow pane has a tool call's line under it.
#[gpui_kit::test]
fn a_click_on_the_button_leaves_the_call_under_it_closed(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_chat_of_commands(cx);
    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(300.0))));
    assert!(shows(&mut ui));
    let middle = ui.bounds(Region::LatestButton.id()).center();
    let lines = ui.labelled(COMMAND_LINE);
    let under = lines.iter().find(|line| line.bounds().contains(&middle)).expect("a call's line under the button");
    let line = under.path().last().unwrap().clone();

    ui.click(button(&ui));

    let open = ui.cx.update_window(ui.handle, |_, window, _| window.try_find(line).and_then(|l| l.expanded())).unwrap();
    assert_eq!(open, Some(false), "the call under the button opened");
}

/// A subagent can't be prompted, so its tab has no composer.
#[gpui_kit::test]
fn in_a_subagent_s_tab_the_button_rests_above_the_tab_s_bottom_edge(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_subagent_s_work(cx);
    ui.wait("the button that opens the subagent tab", |ui| !ui.shown("open-subagent/").is_empty());
    let open = ui.shown("open-subagent/").remove(0);
    ui.click(open);
    ui.wait("the subagent's work", |ui| ui.labelled(SUBAGENT_CALL).len() > 10);
    ui.settle(A_FRAME);

    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(300.0))));

    ui.settle(A_FRAME);
    let (tab, button) = (ui.bounds(Region::Transcript.id()), ui.bounds(Region::LatestButton.id()));
    let room = tab.bottom() - button.bottom();
    assert!((room - px(8.0)).abs() < px(0.5), "it rests {room:?} above the tab's bottom edge, not 8px");
}

fn on_the_composers_edge_just_above_it(ui: &mut Ui<'_>) {
    let (button, composer) = (ui.bounds(Region::LatestButton.id()), ui.bounds(Region::Composer.id()));
    assert!(
        (button.left() - composer.left()).abs() < px(0.5),
        "it's at {:?}, not on the composer's edge at {:?}",
        button.left(),
        composer.left()
    );
    let room = composer.top() - button.bottom();
    assert!((room - px(8.0)).abs() < px(0.5), "it rests {room:?} above the composer, not 8px");
}

/// A few commands to a prompt, as a person would ask, open at its end. The hub goes with the test, so it's returned to
/// be kept.
fn open_on_a_chat_of_commands(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>) {
    let ran = |n: usize| {
        let call = format!("toolu-{n}");
        [events::command(&format!("msg-{n}"), &call, "echo signal", None), printed(&call, "signal\n")]
    };
    let prompt = ["tool:echo signal"; 20].join("; ");
    let turn = |turn: usize| (prompt.clone(), Vec::from_iter((0..20).flat_map(|n| ran(turn * 20 + n))));
    let (fake, ui, _) = open_on_a_chat(cx, turns(Vec::from_fn(3, turn)));
    (fake, ui)
}

/// Opens on a chat whose subagent made 60 calls, as the hub records the fake agent's `agent-calls:60:`. The hub goes
/// with the test, so it's returned to be kept.
fn open_on_a_subagent_s_work(cx: &mut TestAppContext) -> (FakeHub, Ui<'_>) {
    let (agent, asked) = ("toolu-agent", "Look around");
    let mut did = vec![
        events::subagent("msg-agent", agent, "Explore", asked, &format!("{asked}."), Runs::Background),
        subagent_started(agent, "Explore", asked, &format!("{asked}.")),
        subagents_listed(&[(agent, asked)]),
        launched(agent),
    ];
    for n in 0..60 {
        let call = format!("toolu-s{n}");
        let listing = events::command(&format!("sub-{n}"), &call, "ls", Some(SUBAGENT_CALL));
        did.extend([within(agent, listing), within(agent, printed(&call, "README.md\n"))]);
    }
    did.extend([
        subagent_ended(agent, "There's a README here.", 1_500),
        subagents_listed(&[]),
        text("msg-done", "done"),
    ]);
    let (fake, ui, _) = open_on_a_chat(cx, turns(vec![(format!("agent-calls:60:{asked}; say:done"), did)]));
    (fake, ui)
}

#[gpui_kit::test]
fn the_wheel_over_the_button_scrolls_the_chat(cx: &mut TestAppContext) {
    let (_fake, mut ui) = open_on_a_long_chat(cx);
    ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.0), px(300.0))));
    assert!(shows(&mut ui));
    let before = thumb(&ui);

    ui.scroll(button(&ui), ScrollDelta::Pixels(point(px(0.0), px(300.0))));
    ui.settle(A_FRAME);

    assert!(thumb(&ui) < before, "it went on up, to {} from {before}", thumb(&ui));
}

fn button(ui: &Ui<'_>) -> ElementId {
    let session = ui.cx.read_entity(&ui.transcript().unwrap(), |t, _| t.session_id().to_string());
    ElementId::from((ElementId::Name(session.into()), "jump-to-latest"))
}

/// Whether the button to jump to the latest shows, once everything has come to rest.
fn shows(ui: &mut Ui<'_>) -> bool {
    ui.settle(A_FRAME);
    let button = button(ui);
    ui.cx.update_window(ui.handle, |_, window, _| window.try_find(button).is_some()).unwrap()
}
