//! A part drawn at a handheld's sizes on a board drawn at a desk's: the picture another process drew of it, in its
//! place.

use std::io::Cursor;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use board::outline::Handheld;
use board::prelude::*;
use board::{Id, RenderError};
use image::{ImageFormat, RgbaImage};

use crate::layout::checked;

fn at_a_desk_only() -> Board {
    board("D").of([section("Controls").of([frame("desk", values::controls())])])
}

fn at_both() -> Board {
    board("H")
        .of([section("Controls")
            .of([frame("desk", values::controls()), frame("handheld", values::controls()).handheld()])])
}

#[test]
fn a_part_at_a_handhelds_sizes_is_the_picture_another_process_drew_of_it() {
    let mut png = Cursor::new(Vec::new());
    RgbaImage::new(600, 200).write_to(&mut png, ImageFormat::Png).unwrap();
    let asked = Arc::new(AtomicUsize::new(0));
    let (heard, png) = (asked.clone(), png.into_inner());
    let drawer = Handheld::new(move |id| {
        heard.fetch_add(1, Ordering::Relaxed);
        if id.as_str() == "handheld" { Ok(png.clone()) } else { Err(format!("asked for {id}")) }
    });

    let said = board::outlined(&checked(at_both).handheld_drawn_by(drawer), None).unwrap();

    assert_eq!(asked.load(Ordering::Relaxed), 1, "only the part that says so");
    // Two pixels to a point.
    assert!(said.contains("Controls #handheld") && said.contains("300 × 100"), "{said}");
}

/// What the run that draws a part for another board does. A control is taller on a handheld, so its table is too.
#[test]
fn a_board_drawn_at_a_handhelds_sizes_draws_each_part_itself_at_those_sizes() {
    let drawn = |board: board::outline::Checked, id: &str| {
        board::render(&board, Some(&Id::new(id).unwrap())).unwrap().image.height()
    };

    let at_a_desk = drawn(checked(at_a_desk_only), "desk");
    let [same_part, marked] = ["desk", "handheld"].map(|id| drawn(checked(at_both).at_a_handheld(), id));

    assert!(same_part > at_a_desk, "{same_part} against a desk's {at_a_desk}");
    assert_eq!(marked, same_part, "and the part marked for a handheld, with no other process to draw it");
}

#[test]
fn a_board_with_a_part_at_a_handhelds_sizes_isnt_drawn_by_what_has_no_other_process_to_draw_it() {
    let Err(error) = board::render(&checked(at_both), None) else { panic!("it was drawn") };

    assert!(matches!(&error, RenderError::NoHandheld { id } if id.as_str() == "handheld"), "{error}");
}

#[test]
fn what_another_process_couldnt_draw_is_said_with_why() {
    let drawer = Handheld::new(|_| Err("no such board".to_string()));

    let Err(error) = board::render(&checked(at_both).handheld_drawn_by(drawer), None) else { panic!("it was drawn") };

    assert_eq!(error.to_string(), "couldn't draw handheld at a handheld's sizes: no such board");
}
