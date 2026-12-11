//! A part drawn once for each value of a dimension, or each combination, side by side on one board, each copy at its
//! value's sizes and as its input asks.

use board::Id;
use board::prelude::*;

use crate::layout::checked;

fn controls() -> Part {
    frame("controls", values::controls())
}

fn key() -> Part {
    frame("key", look::key(KeyKind::Capped, "cmd-k"))
}

fn at_each_reach() -> Board {
    board("R").of([section("Controls").of([each(Reach::ALL, controls)])])
}

fn at_a_desk() -> Board {
    board("D").of([section("Controls").of([controls()])])
}

fn for_each_input() -> Board {
    board("I").of([section("Keys").of([each([Input::Pointer, Input::Touch], key)])])
}

fn in_each_combination() -> Board {
    board("C").of([section("Keys").of([each([Combination::COMPUTER, Combination::PHONE], key)])])
}

/// The element alone, at two pixels to a point.
fn alone(made: fn() -> Board, id: &str) -> (u32, u32) {
    board::render(&checked(made), Some(&Id::new(id).unwrap())).unwrap().image.dimensions()
}

/// How big the element is where the board's outline places it, in points.
fn on_the_board(said: &str, id: &str) -> (f32, f32) {
    let line = said.lines().find(|line| line.contains(&format!("#{id} "))).unwrap_or_else(|| panic!("{said}"));
    let size = line.rsplit(", ").next().unwrap();
    let (across, down) = size.split_once(" × ").unwrap_or_else(|| panic!("{line}"));
    (across.trim().parse().unwrap(), down.trim().parse().unwrap())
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
