//! A part drawn once for each value of a list, side by side on one board, or for each pairing of two or three lists'
//! values, in a grid, each copy at its values' sizes and as their input asks.

use board::Id;
use board::prelude::*;

use crate::layout::checked;

fn controls(_: Reach) -> Part {
    frame("controls", values::controls())
}

fn key<V>(_: V) -> Part {
    frame("key", look::key(KeyKind::Capped, "cmd-k"))
}

fn at_each_reach() -> Board {
    board("R").of([section("Controls").of([each(Reach::ALL).draws(controls)])])
}

fn at_a_desk() -> Board {
    board("D").of([section("Controls").of([controls(Reach::Desk)])])
}

fn controls_and_key(_: Reach, _: Input) -> Part {
    stack().of([frame("controls", values::controls()), frame("key", look::key(KeyKind::Capped, "cmd-k"))])
}

fn issue(_: Reach, _: Input, state: IssueState) -> Part {
    frame("issue", look::chip(ChipKind::Issue, ChipSize::Regular, "#1021").state(state))
}

fn at_each_reach_for_each_input() -> Board {
    board("G")
        .of([section("Controls").of([each(Reach::ALL).down([Input::Pointer, Input::Touch]).draws(controls_and_key)])])
}

fn for_each_state() -> Board {
    board("S").of([section("Issues").of([each(Reach::ALL).down([Input::Pointer]).again(IssueState::ALL).draws(issue)])])
}

fn in_body(_: Reach) -> Part {
    stack().of([
        text("Run the tests").typeset(Type::Body),
        frame("chip", look::chip(ChipKind::File, ChipSize::Regular, "a.rs")),
    ])
}

fn in_detail(_: Reach) -> Part {
    text("2 minutes ago").id("time").typeset(Type::Detail)
}

fn asked() -> Part {
    question("Q1", "Which").of([
        says("Each option at each reach."),
        option("body", "Body").of([each(Reach::ALL).draws(in_body), cost("Taller.")]),
        option("detail", "Detail").of([each(Reach::ALL).draws(in_detail), cost("Smaller.")]),
        recommend("detail", "Because."),
    ])
}

fn asked_at_each_reach() -> Board {
    board("Q").of([asked(), note("handheld.chip", "On a handheld.")])
}

fn for_each_input() -> Board {
    board("I").of([section("Keys").of([each([Input::Pointer, Input::Touch]).draws(key)])])
}

fn in_each_combination() -> Board {
    board("C").of([section("Keys").of([each([Combination::COMPUTER, Combination::PHONE]).draws(key)])])
}

/// The element alone, at two pixels to a point.
fn alone(made: fn() -> Board, id: &str) -> (u32, u32) {
    board::render(&checked(made), Some(&Id::new(id).unwrap())).unwrap().image.dimensions()
}

/// How big the element is where the board's outline places it, in points.
fn on_the_board(said: &str, id: &str) -> (f32, f32) {
    let [_, _, across, down] = placed(said, &format!("#{id} "));
    (across, down)
}

/// The left, top, width and height of the first element the outline names with `named`, in points.
fn placed(said: &str, named: &str) -> [f32; 4] {
    let line = said.lines().find(|line| line.contains(named)).unwrap_or_else(|| panic!("{named} in {said}"));
    let (_, place) = line.rsplit_once("  ").unwrap_or_else(|| panic!("{line}"));
    let [left, top, size] = place.split(", ").collect::<Vec<_>>()[..] else { panic!("{line}") };
    let (across, down) = size.split_once(" × ").unwrap_or_else(|| panic!("{line}"));
    [left, top, across, down].map(|number| number.trim().parse().unwrap())
}

/// The box `each` draws for the values named, as `desk.touch`.
fn copy(said: &str, named: &str) -> [f32; 4] {
    placed(said, &format!("for {named}  "))
}

#[test]
fn each_value_is_drawn_under_its_name_with_the_name_before_each_id_in_it() {
    let said = board::outlined(&checked(at_each_reach), None).unwrap();

    for drawn in ["for desk", "Controls #desk.controls", "for handheld", "Controls #handheld.controls"] {
        assert!(said.contains(drawn), "{drawn} in {said}");
    }
}

#[test]
fn a_copy_is_drawn_at_its_reachs_sizes() {
    let said = board::outlined(&checked(at_each_reach), None).unwrap();

    let (desk, handheld) = (on_the_board(&said, "desk.controls"), on_the_board(&said, "handheld.controls"));

    let only_a_desk = board::outlined(&checked(at_a_desk), None).unwrap();
    assert_eq!(desk, on_the_board(&only_a_desk, "controls"), "as the board's own reach draws it");
    assert!(handheld.0 > desk.0 && handheld.1 > desk.1, "{handheld:?} on a handheld, {desk:?} at a desk");
}

#[test]
fn a_copy_drawn_alone_is_as_big_as_it_is_on_the_board() {
    let said = board::outlined(&checked(at_each_reach), None).unwrap();

    let (across, down) = on_the_board(&said, "handheld.controls");

    // Two pixels to a point.
    let (wide, tall) = alone(at_each_reach, "handheld.controls");
    assert_eq!((f64::from(wide), f64::from(tall)), (f64::from(across) * 2.0, f64::from(down) * 2.0));
}

#[test]
fn a_key_is_drawn_for_a_pointer_and_not_for_touch_whatever_the_window_has() {
    for (made, pointer, touch) in
        [(for_each_input as fn() -> Board, "pointer", "touch"), (in_each_combination, "computer", "phone")]
    {
        let said = board::outlined(&checked(made), None).unwrap();

        let (with, without) =
            (on_the_board(&said, &format!("{pointer}.key")), on_the_board(&said, &format!("{touch}.key")));

        assert!(with.0 > 0.0 && without.0 == 0.0, "{with:?} for a pointer, {without:?} for touch, in {said}");
    }
}

#[test]
fn two_lists_draw_a_row_for_each_of_the_seconds_values_each_copy_at_its_columns_left_and_its_rows_top() {
    let said = board::outlined(&checked(at_each_reach_for_each_input), None).unwrap();
    let grid = placed(&said, "  each  ");

    let [[left, top, _, desk], [right, _, _, handheld], [below_left, below, ..], [below_right, below_too, ..]] =
        ["desk.pointer", "handheld.pointer", "desk.touch", "handheld.touch"].map(|named| copy(&said, named));
    let tallest = desk.max(handheld);

    assert_eq!((below_left, below_right), (left, right), "a column's copies share a left");
    assert_eq!(below, below_too, "a row's copies share a top");
    assert!(below >= top + tallest, "the second row is under the first, in {said}");
    assert!(left > grid[0] && top > grid[1], "the rows' and the columns' names are at the left and the top, in {said}");
}

#[test]
fn a_copy_in_a_grid_is_drawn_for_both_its_values() {
    let said = board::outlined(&checked(at_each_reach_for_each_input), None).unwrap();

    let controls = |named: &str| on_the_board(&said, &format!("{named}.controls"));
    let key = |named: &str| on_the_board(&said, &format!("{named}.key"));

    assert!(controls("handheld.touch").0 > controls("desk.touch").0, "at its reach's sizes, in {said}");
    assert!(key("handheld.pointer").0 > 0.0 && key("handheld.touch").0 == 0.0, "as its input asks, in {said}");
}

#[test]
fn a_copy_in_a_grid_drawn_alone_is_as_big_as_it_is_on_the_board() {
    let said = board::outlined(&checked(at_each_reach_for_each_input), None).unwrap();

    let (across, down) = on_the_board(&said, "handheld.touch.controls");

    let (wide, tall) = alone(at_each_reach_for_each_input, "handheld.touch.controls");
    assert_eq!((f64::from(wide), f64::from(tall)), (f64::from(across) * 2.0, f64::from(down) * 2.0));
}

#[test]
fn a_third_list_draws_the_grid_again_under_the_last_for_each_of_its_values() {
    let said = board::outlined(&checked(for_each_state), None).unwrap();

    let grids = ["open", "done", "not-planned"].map(|state| copy(&said, &format!("desk.pointer.{state}")));

    for [first, next] in [[grids[0], grids[1]], [grids[1], grids[2]]] {
        assert_eq!(next[0], first[0], "at the same left, in {said}");
        assert!(next[1] > first[1] + first[3], "under the last, in {said}");
    }
}

#[test]
fn a_questions_options_that_each_show_each_are_columns_with_a_row_for_each_value() {
    let said = board::outlined(&checked(asked_at_each_reach), None).unwrap();

    let [body, detail] = ["#body ", "#detail "].map(|option| placed(&said, option));
    let [[body_desk, body_handheld], [detail_desk, detail_handheld]] = [0, 1].map(|option| {
        ["desk", "handheld"].map(|reach| {
            let copies: Vec<&str> = said.lines().filter(|line| line.contains(&format!("for {reach}  "))).collect();
            placed(copies[option], "for")
        })
    });

    assert_eq!([body_desk[1], body_handheld[1]], [detail_desk[1], detail_handheld[1]], "a row shares a top, in {said}");
    assert!(body_desk[3] > detail_desk[3], "though one option's copy is taller, in {said}");
    assert!(body_handheld[1] >= body_desk[1] + body_desk[3], "a reach's row under the last, in {said}");
    assert!(detail[0] > body[0] + body[2] - 1.0, "the options side by side, in {said}");
    let held = |option: [f32; 4], copy: [f32; 4]| option[1] < copy[1] && option[1] + option[3] > copy[1] + copy[3];
    assert!(held(body, body_desk) && held(body, body_handheld), "an option measured as its column, in {said}");
}

#[test]
fn a_note_on_what_an_option_drawn_as_a_column_shows_is_beside_the_question() {
    let said = board::outlined(&checked(asked_at_each_reach), None).unwrap();

    let [detail, note] = ["#detail ", "note on handheld.chip"].map(|named| placed(&said, named));

    assert!(note[0] >= detail[0] + detail[2], "beside the options, in {said}");
}
