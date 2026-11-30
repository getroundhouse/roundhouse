use super::super::{A_FRAME, press, settle_at_the_end};
use super::kinds::settled_at_its_last_row;
use super::made_up::{Said, open_on_a_chat, open_on_chats, prose, reply};
use crate::support::{Stack, Ui, scrollbar_thumb_is_painted, under_the_point};
use crate::tools::COMMAND_LINE;
use gpui_kit::base::TextSelection;
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{
    AppContext as _, Bounds, ClipboardItem, ElementId, InputEvent as _, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Pixels, ScrollDelta, TestAppContext, point, px,
};
use protocol::event::EventBody;
use protocol::model::SessionId;

/// A reply the tests find by what it says.
pub(super) const LAST: &str = "Signal boxes keep ledgers, and the lever frame holds each route clear.";
/// What a command prints, in words nothing else in the chat says but the prompt that runs it.
pub(super) const PRINTED: &str = "the-points-are-set";
/// The command that prints it.
const ECHO: &str = "echo the-points-are-set";

/// How many frames the pointer is held past the bottom edge, and then twice that past the top, to go back past where
/// it started.
const HELD: u16 = 60;

#[gpui_kit::test]
fn dragging_a_selection_past_the_windows_edge_scrolls_on_either_way_and_keeps_it(cx: &mut TestAppContext) {
    // Short prompts, each answered by a run of replies of a few paragraphs.
    let turns = Vec::from_fn(8, |prompt| {
        (format!("Keep ledger {prompt}."), Vec::from_fn(25, |reply| prose(3, prompt * 25 + reply)))
    });
    let (_hub, mut ui, window) = open_on_a_chat(cx, turns);
    // Some way up from the end, so there's room to scroll either way.
    for _ in 0..20 {
        ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.), px(300.))));
    }
    ui.settle(A_FRAME);
    let start = a_reply(&ui, window);
    let held = Some(MouseButton::Left);
    press(&mut ui, MouseDownEvent { button: MouseButton::Left, position: start, click_count: 1, ..Default::default() });
    press(
        &mut ui,
        MouseMoveEvent { position: point(start.x, start.y + px(20.)), pressed_button: held, ..Default::default() },
    );
    let first = copy(&mut ui);

    let below = point(start.x, window.bottom() + px(40.));
    press(&mut ui, MouseMoveEvent { position: below, pressed_button: held, ..Default::default() });
    let going_down = hold(&mut ui, HELD.into());
    let down = copy(&mut ui);
    let above = point(start.x, window.top() - px(40.));
    press(&mut ui, MouseMoveEvent { position: above, pressed_button: held, ..Default::default() });
    let going_up = hold(&mut ui, (2 * HELD).into());
    let up = copy(&mut ui);
    press(&mut ui, MouseUpEvent { button: MouseButton::Left, position: above, click_count: 1, ..Default::default() });
    let released = copy(&mut ui);
    ui.press("secondary-a");
    let all = copy(&mut ui);

    let moved = |steps: &[Pixels]| steps.last().copied().unwrap_or_default() - steps[0];
    let (moved_down, moved_up) = (moved(&going_down), moved(&going_up));
    assert!(!first.is_empty(), "a drag within the window selects");
    assert!(moved_down > px(f32::from(HELD) * 12.), "held below, it went down {moved_down:?}");
    // By then the row it started in is well above the window, and isn't drawn.
    assert!(down.starts_with(&first), "what's selected still starts where it did: {:?}", head(&down));
    assert!(down.len() > first.len() + 1000, "and goes on past what the window held: {} bytes", down.len());
    assert!(moved_up < -(moved_down + px(500.)), "held above, it went back up past where it started: {moved_up:?}");
    assert!(!up.contains(&first), "what's selected now ends where it started: {:?}", head(&up));
    assert!(all.contains(&format!("{up}{down}")), "just where the drag down began");
    assert!(up.len() > 1000, "and starts well above it: {} bytes", up.len());
    assert_eq!(released, up, "and it stays selected once the button's up");
}

/// A drag in a chat that stops showing, such as for another chat, is over, as the button can come up where the chat
/// can't hear it. So with the pointer left past the window's edge, the chat doesn't scroll on once it's back.
#[gpui_kit::test]
fn a_drag_is_over_once_its_chat_has_not_shown(cx: &mut TestAppContext) {
    let replies = Vec::from_fn(25, |reply| prose(3, reply));
    let other = vec![("Keep another ledger.".to_owned(), vec![reply("Kept.")])];
    let (_hub, mut ui, chats, window) = open_on_chats(cx, vec![vec![("Keep the ledger.".to_owned(), replies)], other]);
    let (session, other) = (&chats[0], &chats[1]);
    for _ in 0..10 {
        ui.scroll("transcript", ScrollDelta::Pixels(point(px(0.), px(300.))));
    }
    ui.settle(A_FRAME);
    let start = a_reply(&ui, window);
    let held = Some(MouseButton::Left);
    press(&mut ui, MouseDownEvent { button: MouseButton::Left, position: start, click_count: 1, ..Default::default() });
    let below = point(start.x, window.bottom() + px(40.));
    press(&mut ui, MouseMoveEvent { position: below, pressed_button: held, ..Default::default() });
    let before = hold(&mut ui, 5);

    ui.activate_chat(other);
    ui.play(A_FRAME);
    ui.activate_chat(session);
    let back = hold(&mut ui, 30);

    let moved = |steps: &[Pixels]| steps.last().copied().unwrap_or_default() - steps[0];
    assert!(moved(&before) > px(10.), "the drag was scrolling the chat before: {:?}", moved(&before));
    assert!(moved(&back).abs() < px(1.), "and once it was back, it stayed where it was: {:?}", moved(&back));
}

/// One selection runs through all of the chat's text: a drag from one reply into the next selects what the opened call
/// between them shows, its command and what it printed, and a copy has each where it's shown, a blank line apart.
#[gpui_kit::test]
fn a_drag_from_one_reply_into_the_next_selects_the_call_between_too(cx: &mut TestAppContext) {
    let (first, second) = ("Signal boxes keep ledgers of every train.", "The lever frame holds each route clear.");
    let said = vec![reply(first), Said::Command(ECHO, PRINTED), reply(second)];
    let (_hub, mut ui, _) = open_on_a_chat(cx, vec![("Check the points.".to_owned(), said)]);
    ui.click_labelled(COMMAND_LINE, 0);
    let window = settled_at_its_last_row(&mut ui);
    let (from, to) = (on_the_reply_saying(&ui, window, first), on_the_reply_saying(&ui, window, second));

    let (button, held) = (MouseButton::Left, Some(MouseButton::Left));
    press(&mut ui, MouseDownEvent { button, position: from, click_count: 1, ..Default::default() });
    // Across all of the call between, wherever its words are drawn, and on into the next reply.
    let mut y = from.y;
    while y < to.y {
        for x in [window.left() + px(40.), window.center().x, window.right() - px(60.)] {
            press(&mut ui, MouseMoveEvent { position: point(x, y), pressed_button: held, ..Default::default() });
        }
        y += px(6.);
    }
    let to = point(to.x + px(100.), to.y);
    press(&mut ui, MouseMoveEvent { position: to, pressed_button: held, ..Default::default() });
    let kit_s = ui.cx.update_window(ui.handle, |_, window, cx| TextSelection::has_selection(window, cx)).unwrap();
    press(&mut ui, MouseUpEvent { button, position: to, click_count: 1, ..Default::default() });
    let copied = copy(&mut ui);

    assert!(!kit_s, "the kit's own selection has none of it");
    let between = format!("\n\necho {PRINTED}\n\n{PRINTED}\n\n");
    let (before, after) = copied.split_once(&between).unwrap_or_else(|| panic!("the call isn't in {copied:?}"));
    assert!(!before.is_empty() && first.ends_with(before), "from the first reply: {copied:?}");
    assert!(!after.is_empty() && second.starts_with(after), "into the second: {copied:?}");
}

/// A press on the scrollbar scrolls, and leaves what's selected as it was, so the far end of it can be scrolled to.
#[gpui_kit::test]
fn a_press_on_the_scrollbar_keeps_what_s_selected(cx: &mut TestAppContext) {
    let said = vec![prose(12, 1), prose(12, 2), reply(LAST)];
    let (_hub, mut ui, window) = open_on_a_chat(cx, vec![("Keep the ledger.".to_owned(), said)]);
    let on_it = on_the_reply_saying(&ui, window, LAST);
    click(&mut ui, on_it, 2);
    let word = copy(&mut ui);

    let at = point(window.right() - px(8.), window.bottom() - px(30.));
    let transcript = ui.transcript().unwrap();
    let button = MouseButton::Left;
    let (under, viewport, shown) = ui
        .cx
        .update_window(ui.handle, |_, window, cx| {
            // Dispatch uses the last frame. Read it here, before the press can change what the next frame draws.
            let viewport = transcript.read(cx).list().viewport();
            let shown = scrollbar_thumb_is_painted(window, viewport, cx);
            let under = under_the_point(window, at);
            window.dispatch_event(
                MouseDownEvent { button, position: at, click_count: 1, ..Default::default() }.to_platform_input(),
                cx,
            );
            (under, viewport, shown)
        })
        .unwrap();
    ui.frame();
    press(&mut ui, MouseUpEvent { button, position: at, click_count: 1, ..Default::default() });

    assert!(!word.is_empty(), "a word was selected");
    assert_eq!(
        copy(&mut ui),
        word,
        "and still is after a press at {at:?}. Transcript viewport: {viewport:?}. Scrollbar thumb painted: {shown}. Under the press: {under}"
    );
}

/// A double click selects the word it's on, a triple click its paragraph, and Cmd-A, in a chat a press has given
/// focus, all of the words the chat has, the person's and the agent's, in order.
#[gpui_kit::test]
fn a_word_a_paragraph_or_everything_written_can_be_selected(cx: &mut TestAppContext) {
    let prompt = "Keep the ledger.";
    let said = vec![reply("The first reply"), prose(3, 1), reply(LAST)];
    let (_hub, mut ui, window) = open_on_a_chat(cx, vec![(prompt.to_owned(), said)]);
    let on_it = on_the_reply_saying(&ui, window, LAST);

    click(&mut ui, on_it, 2);
    let word = copy(&mut ui);
    click(&mut ui, on_it, 3);
    let paragraph = copy(&mut ui);
    let all = everything(&mut ui, on_it);

    assert!(!word.is_empty() && !word.contains(' ') && LAST.contains(&word), "a word of it: {word:?}");
    assert_eq!(paragraph, LAST, "all of its paragraph");
    let first = format!("{prompt}\n\nThe first reply\n\n");
    assert!(all.starts_with(&first), "the prompt, then every reply, from the first: {:?}", head(&all));
    assert!(all.ends_with(LAST), "to the last");
}

/// A shift-click selects from where a press started what's selected to where it's clicked.
#[gpui_kit::test]
fn a_shift_click_selects_from_where_a_press_was_to_it(cx: &mut TestAppContext) {
    let (first, second) = ("Signal boxes keep ledgers of every train.", "The lever frame holds each route clear.");
    let said = vec![reply(first), prose(3, 1), reply(second)];
    let (_hub, mut ui, window) = open_on_a_chat(cx, vec![("Keep the ledger.".to_owned(), said)]);
    let (from, to) = (on_the_reply_saying(&ui, window, first), on_the_reply_saying(&ui, window, second));

    click(&mut ui, from, 1);
    let pressed = copy(&mut ui);
    shift_click(&mut ui, to);
    let extended = copy(&mut ui);

    assert_eq!(pressed, "", "a click selects nothing");
    let (start, end) = (extended.split("\n\n").next().unwrap(), extended.rsplit("\n\n").next().unwrap());
    assert!(first.ends_with(start) && start.len() < first.len(), "from where it was: {:?}", head(&extended));
    assert!(second.starts_with(end) && !end.is_empty(), "to where the shift-click was: {:?}", tail(&extended));
    assert!(extended.split("\n\n").count() > 2, "with what's between");
}

/// A click on a link opens it, but a drag that selects some of a reply and ends on a link doesn't. A link that names a
/// definition elsewhere in the text goes where the definition says, as in the kit's text view.
#[gpui_kit::test]
fn a_click_opens_a_link_where_it_or_its_definition_says_but_a_drag_that_ends_on_one_selects(cx: &mut TestAppContext) {
    let linked = "[Signal boxes](https://example.com/boxes) keep ledgers, and the lever frame holds each route clear.";
    let by_reference = "[The lever frame][frame] holds each route.\n\n[frame]: https://example.com/frame";
    let said = vec![reply(linked), reply(by_reference)];
    let (_hub, mut ui, window) = open_on_a_chat(cx, vec![("Keep the ledger.".to_owned(), said)]);
    let on_the_link = on_the_reply_saying(&ui, window, linked);
    let along = point(on_the_link.x + px(200.), on_the_link.y);
    let on_the_reference = on_the_reply_saying(&ui, window, by_reference);

    let (button, held) = (MouseButton::Left, Some(MouseButton::Left));
    press(&mut ui, MouseDownEvent { button, position: along, click_count: 1, ..Default::default() });
    press(&mut ui, MouseMoveEvent { position: on_the_link, pressed_button: held, ..Default::default() });
    press(&mut ui, MouseUpEvent { button, position: on_the_link, click_count: 1, ..Default::default() });
    let dragged = ui.cx.opened_url();
    let selected = copy(&mut ui);
    click(&mut ui, on_the_link, 1);
    let clicked = ui.cx.opened_url();
    click(&mut ui, on_the_reference, 1);
    let referred = ui.cx.opened_url();

    assert_eq!(dragged, None, "the drag opened nothing");
    assert!(selected.contains("boxes keep"), "it selected from the link on: {selected:?}");
    assert_eq!(clicked.as_deref(), Some("https://example.com/boxes"), "a click opens it");
    assert_eq!(referred.as_deref(), Some("https://example.com/frame"), "and one by reference, its definition's");
}

#[gpui_kit::test]
fn what_s_selected_in_a_chat_copies_from_the_composer_while_nothing_is_selected_there(cx: &mut TestAppContext) {
    let (_hub, mut ui, window) = open_on_a_chat(cx, vec![("Keep the ledger.".to_owned(), vec![reply(LAST)])]);
    let on_it = on_the_reply_saying(&ui, window, LAST);

    click(&mut ui, on_it, 3);
    ui.click("composer");
    ui.input("half typed");
    assert_eq!(copy(&mut ui), LAST, "with nothing selected in the composer, Cmd-C copies the chat's selection");

    ui.press("secondary-a");
    assert_eq!(copy(&mut ui), "half typed", "with text selected in the composer, Cmd-C copies that");
}

/// The app, open on the stack's chat.
pub(super) fn open<'a>(cx: &'a mut TestAppContext, stack: &Stack) -> Ui<'a> {
    let mut ui = Ui::open(cx, stack);
    ui.wait("the workspace", |ui| ui.transcript().is_some());
    ui
}

/// Where the transcript is, once its list has settled at the end of `session`.
pub(super) fn settled(ui: &mut Ui<'_>, stack: &Stack, session: &SessionId) -> Bounds<Pixels> {
    settle_at_the_end(ui, stack, session);
    ui.cx.update_window(ui.handle, |_, window, _| window.find("transcript").bounds()).unwrap()
}

/// Where the element `id` was drawn last.
pub(super) fn bounds(ui: &mut Ui<'_>, id: ElementId) -> Bounds<Pixels> {
    ui.cx.update_window(ui.handle, |_, window, _| window.find(id).bounds()).unwrap()
}

/// Presses the button at `at`, and lets it go, as the `clicks`th click in a row.
pub(in crate::scrolling) fn click(ui: &mut Ui<'_>, at: gpui_kit::Point<Pixels>, clicks: usize) {
    let button = MouseButton::Left;
    press(ui, MouseDownEvent { button, position: at, click_count: clicks, ..Default::default() });
    press(ui, MouseUpEvent { button, position: at, click_count: clicks, ..Default::default() });
}

/// Presses the button at `at` with shift held, and lets it go.
pub(super) fn shift_click(ui: &mut Ui<'_>, at: gpui_kit::Point<Pixels>) {
    let (button, modifiers) = (MouseButton::Left, Modifiers { shift: true, ..Default::default() });
    press(ui, MouseDownEvent { button, position: at, click_count: 1, modifiers, ..Default::default() });
    press(ui, MouseUpEvent { button, position: at, click_count: 1, modifiers });
}

/// A point on the first line of what the end of the chat draws, which is in the window.
pub(super) fn on_the_end_of_the_chat(ui: &Ui<'_>, window: Bounds<Pixels>) -> gpui_kit::Point<Pixels> {
    let transcript = ui.transcript().unwrap();
    ui.cx.read_entity(&transcript, |t, _| {
        let list = t.list();
        let top = list.top();
        let above: Pixels = (top.row..list.row_count() - 1).map(|row| list.row_height(row).unwrap_or_default()).sum();
        point(window.left() + px(40.), window.top() - top.offset + above + px(12.))
    })
}

/// A point on the first line of the first reply from the top of the window that says `text` and has that line in the
/// window. Two replies can say the same, and the higher one's first line can be above the window, where a press
/// would miss it.
pub(super) fn on_the_reply_saying(ui: &Ui<'_>, window: Bounds<Pixels>, text: &str) -> gpui_kit::Point<Pixels> {
    let transcript = ui.transcript().unwrap();
    ui.cx.read_entity(&transcript, |t, _| {
        let list = t.list();
        let top = list.top();
        let mut y = window.top() - top.offset;
        let mut out_of_view = Vec::new();
        for row in top.row..list.row_count() {
            let says = t.event_at(row).is_some_and(|event| match event.body {
                EventBody::Assistant { blocks, .. } => blocks.iter().any(
                    |block| matches!(block, protocol::event::ContentBlock::Text { text: said, .. } if said == text),
                ),
                _ => false,
            });
            let on_it = point(window.left() + px(40.), y + px(12.));
            if says && window.contains(&on_it) {
                return on_it;
            }
            if says {
                out_of_view.push(row);
            }
            y += list.row_height(row).unwrap_or_default();
        }
        panic!("no reply saying {text:?} has its first line in the window, though rows {out_of_view:?} say it")
    })
}

/// What's selected, as a copy has it, with the keys the kit copies with where the tests run. The clipboard's emptied
/// first, so a copy of nothing doesn't read as the last.
pub(in crate::scrolling) fn copy(ui: &mut Ui<'_>) -> String {
    ui.cx.write_to_clipboard(ClipboardItem::new_string(String::new()));
    ui.press("secondary-c");
    ui.cx.read_from_clipboard().and_then(|item| item.text()).unwrap_or_default()
}

/// Everything Cmd-A selects, as a copy has it, with the chat given the focus by a click at `at`, on one of its texts.
pub(super) fn everything(ui: &mut Ui<'_>, at: gpui_kit::Point<Pixels>) -> String {
    click(ui, at, 1);
    ui.press("secondary-a");
    copy(ui)
}

/// The start of `text`, to say what a copy held.
pub(super) fn head(text: &str) -> String {
    text.chars().take(80).collect()
}

/// The end of `text`, to say what a copy held.
pub(super) fn tail(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    chars[chars.len().saturating_sub(80)..].iter().collect()
}

/// A point on the text of a reply in the upper half of the window, by the heights of the rows above it.
fn a_reply(ui: &Ui<'_>, window: Bounds<Pixels>) -> gpui_kit::Point<Pixels> {
    let transcript = ui.transcript().unwrap();
    ui.cx.read_entity(&transcript, |t, _| {
        let list = t.list();
        let top = list.top();
        let mut y = window.top() - top.offset;
        for row in top.row..list.row_count() {
            let height = list.row_height(row).unwrap_or_default();
            let reply = t.event_at(row).is_some_and(|event| matches!(event.body, EventBody::Assistant { .. }));
            if reply && height > px(60.) && y > window.top() + px(20.) && y < window.center().y {
                return point(window.left() + px(40.), y + px(12.));
            }
            y += height;
        }
        panic!("no reply in the upper half of the window")
    })
}

/// Holds the pointer where it is for `frames` frames, and says how far down the session the window was after each.
fn hold(ui: &mut Ui<'_>, frames: usize) -> Vec<Pixels> {
    let transcript = ui.transcript().unwrap();
    let down = |ui: &Ui<'_>| {
        ui.cx.read_entity(&transcript, |t, _| {
            let list = t.list();
            let top = list.top();
            let above: Pixels = (0..top.row).map(|row| list.row_height(row).unwrap_or_default()).sum();
            above + top.offset
        })
    };
    let mut steps = vec![down(ui)];
    for _ in 0..frames {
        ui.play(A_FRAME);
        steps.push(down(ui));
    }
    steps
}
