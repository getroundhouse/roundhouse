use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::base::input::EditorState;
use gpui_kit::component::input::InputState;
use gpui_kit::{
    App, AppContext as _, Bounds, Entity, Focusable as _, IntoElement as _, ParentElement as _, Pixels, Styled as _,
    TestAppContext, VisualTestContext, Window, div, px,
};

use crate::testing::{editor, numbered, showing};
use crate::{At, Between, CodeView, Colours, Feed, Height, Lines, Rows};

const LINE: Pixels = px(20.0);
/// The row a host draws as tall as what's in it.
const MEASURED: u64 = 1;
/// The row a host draws two lines tall.
const FIXED: u64 = 2;

fn drawn(key: u64, height: Height, at: At) -> Between {
    Between { at, rows: Rows::Drawn { key, height } }
}

/// What the host draws: [`MEASURED`] as tall as `tall` and holding `field`, and [`FIXED`] empty.
fn draws(view: &Entity<CodeView>, tall: &Rc<Cell<Pixels>>, field: &Entity<InputState>, cx: &mut VisualTestContext) {
    let (tall, field) = (tall.clone(), field.clone());
    view.update(cx, |view, cx| {
        view.draw_rows_with(
            Rc::new(move |key, _, _, _| match key {
                MEASURED => {
                    let field = look::field("row-field", &field, look::FieldKind::Boxed, look::ControlSize::Regular);
                    div().w_full().h(tall.get()).child(field).into_any_element()
                }
                _ => div().size_full().into_any_element(),
            }),
            cx,
        );
    });
}

fn showing_with(view: &Entity<CodeView>, text: &str, between: Vec<Between>, cx: &mut VisualTestContext) {
    let lines = Lines::new(text.to_string(), Colours::Plain).with_feed(Feed { between, ..Feed::default() });
    view.update_in(cx, |view, window, cx| view.show(lines, window, cx));
    cx.run_until_parked();
}

/// Where the editor last drew the rows named `key`.
fn place_of(editor: &Entity<EditorState>, key: u64, cx: &VisualTestContext) -> Option<Bounds<Pixels>> {
    cx.read_entity(editor, |editor, _| editor.spacers_in_view().into_iter().find(|(at, _)| *at == key))
        .map(|(_, bounds)| bounds)
}

fn a_view_with_rows(cx: &mut TestAppContext) -> (Entity<CodeView>, &mut VisualTestContext, Rc<Cell<Pixels>>) {
    let (view, cx) = showing(cx, "");
    let tall = Rc::new(Cell::new(px(50.0)));
    let field = cx.update(|window, cx| cx.new(|cx| InputState::new(window, cx)));
    draws(&view, &tall, &field, cx);
    let between = vec![drawn(FIXED, Height::Lines(2), At::Above(0)), drawn(MEASURED, Height::Content, At::Below(5))];
    showing_with(&view, &numbered(200), between, cx);
    (view, cx, tall)
}

#[gpui_kit::test]
fn a_row_is_as_many_lines_tall_as_it_needs_from_the_frame_it_grows(cx: &mut TestAppContext) {
    let (view, cx, tall) = a_view_with_rows(cx);
    let editor = editor(&view, cx);
    assert_eq!(place_of(&editor, FIXED, cx).map(|place| place.size.height), Some(LINE * 2.0));
    assert_eq!(place_of(&editor, MEASURED, cx).map(|place| place.size.height), Some(LINE * 3.0), "50 px is 3 lines");

    tall.set(px(70.0));
    view.update(cx, |view, cx| view.measure_again(MEASURED, cx));
    cx.update(|window, cx| window.draw(cx).clear(cx));

    let place = place_of(&editor, MEASURED, cx).unwrap();
    assert_eq!(place.size.height, LINE * 4.0, "in the first frame drawn after it grew");
    let below = cx.read_entity(&editor, |editor, _| editor.row_bounds(6)).unwrap();
    assert_eq!(below.top(), place.bottom(), "the line below it starts where it ends");
}

/// A frame that changes nothing measures nothing, and lines shown again as they were tell nothing that shows them.
#[gpui_kit::test]
fn the_same_lines_shown_again_measure_nothing_and_tell_nothing(cx: &mut TestAppContext) {
    let measured = Rc::new(Cell::new(0));
    let (view, cx, _) = a_view_with_rows(cx);
    let counting = measured.clone();
    view.update(cx, |view, cx| {
        view.draw_rows_with(
            Rc::new(move |key, _, _, _| {
                if key == MEASURED {
                    counting.set(counting.get() + 1);
                }
                div().w_full().h(px(50.0)).into_any_element()
            }),
            cx,
        );
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let (before, told) = (measured.get(), Rc::new(Cell::new(0)));
    let editor = editor(&view, cx);
    let telling = told.clone();
    let _told = cx.update(|_, cx| cx.observe(&editor, move |_, _| telling.set(telling.get() + 1)));

    let rows = vec![drawn(FIXED, Height::Lines(2), At::Above(0)), drawn(MEASURED, Height::Content, At::Below(5))];
    showing_with(&view, &numbered(200), rows, cx);
    cx.update(|window, cx| window.draw(cx).clear(cx));

    assert_eq!(told.get(), 0, "nothing that shows them was told");
    assert_eq!(measured.get() - before, 1, "drawn where it shows, and not measured again");
}

/// A host lays a row out beside the line numbers, such as a fold's arrows under them, so it's given where they end as
/// the editor lays them out in the same frame, which in a viewer's first has no frame before it to go by.
#[gpui_kit::test]
fn a_row_is_given_where_the_line_numbers_end_from_the_first_frame(cx: &mut TestAppContext) {
    let given = Rc::new(RefCell::new(Vec::new()));
    let giving = given.clone();
    let draw = move |_, room: super::RowSpace, _: &mut Window, _: &mut App| {
        giving.borrow_mut().push(room.gutter);
        div().size_full().into_any_element()
    };
    let between = vec![drawn(FIXED, Height::Lines(2), At::Above(0))];
    let lines = Lines::new(numbered(200), Colours::Plain).with_feed(Feed { between, ..Feed::default() });
    cx.update(|cx| {
        gpui_kit::init(cx);
        look::apply(look::Combination::COMPUTER, cx);
    });

    let (view, cx) = cx.add_window_view(|window, cx| {
        look::Combination::give_the_apps_to(window, cx);
        let mut view = CodeView::new(window, cx);
        view.draw_rows_with(Rc::new(draw), cx);
        view.show(lines, window, cx);
        view
    });
    cx.run_until_parked();

    let numbers = cx.read_entity(&editor(&view, cx), |editor, _| editor.text_origin_offset());
    assert!(numbers.is_some_and(|numbers| numbers > px(0.0)), "{numbers:?}");
    assert_eq!(given.borrow().first().copied(), numbers, "in the first frame, as in every one: {:?}", given.borrow());
}

#[gpui_kit::test]
fn keys_typed_in_a_row_never_reach_the_editor(cx: &mut TestAppContext) {
    let (view, cx, tall) = a_view_with_rows(cx);
    let field = cx.update(|window, cx| cx.new(|cx| InputState::new(window, cx)));
    draws(&view, &tall, &field, cx);
    cx.run_until_parked();
    cx.update(|window, cx| window.focus(&field.focus_handle(cx), cx));
    cx.run_until_parked();

    cx.simulate_input("typed");
    cx.simulate_keystrokes("secondary-a");

    let contexts = cx.update(|window, _| window.context_stack());
    assert!(contexts.iter().all(|context| context.get("mode").is_none_or(|mode| mode != "editor")), "{contexts:?}");
    assert_eq!(cx.read_entity(&field, |field, _| field.value()).as_ref(), "typed");
    assert_eq!(cx.read_entity(&view, CodeView::selected).as_ref(), "", "the editor's lines weren't selected");
}

#[gpui_kit::test]
fn the_line_at_the_top_stays_put_as_rows_are_added_and_lines_opened_above_it(cx: &mut TestAppContext) {
    let (view, cx) = showing(cx, "");
    showing_with(&view, &numbered(200), vec![drawn(FIXED, Height::Lines(2), At::Below(40))], cx);
    let editor = editor(&view, cx);
    let top = |cx: &mut VisualTestContext| {
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let line = cx.read_entity(&editor, |editor, _| editor.visible_row_range().unwrap().start + 1);
        let text = cx.read_entity(&view, |view, _| view.text().lines().nth(line).unwrap().to_string());
        let y = cx.read_entity(&editor, |editor, _| editor.row_bounds(line).unwrap().top());
        (text, y)
    };
    editor.update(cx, |editor, cx| editor.set_scroll_offset(gpui_kit::point(px(0.0), -LINE * 100.0), cx));
    let before = top(cx);

    let rows = vec![drawn(FIXED, Height::Lines(2), At::Below(40)), drawn(MEASURED, Height::Lines(3), At::Below(10))];
    showing_with(&view, &numbered(200), rows, cx);
    assert_eq!(top(cx), before, "a row added above it");

    let opened: String = numbered(200)
        .lines()
        .take(41)
        .chain((0..20).map(|_| "opened"))
        .chain(numbered(200).lines().skip(41))
        .flat_map(|line| [line, "\n"])
        .collect();
    let rows = vec![drawn(FIXED, Height::Lines(2), At::Below(60)), drawn(MEASURED, Height::Lines(3), At::Below(10))];
    showing_with(&view, &opened, rows, cx);
    assert_eq!(top(cx), before, "lines opened above it");
}
